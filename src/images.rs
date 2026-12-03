//! Pictures inside mail.
//!
//! HEY rewrites every remote picture in a message to its own proxy
//! (`https://gopher.hey.com/<size,q>=https://sender.example/x.png`), so a fetch
//! here goes to HEY and never to the sender's host. Anything that is not such a
//! proxy URL is left alone: the message keeps its alt text instead of a picture.

use std::collections::{HashSet, VecDeque};
use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, SystemTime};

use rune::{Image, ImageCache, Waker};

/// The only host a picture is fetched from: HEY's image proxy.
const PROXY_HOST: &str = "gopher.hey.com";
/// A picture larger than this is not worth memory or disk.
const MAX_BYTES: u64 = 12 * 1024 * 1024;
/// The width a body is drawn at, used to size the decoded image.
const BODY_WIDTH_PT: f32 = 760.0;
const SCALE: f32 = 2.0;
/// A picture up to this size is decoded during the frame that asks for it.
const SYNC_DECODE_BYTES: u64 = 4 * 1024 * 1024;
/// Downloads share a small pool, so a mail full of pictures cannot make a
/// thread per picture.
const WORKERS: usize = 4;
/// Pictures nobody has looked at for this long are dropped.
const MAX_AGE: Duration = Duration::from_secs(30 * 24 * 60 * 60);
/// The picture cache is bounded; the oldest pictures go first.
const MAX_CACHE_BYTES: u64 = 256 * 1024 * 1024;

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// The work waiting for the pool. The set of queued/in-flight URLs lives beside
/// it so a source is only ever queued once.
#[derive(Default)]
struct WorkQueue {
    jobs: Mutex<VecDeque<String>>,
    ready: Condvar,
}

/// The parts a background fetch needs, so it can be cloned off the UI thread.
#[derive(Clone)]
pub struct Fetcher {
    directory: PathBuf,
    fetching: Arc<Mutex<HashSet<String>>>,
    queue: Arc<WorkQueue>,
    waker: Waker,
}

pub struct Images {
    cache: ImageCache,
    fetcher: Fetcher,
}

impl Images {
    pub fn new(waker: Waker) -> Self {
        let directory = cache_root().join("pictures");
        let _ = create_private_dir(&directory);
        let fetcher = Fetcher::new(directory.clone(), waker.clone());
        // Retention is housekeeping; it must not hold up the first frame.
        let retention_directory = directory;
        let _ = thread::Builder::new()
            .name("hey-picture-retention".to_owned())
            .spawn(move || prune_cache(&retention_directory, SystemTime::now()));
        Self {
            cache: ImageCache::new(waker),
            fetcher,
        }
    }

    pub fn fetcher(&self) -> Fetcher {
        self.fetcher.clone()
    }

    /// Removes downloaded pictures. Mail text and preferences are unaffected.
    pub fn clear_cache(&self) {
        let directory = cache_root().join("pictures");
        let _ = fs::remove_dir_all(&directory);
        let _ = create_private_dir(&directory);
    }

    /// The picture for a source, once its bytes are on disk.
    pub fn image(&self, src: &str) -> Option<Image> {
        let path = picture_path(src)?;
        let bytes = fs::metadata(&path).ok()?.len();
        let image = self.cache.file(&path, BODY_WIDTH_PT, SCALE);
        // The renderer draws a picture only once it has decoded, and it asks for it
        // while building the frame. Mail graphics are small enough to finish that
        // decode here; anything larger finishes behind the waker instead.
        if !image.is_ready() && bytes <= SYNC_DECODE_BYTES {
            let _ = image.wait();
        }
        Some(image)
    }
}

impl Fetcher {
    fn new(directory: PathBuf, waker: Waker) -> Self {
        let fetcher = Self {
            directory,
            fetching: Arc::new(Mutex::new(HashSet::new())),
            queue: Arc::new(WorkQueue::default()),
            waker,
        };
        for _ in 0..WORKERS {
            let worker = fetcher.clone();
            let _ = thread::Builder::new()
                .name("hey-pictures".to_owned())
                .spawn(move || worker.run());
        }
        fetcher
    }

    /// Downloads every allowed source that is not already on disk or in flight.
    /// The waker runs once a downloaded picture is written, and again when Rune
    /// finishes decoding it, which is what gets it drawn.
    pub fn fetch_missing(&self, sources: Vec<String>) {
        for src in sources {
            let Some(path) = picture_path(&src) else {
                continue;
            };
            if path.exists() {
                continue;
            }
            self.enqueue(src);
        }
    }

    /// Adds a source unless it is already queued or downloading.
    fn enqueue(&self, src: String) -> bool {
        {
            let mut fetching = lock_unpoisoned(&self.fetching);
            if !fetching.insert(src.clone()) {
                return false;
            }
        }
        lock_unpoisoned(&self.queue.jobs).push_back(src);
        self.queue.ready.notify_one();
        true
    }

    fn run(&self) {
        loop {
            let src = self.next_job();
            self.fetch_one(src);
        }
    }

    fn next_job(&self) -> String {
        let mut jobs = lock_unpoisoned(&self.queue.jobs);
        loop {
            if let Some(src) = jobs.pop_front() {
                return src;
            }
            jobs = self
                .queue
                .ready
                .wait(jobs)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
        }
    }

    fn fetch_one(&self, src: String) {
        if let Some(path) = picture_path(&src)
            && !path.exists()
            && let Some(bytes) = download(&src)
        {
            let _ = create_private_dir(&self.directory);
            // Only a picture that actually reached the disk can appear, so only
            // then is it worth asking Rune for another frame.
            if write_atomic(&path, &bytes).is_ok() {
                (self.waker)();
            }
        }
        lock_unpoisoned(&self.fetching).remove(&src);
    }
}

fn create_private_dir(path: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    builder.mode(0o700);
    builder.create(path)?;
    #[cfg(unix)]
    fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
    Ok(())
}

fn lock_unpoisoned<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The proxy URL's file on disk, named by the URL so it survives restarts.
fn picture_path(src: &str) -> Option<PathBuf> {
    if !is_proxy(src) {
        return None;
    }
    let mut hasher = DefaultHasher::new();
    src.hash(&mut hasher);
    Some(
        cache_root()
            .join("pictures")
            .join(format!("{:016x}", hasher.finish())),
    )
}

/// Whether a source is HEY's HTTPS proxy, and so is safe to fetch.
pub(crate) fn is_proxy(src: &str) -> bool {
    src.strip_prefix("https://")
        .and_then(|rest| rest.split('/').next())
        .is_some_and(|host| host.eq_ignore_ascii_case(PROXY_HOST))
}

/// Fetches through the system's `curl`, so TLS and the trust store are the
/// system's and no HTTP stack ships in the app. `-q` comes first so a user's
/// `.curlrc` cannot change the request, only HTTPS is allowed, redirects are
/// not followed, and the URL arrives as an escaped config on stdin rather than
/// in the process argument list.
fn download(url: &str) -> Option<Vec<u8>> {
    let mut child = Command::new("/usr/bin/curl")
        .args(curl_arguments())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    // The proxy URL can carry the original image address, so keep it out of the
    // process argument list by passing curl a config on stdin.
    if let Some(mut stdin) = child.stdin.take()
        && stdin.write_all(curl_config(url).as_bytes()).is_err()
    {
        let _ = child.kill();
        let _ = child.wait();
        return None;
    }
    let stdout = child.stdout.take()?;
    let mut bytes = Vec::new();
    // Read one byte past the limit so an oversized response can be stopped even
    // when the server does not send a Content-Length.
    if stdout.take(MAX_BYTES + 1).read_to_end(&mut bytes).is_err() {
        let _ = child.kill();
        let _ = child.wait();
        return None;
    }
    if bytes.len() as u64 > MAX_BYTES {
        let _ = child.kill();
        let _ = child.wait();
        return None;
    }
    let status = child.wait().ok()?;
    (status.success() && !bytes.is_empty()).then_some(bytes)
}

fn curl_arguments() -> Vec<String> {
    vec![
        "-q".to_owned(),
        "--fail".to_owned(),
        "--silent".to_owned(),
        "--show-error".to_owned(),
        "--proto".to_owned(),
        "=https".to_owned(),
        "--proto-redir".to_owned(),
        "=https".to_owned(),
        "--max-redirs".to_owned(),
        "0".to_owned(),
        "--max-time".to_owned(),
        "10".to_owned(),
        "--max-filesize".to_owned(),
        MAX_BYTES.to_string(),
        "--config".to_owned(),
        "-".to_owned(),
    ]
}

/// A curl config containing one URL, with the characters the config parser
/// treats specially escaped. The value never appears in argv.
fn curl_config(url: &str) -> String {
    let mut escaped = String::with_capacity(url.len() + 16);
    for character in url.chars() {
        match character {
            '\\' => escaped.push_str("\\\\"),
            '"' => escaped.push_str("\\\""),
            '\n' => escaped.push_str("\\n"),
            '\r' => escaped.push_str("\\r"),
            '\t' => escaped.push_str("\\t"),
            _ => escaped.push(character),
        }
    }
    format!("url = \"{escaped}\"\n")
}

/// Writes a picture beside its final name and renames it into place, so a
/// reader never sees half a file. The temporary file is created with
/// `create_new` and mode 0600; renaming over a symlink replaces the link
/// itself rather than following it.
fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "picture path has no parent"))?;
    let name = path.file_name().unwrap_or_default().to_string_lossy();

    for _ in 0..64 {
        let temporary = parent.join(format!(
            ".{name}.{}.{}.tmp",
            std::process::id(),
            TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        match options.open(&temporary) {
            Ok(file) => {
                let result = write_and_rename(file, &temporary, path, bytes);
                if result.is_err() {
                    let _ = fs::remove_file(&temporary);
                }
                return result;
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "could not create a temporary picture",
    ))
}

fn write_and_rename(
    mut file: fs::File,
    temporary: &Path,
    path: &Path,
    bytes: &[u8],
) -> io::Result<()> {
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    fs::rename(temporary, path)
}

struct CacheFile {
    path: PathBuf,
    modified: SystemTime,
    len: u64,
}

/// Drops pictures older than 30 days, then trims the oldest until the cache
/// fits 256 MiB. Cache path resolution stays with `cache_root`, so
/// `HEY_DESKTOP_CACHE` keeps its existing meaning.
fn prune_cache(directory: &Path, now: SystemTime) {
    prune_cache_with_limits(directory, now, MAX_AGE, MAX_CACHE_BYTES);
}

fn prune_cache_with_limits(directory: &Path, now: SystemTime, max_age: Duration, max_bytes: u64) {
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };
    let mut files = Vec::new();
    let mut total = 0u64;

    for entry in entries.flatten() {
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        let kind = metadata.file_type();
        if !(kind.is_file() || kind.is_symlink()) {
            continue;
        }
        let path = entry.path();
        let modified = metadata.modified().unwrap_or(SystemTime::UNIX_EPOCH);
        let expired = now.duration_since(modified).is_ok_and(|age| age > max_age);
        if expired && fs::remove_file(&path).is_ok() {
            continue;
        }
        let len = metadata.len();
        total = total.saturating_add(len);
        files.push(CacheFile {
            path,
            modified,
            len,
        });
    }

    if total <= max_bytes {
        return;
    }
    files.sort_by(|a, b| {
        a.modified
            .cmp(&b.modified)
            .then_with(|| a.path.cmp(&b.path))
    });
    for file in files {
        if total <= max_bytes {
            break;
        }
        if fs::remove_file(&file.path).is_ok() {
            total = total.saturating_sub(file.len);
        }
    }
}

/// Every `![alt](src)` source in a Markdown body.
pub fn sources(body: &str) -> Vec<String> {
    let mut sources = Vec::new();
    let mut rest = body;
    while let Some(start) = rest.find("![") {
        let after = &rest[start + 2..];
        let Some(mid) = after.find("](") else {
            break;
        };
        let tail = &after[mid + 2..];
        let Some(end) = tail.find(')') else {
            break;
        };
        let src = tail[..end].trim().trim_matches(['<', '>']);
        // A title (`![alt](src "title")`) is not part of the address.
        let src = src.split_whitespace().next().unwrap_or(src);
        if !src.is_empty() {
            sources.push(src.to_owned());
        }
        rest = &tail[end..];
    }
    sources
}

fn cache_root() -> PathBuf {
    if let Ok(root) = std::env::var("HEY_DESKTOP_CACHE") {
        // The cache file itself; pictures sit beside it.
        let path = PathBuf::from(root);
        return path.parent().map(Path::to_path_buf).unwrap_or(path);
    }
    let home = PathBuf::from(std::env::var("HOME").unwrap_or_default());

    #[cfg(target_os = "macos")]
    let root = home
        .join("Library")
        .join("Application Support")
        .join("HEY Desktop");

    #[cfg(not(target_os = "macos"))]
    let root = std::env::var("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| home.join(".local").join("share"))
        .join("hey-desktop");

    root
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch_directory(label: &str) -> PathBuf {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let directory = std::env::temp_dir().join(format!(
            "hey-desktop-images-{label}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&directory);
        fs::create_dir_all(&directory).unwrap();
        directory
    }

    fn set_modified(path: &Path, modified: SystemTime) {
        let file = fs::OpenOptions::new().write(true).open(path).unwrap();
        file.set_modified(modified).unwrap();
    }

    #[test]
    fn finds_every_image_source_in_a_body() {
        let body = r#"Before

![attachment](https://gopher.hey.com/220x0,q85,abc=/https://a.example/x.png)

After ![one](https://gopher.hey.com/1.png "title")"#;
        assert_eq!(
            sources(body),
            vec![
                "https://gopher.hey.com/220x0,q85,abc=/https://a.example/x.png",
                "https://gopher.hey.com/1.png",
            ]
        );
    }

    #[test]
    fn a_body_without_pictures_has_no_sources() {
        assert!(
            sources("Just text, a [link](https://gopher.hey.com/x) and nothing else").is_empty()
        );
        assert!(sources("").is_empty());
        assert!(sources("![unterminated](").is_empty());
    }

    #[test]
    fn only_heys_own_https_proxy_is_fetchable() {
        assert!(is_proxy(
            "https://gopher.hey.com/220x0,q85,abc=/https://a.example/x.png"
        ));
        assert!(is_proxy("https://GOPHER.hey.com/x.png"));
        // Plain HTTP is not the proxy's contract, even on the right host.
        assert!(!is_proxy("http://GOPHER.hey.com/x.png"));
        assert!(!is_proxy("http://gopher.hey.com/x.png"));
        // The sender's host, a lookalike, and anything else stay untouched.
        assert!(!is_proxy("https://a.example/x.png"));
        assert!(!is_proxy("https://gopher.hey.com.evil.example/x.png"));
        assert!(!is_proxy(
            "https://evil.example/https://gopher.hey.com/x.png"
        ));
        assert!(!is_proxy("file:///etc/passwd"));
        assert!(!is_proxy("gopher.hey.com/x.png"));
    }

    #[test]
    fn a_source_named_by_the_proxy_gets_a_stable_path() {
        let src = "https://gopher.hey.com/220x0,q85,abc=/https://a.example/x.png";
        assert_eq!(picture_path(src), picture_path(src));
        assert!(picture_path(src).is_some());
        assert!(picture_path("https://a.example/x.png").is_none());
    }

    #[test]
    fn curl_ignores_user_config_and_allows_only_https() {
        let args = curl_arguments();
        assert_eq!(args.first().map(String::as_str), Some("-q"));
        assert!(
            args.windows(2)
                .any(|pair| pair[0] == "--proto" && pair[1] == "=https")
        );
        assert!(
            args.windows(2)
                .any(|pair| pair[0] == "--proto-redir" && pair[1] == "=https")
        );
        assert!(
            args.windows(2)
                .any(|pair| pair[0] == "--max-redirs" && pair[1] == "0")
        );
        assert!(
            args.windows(2)
                .any(|pair| pair[0] == "--max-time" && pair[1] == "10")
        );
        assert!(
            args.windows(2)
                .any(|pair| pair[0] == "--max-filesize" && pair[1] == MAX_BYTES.to_string())
        );
        assert!(
            args.windows(2)
                .any(|pair| pair[0] == "--config" && pair[1] == "-")
        );
        let config = curl_config("https://gopher.hey.com/a.png?x=1&y=2");
        assert!(config.contains("url = \"https://gopher.hey.com/a.png?x=1&y=2\""));
        let escaped = curl_config("https://gopher.hey.com/\"\\\n");
        assert!(!escaped.contains("\\\"\n"));
    }

    #[test]
    fn a_queued_source_is_only_fetched_once() {
        let fetcher = Fetcher {
            directory: PathBuf::from("unused"),
            fetching: Arc::new(Mutex::new(HashSet::new())),
            queue: Arc::new(WorkQueue::default()),
            waker: Arc::new(|| {}),
        };
        let src = "https://gopher.hey.com/one.png".to_owned();
        let other = "https://gopher.hey.com/two.png".to_owned();
        assert!(fetcher.enqueue(src.clone()));
        assert!(!fetcher.enqueue(src.clone()));
        assert!(fetcher.enqueue(other.clone()));
        assert_eq!(
            lock_unpoisoned(&fetcher.queue.jobs)
                .iter()
                .cloned()
                .collect::<Vec<_>>(),
            vec![src, other]
        );
    }

    #[test]
    fn retention_drops_pictures_older_than_thirty_days() {
        let directory = scratch_directory("age");
        let now = SystemTime::now();
        let old = directory.join("old");
        let fresh = directory.join("fresh");
        fs::write(&old, b"old").unwrap();
        fs::write(&fresh, b"fresh").unwrap();
        set_modified(&old, now - Duration::from_secs(31 * 24 * 60 * 60));
        set_modified(&fresh, now - Duration::from_secs(29 * 24 * 60 * 60));

        prune_cache_with_limits(&directory, now, MAX_AGE, u64::MAX);

        assert!(!old.exists());
        assert!(fresh.exists());
        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn retention_removes_the_oldest_pictures_until_the_cache_fits() {
        let directory = scratch_directory("size");
        let now = SystemTime::now();
        for (name, hours, len) in [
            ("oldest", 3, 100usize),
            ("middle", 2, 100),
            ("newest", 1, 100),
        ] {
            let path = directory.join(name);
            fs::write(&path, vec![0; len]).unwrap();
            set_modified(&path, now - Duration::from_secs(hours * 60 * 60));
        }

        prune_cache_with_limits(&directory, now, MAX_AGE, 250);

        assert!(!directory.join("oldest").exists());
        assert!(directory.join("middle").exists());
        assert!(directory.join("newest").exists());
        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn atomic_writes_replace_the_file_and_keep_it_owner_only() {
        let directory = scratch_directory("write");
        let path = directory.join("picture");
        write_atomic(&path, b"first").unwrap();
        write_atomic(&path, b"second").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"second");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        let _ = fs::remove_dir_all(&directory);
    }

    #[cfg(unix)]
    #[test]
    fn an_atomic_write_replaces_a_symlink_instead_of_following_it() {
        let directory = scratch_directory("symlink");
        let target = directory.join("target");
        let path = directory.join("picture");
        fs::write(&target, b"keep").unwrap();
        std::os::unix::fs::symlink(&target, &path).unwrap();

        write_atomic(&path, b"new").unwrap();

        assert_eq!(fs::read(&path).unwrap(), b"new");
        assert_eq!(fs::read(&target).unwrap(), b"keep");
        assert!(fs::symlink_metadata(&path).unwrap().file_type().is_file());
        let _ = fs::remove_dir_all(&directory);
    }
}

/// Every proxied picture address in a message's HTML, in document order.
///
/// The CLI serves the original HTML with `--html`, and a campaign's pictures live
/// there as `src="https://gopher.hey.com/…"`, escaped inside the attribute HEY
/// wraps each posting in. Only that host is taken, so nothing here can point at a
/// sender's server.
pub fn proxy_images_in(html: &str) -> Vec<String> {
    let prefix = "https://gopher.hey.com/";
    // `&` arrives escaped, and the pipeline that builds the attachment sometimes
    // escapes an already escaped one (`&amp;amp;`), leaving a `;` inside the
    // address that would otherwise end it early.
    let mut html = html.to_owned();
    for _ in 0..2 {
        if !html.contains("&amp;") {
            break;
        }
        html = html.replace("&amp;", "&");
    }
    let mut found: Vec<String> = Vec::new();
    let mut rest = html.as_str();

    while let Some(start) = rest.find(prefix) {
        let tail = &rest[start..];
        let end = tail
            .find(|c: char| {
                !(c.is_ascii_alphanumeric()
                    || matches!(
                        c,
                        ':' | '/' | '.' | '-' | '_' | '~' | ',' | '=' | '?' | '&' | '%' | '+' | '@'
                    ))
            })
            .unwrap_or(tail.len());
        let url = tail[..end].to_owned();
        if !found.contains(&url) {
            found.push(url);
        }
        rest = &tail[end..];
    }

    found
}

#[cfg(test)]
mod html_tests {
    use super::proxy_images_in;

    #[test]
    fn finds_proxied_pictures_in_escaped_html() {
        // The shape a real message arrives in: HTML escaped inside an attribute.
        let html = r#"<figure data-trix-attachment="{&quot;content&quot;:&quot;&lt;img src=\&quot;https://gopher.hey.com/540x0,q85,h=/https://a.example/x.png\&quot;&gt; &lt;img src=\&quot;https://gopher.hey.com/110x0,q85,g=/https://a.example/y.png?x=1&amp;y=2\&quot;&gt;"#;
        let found = proxy_images_in(html);
        assert_eq!(
            found,
            vec![
                "https://gopher.hey.com/540x0,q85,h=/https://a.example/x.png".to_owned(),
                "https://gopher.hey.com/110x0,q85,g=/https://a.example/y.png?x=1&y=2".to_owned(),
            ]
        );
    }

    #[test]
    fn a_senders_own_host_is_never_taken() {
        let html = r#"<img src="https://image.example.com/x.png"> https://gopher.hey.com/a.png"#;
        assert_eq!(
            proxy_images_in(html),
            vec!["https://gopher.hey.com/a.png".to_owned()]
        );
    }

    #[test]
    fn the_same_picture_twice_is_listed_once() {
        let html = "https://gopher.hey.com/a.png and https://gopher.hey.com/a.png";
        assert_eq!(proxy_images_in(html).len(), 1);
    }

    #[test]
    fn a_picture_in_a_style_attribute_stops_at_the_css() {
        // Campaigns put a background picture in `url('...')` and then keep writing
        // declarations; those are not part of the address.
        let html = r"style=&quot;background-image:url('https://gopher.hey.com/0x0,q85,a=/https://a.example/bg.png');background-repeat:no-repeat;background-size:cover&quot;";
        assert_eq!(
            proxy_images_in(html),
            vec!["https://gopher.hey.com/0x0,q85,a=/https://a.example/bg.png".to_owned()]
        );
    }
}
