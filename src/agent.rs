//! The background agent: the same binary run without a window (`--agent`), so mail
//! keeps arriving while the app is closed.
//!
//! The agent owns the one `hey watch` there is. It writes every change into the
//! cache the app paints from, posts the notifications the app would have posted,
//! and passes the feed's lines on, untouched, to an app that is open. The app reads
//! those lines exactly as it reads the CLI's, and goes back to running the CLI
//! itself whenever the agent is not there, so nothing depends on the agent being
//! up.
//!
//! The two talk over a Unix socket beside the cache, one JSON object per line. A
//! client says who it is in its first line and the agent answers in one:
//!
//! - `subscribe` — the feed from here on, for the HEY account the client names
//! - `status` — which account the agent follows and whether its feed is live
//! - `reload` — sign-in changed: read it again
//! - `quit` — stop
//!
//! Actions (archive, send, …) never come through here; the app still runs the CLI
//! for those.

use crate::cache::CacheHandle;

/// The setting that turns the agent off. Anything but `"off"` leaves it on.
pub const SETTING: &str = "background_agent";

/// Whether this process was started to be the agent rather than the app.
pub fn requested() -> bool {
    std::env::args().skip(1).any(|arg| arg == "--agent")
        // launchd names the job it started; the argument is the usual signal, and
        // this keeps a login item from ever opening a window if it were dropped.
        || std::env::var("XPC_SERVICE_NAME").is_ok_and(|name| name == crate::login_item::LABEL)
}

/// Whether this build runs an agent at all. A packaged app does; a bare binary
/// (`cargo run`, tests) does not, unless `HEY_DESKTOP_AGENT=on` asks for it.
pub fn supported() -> bool {
    if !cfg!(unix) {
        return false;
    }
    match std::env::var("HEY_DESKTOP_AGENT").as_deref() {
        Ok("on" | "1") => true,
        Ok("off" | "0") => false,
        _ => crate::login_item::bundled(),
    }
}

/// Whether the app should use the agent: supported here, and not switched off.
pub fn enabled(cache: Option<&CacheHandle>) -> bool {
    supported() && cache.and_then(|cache| cache.setting(SETTING)).as_deref() != Some("off")
}

/// Whether the person wants the agent, as the app last heard. Starting one takes
/// a few seconds on another thread; this is how a switch flipped meanwhile
/// reaches it.
static WANTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

pub fn set_wanted(wanted: bool) {
    WANTED.store(wanted, std::sync::atomic::Ordering::SeqCst);
}

#[cfg(unix)]
fn wanted() -> bool {
    WANTED.load(std::sync::atomic::Ordering::SeqCst)
}

#[cfg(unix)]
pub use imp::{live, quit, reload, run, subscribe};

#[cfg(not(unix))]
mod stub {
    pub fn run() -> i32 {
        0
    }
    pub fn live(_scope: &str) -> bool {
        false
    }
    pub fn reload() {}
    pub fn quit() {}
}
#[cfg(not(unix))]
pub use stub::{live, quit, reload, run};

#[cfg(unix)]
mod imp {
    use std::fs;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::os::unix::process::CommandExt;
    use std::path::PathBuf;
    use std::process::{Command, Stdio};
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant, SystemTime};

    use serde_json::{Value, json};

    use super::wanted;
    use crate::cache::{self, CacheHandle};
    use crate::hey::{HeyCli, Mailbox};
    use crate::watch::{self, Change, Watcher};
    use crate::{images, login_item, notify};

    /// How long either side waits for the other's one line. The agent may read
    /// the sign-in again before it answers, which is a CLI run.
    const ANSWER: Duration = Duration::from_secs(5);
    /// How long the app waits to hear whether the agent is live. Startup is
    /// holding the screen for this, so it is short.
    const GLANCE: Duration = Duration::from_millis(250);
    /// How long a feed line may take to leave for an app that stopped reading.
    const DELIVERY: Duration = Duration::from_secs(2);
    /// How long a freshly started agent gets to open its socket.
    const STARTUP: Duration = Duration::from_secs(3);
    /// The app starts the agent at most this often, however often it reconnects.
    const RESTART_EVERY: Duration = Duration::from_secs(60);
    /// The exit status that asks launchd for a new copy: this one is out of date.
    const STALE: i32 = 75;
    /// A stand-in agent tries the login item again this long after it starts, and
    /// at most this many times.
    const RENEW_AFTER: Duration = Duration::from_secs(45);
    const RENEWALS: u32 = 3;
    /// How long a replaced executable gets to stop changing before it is run.
    const SETTLE: Duration = Duration::from_secs(30);

    fn socket_path() -> Option<PathBuf> {
        cache::data_dir().map(|dir| dir.join("agent.sock"))
    }

    /// This executable, as both sides name it. An app and an agent from different
    /// builds do not talk: their protocols may differ.
    fn exe_path() -> Option<String> {
        let exe = std::env::current_exe().ok()?;
        let exe = fs::canonicalize(&exe).unwrap_or(exe);
        Some(exe.to_string_lossy().into_owned())
    }

    // ---- the app's side ----------------------------------------------------

    fn connect(patience: Duration) -> Option<UnixStream> {
        let stream = UnixStream::connect(socket_path()?).ok()?;
        stream.set_read_timeout(Some(patience)).ok()?;
        stream.set_write_timeout(Some(patience)).ok()?;
        Some(stream)
    }

    fn say(stream: &mut UnixStream, line: &Value) -> Option<()> {
        let mut text = line.to_string();
        text.push('\n');
        stream.write_all(text.as_bytes()).ok()
    }

    /// One line, read a byte at a time: the stream is handed on afterwards, so
    /// nothing past the newline may be taken off it.
    fn hear(stream: &mut UnixStream) -> Option<Value> {
        let mut line = Vec::new();
        let mut byte = [0u8; 1];
        while line.len() < 4096 {
            match stream.read(&mut byte) {
                Ok(1) if byte[0] == b'\n' => return serde_json::from_slice(&line).ok(),
                Ok(1) => line.push(byte[0]),
                _ => return None,
            }
        }
        None
    }

    fn ask(hello: &Value, patience: Duration) -> Option<Value> {
        let mut stream = connect(patience)?;
        say(&mut stream, hello)?;
        hear(&mut stream)
    }

    /// Whether the agent is following `scope` right now, which is what makes the
    /// cache as current as HEY itself.
    pub fn live(scope: &str) -> bool {
        ask(&json!({ "hello": "status" }), GLANCE).is_some_and(|status| {
            status.get("live").and_then(Value::as_bool) == Some(true)
                && status.get("scope").and_then(Value::as_str) == Some(scope)
        })
    }

    /// Tells the agent the sign-in changed. Does nothing when no agent is up.
    pub fn reload() {
        let _ = ask(&json!({ "hello": "reload" }), ANSWER);
    }

    /// Stops the agent, if one is up.
    pub fn quit() {
        let _ = ask(&json!({ "hello": "quit" }), ANSWER);
    }

    fn try_subscribe(scope: &str) -> Option<UnixStream> {
        let mut stream = connect(ANSWER)?;
        say(
            &mut stream,
            &json!({ "hello": "subscribe", "scope": scope, "exe": exe_path() }),
        )?;
        let answer = hear(&mut stream)?;
        if answer.get("agent").and_then(Value::as_str) != Some("ok") {
            return None;
        }
        // From here the agent only writes when HEY has something to say.
        stream.set_read_timeout(None).ok()?;
        Some(stream)
    }

    /// The feed for `scope` from the agent, starting the agent first when it is
    /// not up. `None` means the caller runs the CLI itself this time.
    pub fn subscribe(scope: &str) -> Option<UnixStream> {
        if let Some(stream) = try_subscribe(scope) {
            return Some(stream);
        }
        start();
        try_subscribe(scope)
    }

    /// Whether launchd started this process, as the login item.
    fn managed() -> bool {
        std::env::var("XPC_SERVICE_NAME").is_ok_and(|name| name == login_item::LABEL)
    }

    /// Gets an agent running: as a login item where the system offers that, so it
    /// is there after a restart, and otherwise as a child that outlives the app.
    fn start() {
        static LAST: Mutex<Option<Instant>> = Mutex::new(None);
        {
            let Ok(mut last) = LAST.lock() else { return };
            if last.is_some_and(|at| at.elapsed() < RESTART_EVERY) {
                return;
            }
            *last = Some(Instant::now());
        }

        if !wanted() {
            return;
        }
        match login_item::status() {
            // Switched off in System Settings: that is the user's answer.
            login_item::Status::RequiresApproval => return,
            login_item::Status::Enabled => {
                if answering(STARTUP) {
                    return;
                }
                // Registered and not running. launchd holds the registration to
                // the code it was made with, which an unsigned build changes
                // every time it is rebuilt; registering again renews it. When
                // that does not take at once, the agent started below tries
                // again itself.
                let _ = login_item::unregister();
                let _ = login_item::register();
            }
            login_item::Status::NotRegistered => {
                let _ = login_item::register();
            }
            login_item::Status::Unavailable => {}
        }
        if answering(STARTUP) || !wanted() {
            // Switched off while this was starting one: take it back.
            if !wanted() {
                let _ = login_item::unregister();
                quit();
            }
            return;
        }
        // No login item here, or it did not come up: run one for this session.
        let Ok(exe) = std::env::current_exe() else {
            return;
        };
        let mut command = Command::new(exe);
        command
            .arg("--agent")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            // Its own group, so it is not taken down with the app.
            .process_group(0);
        if let Ok(mut child) = command.spawn() {
            std::thread::spawn(move || {
                let _ = child.wait();
            });
            if answering(STARTUP) && !wanted() {
                quit();
            }
        }
    }

    fn answering(within: Duration) -> bool {
        let started = Instant::now();
        loop {
            if socket_path().is_some_and(|path| UnixStream::connect(path).is_ok()) {
                return true;
            }
            if started.elapsed() >= within {
                return false;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    // ---- the agent's side --------------------------------------------------

    /// The apps reading the feed, and whether the feed is live. One lock covers
    /// both, so an app that joins is told the state the next line follows from.
    struct Listeners {
        next: u64,
        streams: Vec<(u64, UnixStream)>,
        live: bool,
        /// The account the feed belongs to, kept here too so that saying so
        /// never waits behind a sign-in being read.
        scope: Option<String>,
    }

    /// The account being followed. A new sign-in replaces the whole thing.
    struct Session {
        scope: Option<String>,
        watcher: Option<Watcher>,
    }

    /// The executable as it was when this process started. An update replaces the
    /// file, and the copy still running must make way for the new one.
    struct Stamp {
        path: PathBuf,
        seen: (u64, Option<SystemTime>),
    }

    impl Stamp {
        fn take() -> Option<Self> {
            let path = std::env::current_exe().ok()?;
            let seen = Self::of(&path)?;
            Some(Self { path, seen })
        }

        /// The file's size and modification time, or nothing when it is gone.
        fn of(path: &std::path::Path) -> Option<(u64, Option<SystemTime>)> {
            let meta = fs::metadata(path).ok()?;
            Some((meta.len(), meta.modified().ok()))
        }

        fn stale(&self) -> bool {
            Self::of(&self.path) != Some(self.seen)
        }
    }

    struct Agent {
        started: Instant,
        cli: HeyCli,
        cache: Option<CacheHandle>,
        stamp: Option<Stamp>,
        session: Mutex<Session>,
        listeners: Arc<Mutex<Listeners>>,
        /// Bumped with every session, so a line the old watch was still holding
        /// is not acted on for the new account.
        generation: AtomicU64,
    }

    /// Runs the agent until it is told to stop. The status is the process's exit
    /// status: zero unless a newer copy should take over.
    pub fn run() -> i32 {
        let Some(dir) = cache::data_dir() else {
            return 0;
        };
        // Switched off in the app: a login item that outlived the switch leaves
        // quietly, and exiting cleanly keeps launchd from starting it again.
        let cache = CacheHandle::open();
        if cache
            .as_ref()
            .and_then(|cache| cache.setting(super::SETTING))
            .as_deref()
            == Some("off")
        {
            return 0;
        }
        // One agent at a time. The lock is held for the life of the process and
        // lets go by itself however the process ends.
        let Ok(lock) = fs::File::create(dir.join("agent.lock")) else {
            return 0;
        };
        if lock.try_lock().is_err() {
            // The login item outranks an agent the app started to stand in for
            // it: launchd keeps this one running, so the stand-in is asked to go.
            if !managed() {
                return 0;
            }
            quit();
            let started = Instant::now();
            while lock.try_lock().is_err() {
                if started.elapsed() > STARTUP {
                    return 0;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
        let path = dir.join("agent.sock");
        let _ = fs::remove_file(&path);
        let Ok(listener) = UnixListener::bind(&path) else {
            return 0;
        };
        let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
        notify::init_headless();

        let agent = Arc::new(Agent {
            started: Instant::now(),
            cli: HeyCli::discover(),
            cache,
            stamp: Stamp::take(),
            session: Mutex::new(Session {
                scope: None,
                watcher: None,
            }),
            listeners: Arc::new(Mutex::new(Listeners {
                next: 0,
                streams: Vec::new(),
                live: false,
                scope: None,
            })),
            generation: AtomicU64::new(0),
        });

        let keeper = agent.clone();
        std::thread::spawn(move || keeper.keep());

        for stream in listener.incoming().flatten() {
            let agent = agent.clone();
            std::thread::spawn(move || agent.answer(stream));
        }
        drop(lock);
        0
    }

    impl Agent {
        /// Signs in as soon as there is a sign-in to follow: at login the network
        /// may not be up yet, and a signed-out agent waits for the app to sign in.
        fn keep(self: &Arc<Self>) {
            let mut renewals = 0;
            loop {
                self.make_way_if_stale();
                // The app started this agent because the login item would not
                // start one. The system comes round to a changed build some time
                // after it is installed, so the registration is tried again from
                // here; the agent launchd then starts takes over from this one.
                if !managed()
                    && renewals < RENEWALS
                    && self.started.elapsed() > RENEW_AFTER
                    && login_item::status() == login_item::Status::Enabled
                {
                    renewals += 1;
                    let _ = login_item::unregister();
                    let _ = login_item::register();
                }
                let following = {
                    let Ok(mut session) = self.session.lock() else {
                        return;
                    };
                    // Nothing followed yet, or a feed that has stayed down: the
                    // sign-in may have ended or changed outside the app.
                    let live = self.listeners.lock().is_ok_and(|listeners| listeners.live);
                    if session.scope.is_none() || !live {
                        self.read_sign_in(&mut session);
                    }
                    session.scope.is_some()
                };
                std::thread::sleep(if following {
                    Duration::from_secs(60)
                } else {
                    Duration::from_secs(20)
                });
            }
        }

        /// Hands over to the new copy once the executable has been replaced: the
        /// watch is stopped and this process becomes the new binary in place, so
        /// whoever started it (launchd, or the app) still holds the same process.
        fn make_way_if_stale(&self) {
            static HANDOVER: Mutex<()> = Mutex::new(());
            let Some(stamp) = &self.stamp else { return };
            if !stamp.stale() {
                return;
            }
            let _one_at_a_time = HANDOVER.lock();
            if let Ok(mut session) = self.session.lock() {
                self.end(&mut session);
            }
            // An installer is still writing while the file keeps changing.
            let started = Instant::now();
            let mut seen = Stamp::of(&stamp.path);
            while started.elapsed() < SETTLE {
                std::thread::sleep(Duration::from_secs(1));
                let now = Stamp::of(&stamp.path);
                if now.is_some() && now == seen {
                    let error = Command::new(&stamp.path).arg("--agent").exec();
                    let _ = error;
                    break;
                }
                seen = now;
            }
            // Gone, or it would not start: leave it to whoever started this one.
            std::process::exit(STALE);
        }

        /// Follows whoever the CLI is signed in as, restarting the watch when that
        /// changed. A CLI that cannot say keeps what is running.
        fn read_sign_in(self: &Arc<Self>, session: &mut Session) {
            match self.cli.auth_status() {
                Ok(status) if status.authenticated => {
                    let scope = status.scope();
                    if session.scope.as_deref() != Some(scope.as_str()) {
                        self.end(session);
                        self.begin(session, scope);
                    }
                }
                Ok(_) => self.end(session),
                Err(_) => {}
            }
        }

        fn end(&self, session: &mut Session) {
            self.generation.fetch_add(1, Ordering::SeqCst);
            session.watcher = None;
            session.scope = None;
            if let Ok(mut listeners) = self.listeners.lock() {
                listeners.live = false;
                listeners.scope = None;
                for (_, stream) in listeners.streams.drain(..) {
                    let _ = stream.shutdown(std::net::Shutdown::Both);
                }
            }
        }

        fn begin(self: &Arc<Self>, session: &mut Session, scope: String) {
            let generation = self.generation.load(Ordering::SeqCst);
            let cache = self.cache.as_ref().map(|cache| cache.scoped(&scope));
            // Each run of the watch is checked against the sign-in before any
            // of its lines count: the CLI may have been pointed at another
            // account since the last one.
            let confirmed = Arc::new(AtomicBool::new(false));
            if let Ok(mut listeners) = self.listeners.lock() {
                listeners.scope = Some(scope.clone());
            }
            let hearing = self.clone();
            let heard_scope = scope.clone();
            let heard_confirmed = confirmed.clone();
            let agent = self.clone();
            session.watcher = Some(Watcher::start_tapped(
                &self.cli,
                Box::new(move |line| {
                    hearing.hear(generation, &heard_scope, &heard_confirmed, line);
                }),
                move |change| {
                    if agent.generation.load(Ordering::SeqCst) == generation
                        && confirmed.load(Ordering::SeqCst)
                    {
                        agent.apply(cache.as_ref(), generation, change);
                    }
                },
            ));
            session.scope = Some(scope);
        }

        /// Every line of the feed, before it is acted on: checked against the
        /// session and the sign-in, then passed on to the apps reading it.
        fn hear(
            self: &Arc<Self>,
            generation: u64,
            scope: &str,
            confirmed: &AtomicBool,
            line: &str,
        ) {
            if self.generation.load(Ordering::SeqCst) != generation {
                return;
            }
            let ended = matches!(watch::parse(line), Some(Change::Disconnected));
            if !ended && !confirmed.load(Ordering::SeqCst) {
                match self.cli.auth_status() {
                    Ok(status) if status.authenticated && status.scope() == scope => {
                        confirmed.store(true, Ordering::SeqCst);
                    }
                    // Someone else is signed in, or no one: this watch is not
                    // the one to follow. The sign-in is read again off this
                    // thread, which that ends.
                    Ok(_) => {
                        let agent = self.clone();
                        std::thread::spawn(move || {
                            if let Ok(mut session) = agent.session.lock() {
                                agent.read_sign_in(&mut session);
                            }
                        });
                        return;
                    }
                    Err(_) => return,
                }
            }
            pass_on(&self.listeners, &self.generation, generation, line);
            if ended {
                confirmed.store(false, Ordering::SeqCst);
            }
        }

        fn watched(&self) -> bool {
            self.listeners
                .lock()
                .is_ok_and(|listeners| !listeners.streams.is_empty())
        }

        /// Does for one change what the app does when it is open: the cache
        /// always, and the reconciling reads and the notification only while no
        /// app is there to do them itself.
        fn apply(&self, cache: Option<&CacheHandle>, generation: u64, change: Change) {
            let current = || self.generation.load(Ordering::SeqCst) == generation;
            match change {
                // Caught up, at the start or after a gap: whatever happened in
                // between is settled by reading the Imbox again.
                Change::Ready => {
                    if !self.watched() {
                        self.read_box(cache, Mailbox::Imbox, &current);
                    }
                }
                Change::Disconnected => {}
                Change::Resync(mailbox) => {
                    let mailbox = mailbox.unwrap_or(Mailbox::Imbox);
                    if !self.watched() && holds(cache, mailbox) {
                        self.read_box(cache, mailbox, &current);
                    }
                }
                Change::Arrived {
                    mailbox,
                    posting,
                    is_new,
                } => {
                    // A box nobody has opened has no list to add to; a lone row
                    // there would paint as the whole box the first time it is.
                    if holds(cache, mailbox)
                        && let Some(cache) = cache
                    {
                        cache.put_posting(mailbox, &posting);
                    }
                    if self.watched() {
                        return;
                    }
                    let wanted = cache
                        .and_then(|cache| cache.setting("notify_imbox"))
                        .as_deref()
                        == Some("on");
                    // Only where macOS already allows it: asking is the app's to
                    // do, in front of the person, not something to spring on them
                    // from the background.
                    if notify::should_notify_arrival(wanted, false, mailbox, &posting, is_new)
                        && notify::allowed()
                    {
                        notify::post_mail(&posting);
                    }
                    // New Imbox mail is read ahead, so it opens at once, and
                    // opens at all with the network down.
                    if mailbox == Mailbox::Imbox
                        && is_new
                        && let Some(topic_id) = posting.topic_id
                        && let Ok(entries) = self.cli.thread(topic_id)
                    {
                        let pictures = self
                            .cli
                            .thread_html(topic_id)
                            .map(|html| images::proxy_images_in(&html))
                            .unwrap_or_default();
                        if current()
                            && let Some(cache) = cache
                        {
                            cache.store_thread(topic_id, &entries, &pictures);
                        }
                    }
                }
                Change::Touched {
                    mailbox, posting, ..
                } => {
                    if posting.seen || posting.muted {
                        notify::clear_mail(posting.id);
                    }
                    if let Some(cache) = cache {
                        cache.touch_posting(mailbox, &posting);
                    }
                }
                Change::Gone {
                    mailbox,
                    posting_id,
                } => {
                    notify::clear_mail(posting_id);
                    if let Some(cache) = cache {
                        cache.drop_posting(mailbox, posting_id);
                    }
                }
            }
        }

        fn read_box(
            &self,
            cache: Option<&CacheHandle>,
            mailbox: Mailbox,
            current: &dyn Fn() -> bool,
        ) {
            let Some(cache) = cache else { return };
            if let Ok(page) = crate::app::fetch_initial_box_page(&self.cli, mailbox)
                && current()
            {
                cache.store_snapshot(mailbox, &page.postings, page.next_page.as_deref());
            }
        }

        /// One connection: its first line says what it wants.
        fn answer(self: &Arc<Self>, mut stream: UnixStream) {
            let _ = stream.set_read_timeout(Some(ANSWER));
            let _ = stream.set_write_timeout(Some(DELIVERY));
            let Ok(reader) = stream.try_clone() else {
                return;
            };
            let mut reader = BufReader::new(reader);
            let mut line = String::new();
            if reader.read_line(&mut line).is_err() {
                return;
            }
            let Ok(hello) = serde_json::from_str::<Value>(&line) else {
                return;
            };
            match hello.get("hello").and_then(Value::as_str) {
                Some("status") => {
                    let (scope, live) = self
                        .listeners
                        .lock()
                        .map(|listeners| (listeners.scope.clone(), listeners.live))
                        .unwrap_or((None, false));
                    let _ = say(
                        &mut stream,
                        &json!({ "agent": "status", "scope": scope, "live": live }),
                    );
                }
                Some("reload") => {
                    if let Ok(mut session) = self.session.lock() {
                        self.read_sign_in(&mut session);
                    }
                    let _ = say(&mut stream, &json!({ "agent": "ok" }));
                }
                Some("quit") => {
                    if let Ok(mut session) = self.session.lock() {
                        self.end(&mut session);
                    }
                    let _ = say(&mut stream, &json!({ "agent": "ok" }));
                    if let Some(path) = socket_path() {
                        let _ = fs::remove_file(path);
                    }
                    std::process::exit(0);
                }
                Some("subscribe") => {
                    // An app from a newer copy of this file means this process
                    // is the old one: hand over, and the app asks again.
                    self.make_way_if_stale();
                    let scope = hello.get("scope").and_then(Value::as_str);
                    let same_build =
                        hello.get("exe").and_then(Value::as_str).map(str::to_owned) == exe_path();
                    let following = if same_build {
                        self.follows(scope)
                    } else {
                        None
                    };
                    let Some(generation) = following else {
                        let _ = say(&mut stream, &json!({ "agent": "no" }));
                        return;
                    };
                    let Some(id) = self.join(&mut stream, generation) else {
                        return;
                    };
                    // The app says nothing more; the read ends when it leaves.
                    let _ = stream.set_read_timeout(None);
                    let mut rest = [0u8; 64];
                    while matches!(reader.read(&mut rest), Ok(read) if read > 0) {}
                    if let Ok(mut listeners) = self.listeners.lock() {
                        listeners.streams.retain(|(listener, _)| *listener != id);
                    }
                }
                _ => {}
            }
        }

        /// The session that follows `scope`, if the agent does, reading the
        /// sign-in again when it does not: the app has just signed in or
        /// switched account.
        fn follows(self: &Arc<Self>, scope: Option<&str>) -> Option<u64> {
            let scope = scope?;
            let mut session = self.session.lock().ok()?;
            if session.scope.as_deref() != Some(scope) {
                self.read_sign_in(&mut session);
            }
            (session.scope.as_deref() == Some(scope))
                .then(|| self.generation.load(Ordering::SeqCst))
        }

        /// Adds an app to the feed, telling it first where the feed stands. The
        /// session is checked again under the listeners' lock: one that ended
        /// in between has already let its listeners go, and must not gain one.
        fn join(&self, stream: &mut UnixStream, generation: u64) -> Option<u64> {
            let mut listeners = self.listeners.lock().ok()?;
            if self.generation.load(Ordering::SeqCst) != generation {
                return None;
            }
            say(stream, &json!({ "agent": "ok" }))?;
            let state = if listeners.live {
                watch::READY
            } else {
                watch::DISCONNECTED
            };
            stream.write_all(format!("{state}\n").as_bytes()).ok()?;
            let id = listeners.next;
            listeners.next += 1;
            listeners.streams.push((id, stream.try_clone().ok()?));
            Some(id)
        }
    }

    fn holds(cache: Option<&CacheHandle>, mailbox: Mailbox) -> bool {
        mailbox == Mailbox::Imbox || cache.is_some_and(|cache| cache.page(mailbox).is_some())
    }

    /// Sends one line of the feed to every app reading it, and keeps note of
    /// whether the feed is live. An app that stopped reading is dropped.
    ///
    /// `generation` is the session the line came from. It is compared under the
    /// lock: a session that ends bumps the count before it lets its listeners
    /// go, so a line still in hand from the old one cannot reach the new one's.
    fn pass_on(listeners: &Mutex<Listeners>, current: &AtomicU64, generation: u64, line: &str) {
        let Ok(mut listeners) = listeners.lock() else {
            return;
        };
        if current.load(Ordering::SeqCst) != generation {
            return;
        }
        match watch::parse(line) {
            Some(Change::Ready) => listeners.live = true,
            Some(Change::Disconnected) => listeners.live = false,
            _ => {}
        }
        let text = format!("{line}\n");
        listeners.streams.retain_mut(|(_, stream)| {
            let sent = stream.write_all(text.as_bytes()).is_ok();
            if !sent {
                let _ = stream.shutdown(std::net::Shutdown::Both);
            }
            sent
        });
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn pair() -> (UnixStream, UnixStream) {
            UnixStream::pair().expect("socket pair")
        }

        fn listeners() -> Mutex<Listeners> {
            Mutex::new(Listeners {
                next: 0,
                streams: Vec::new(),
                live: false,
                scope: None,
            })
        }

        #[test]
        fn a_line_is_passed_on_as_written_and_the_feeds_state_is_kept() {
            let (agent_end, app_end) = pair();
            let listeners = listeners();
            listeners.lock().unwrap().streams.push((0, agent_end));

            pass_on(&listeners, &AtomicU64::new(0), 0, watch::READY);
            assert!(listeners.lock().unwrap().live);
            let posting = r#"{"change":"deleted","box":{"kind":"imbox"},"posting_id":7}"#;
            pass_on(&listeners, &AtomicU64::new(0), 0, posting);
            pass_on(&listeners, &AtomicU64::new(0), 0, watch::DISCONNECTED);
            assert!(!listeners.lock().unwrap().live);

            let mut lines = BufReader::new(app_end).lines();
            assert_eq!(lines.next().unwrap().unwrap(), watch::READY);
            assert_eq!(lines.next().unwrap().unwrap(), posting);
            assert_eq!(lines.next().unwrap().unwrap(), watch::DISCONNECTED);
        }

        #[test]
        fn an_app_that_left_is_dropped_from_the_feed() {
            let (agent_end, app_end) = pair();
            let listeners = listeners();
            listeners.lock().unwrap().streams.push((0, agent_end));
            drop(app_end);

            pass_on(&listeners, &AtomicU64::new(0), 0, watch::READY);
            assert!(listeners.lock().unwrap().streams.is_empty());
        }

        #[test]
        fn a_line_from_a_session_that_ended_reaches_no_one() {
            let (agent_end, app_end) = pair();
            let listeners = listeners();
            listeners.lock().unwrap().streams.push((0, agent_end));

            // The session moved on from 3 to 4 while the old watch held a line.
            pass_on(&listeners, &AtomicU64::new(4), 3, watch::READY);
            assert!(!listeners.lock().unwrap().live);
            app_end
                .set_read_timeout(Some(Duration::from_millis(50)))
                .unwrap();
            let mut nothing = String::new();
            assert!(BufReader::new(app_end).read_line(&mut nothing).is_err());
        }

        #[test]
        fn one_line_is_read_and_the_rest_is_left_on_the_stream() {
            let (mut agent_end, mut app_end) = pair();
            agent_end
                .write_all(b"{\"agent\":\"ok\"}\n{\"change\":\"ready\"}\n")
                .unwrap();
            let answer = hear(&mut app_end).expect("the answer");
            assert_eq!(answer.get("agent").and_then(Value::as_str), Some("ok"));
            let mut rest = String::new();
            BufReader::new(app_end).read_line(&mut rest).unwrap();
            assert_eq!(rest.trim_end(), watch::READY);
        }

        #[test]
        fn a_replaced_executable_is_stale_and_an_untouched_one_is_not() {
            let dir = std::env::temp_dir().join(format!("hey-agent-stamp-{}", std::process::id()));
            fs::create_dir_all(&dir).unwrap();
            let path = dir.join("exe");
            fs::write(&path, b"one").unwrap();
            let stamp = Stamp {
                seen: Stamp::of(&path).unwrap(),
                path: path.clone(),
            };
            assert!(!stamp.stale());
            fs::write(&path, b"another").unwrap();
            assert!(stamp.stale());
            fs::remove_file(&path).unwrap();
            assert!(stamp.stale());
            let _ = fs::remove_dir_all(&dir);
        }
    }
}
