//! Local SQLite cache: instant lists and threads, and reading with no network.
//!
//! Everything here is best effort. A cache that cannot open, read or write is
//! silently treated as no cache, because the CLI still has to work without it.
//!
//! Mail data is scoped to the HEY identity and account filter that produced it.
//! Preferences live beside it but are not disposable: a schema change drops only
//! the mail snapshot, never the user's settings.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};

use rusqlite::{Connection, TransactionBehavior, params};

use crate::hey::{BoxPage, Entry, Mailbox, Posting};

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS postings (
    account    TEXT    NOT NULL,
    mailbox    TEXT    NOT NULL,
    position   INTEGER NOT NULL,
    posting_id INTEGER NOT NULL,
    body       TEXT    NOT NULL,
    PRIMARY KEY (account, mailbox, posting_id)
);
CREATE INDEX IF NOT EXISTS postings_order ON postings (account, mailbox, position);
CREATE TABLE IF NOT EXISTS boxes (
    account   TEXT NOT NULL,
    mailbox   TEXT NOT NULL,
    next_page TEXT,
    PRIMARY KEY (account, mailbox)
);
CREATE TABLE IF NOT EXISTS threads (
    account    TEXT    NOT NULL,
    topic_id   INTEGER NOT NULL,
    entries    TEXT    NOT NULL,
    pictures   TEXT    NOT NULL DEFAULT '[]',
    fetched_at TEXT    NOT NULL,
    PRIMARY KEY (account, topic_id)
);
CREATE TABLE IF NOT EXISTS settings (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS sender_render (
    email TEXT PRIMARY KEY,
    mode  TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS drafts (
    account    TEXT NOT NULL,
    key        TEXT NOT NULL,
    recipient  TEXT NOT NULL,
    subject    TEXT NOT NULL,
    body       TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    PRIMARY KEY (account, key)
);
";

/// Bumped when the mail snapshot shape changes. Only the disposable mail tables
/// are dropped; settings and per-sender choices survive.
const SCHEMA_VERSION: i64 = 7;

/// How long a write waits for the other process to finish its own.
const BUSY_WAIT: std::time::Duration = std::time::Duration::from_secs(3);

/// Threads nobody has opened for this long are dropped on startup.
const THREAD_DAYS: &str = "-30 days";

struct Cache {
    connection: Connection,
}

/// A locally saved compose session. HEY drafts are a separate, server-side
/// feature; these keep an unfinished sheet safe across restarts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DraftRecord {
    pub key: String,
    pub recipient: String,
    pub subject: String,
    pub body: String,
}

/// A handle the UI thread and the worker threads share.
#[derive(Clone)]
pub struct CacheHandle {
    inner: Arc<Mutex<Cache>>,
    /// HEY install + account filter. Mail rows are partitioned by this value.
    scope: Arc<Mutex<String>>,
    /// While set, mail read from HEY is not written: the account it would be
    /// filed under has not been confirmed yet.
    held: Arc<AtomicBool>,
}

impl CacheHandle {
    /// The cache on disk, or `None` when it cannot be opened.
    pub fn open() -> Option<Self> {
        let custom_path = std::env::var_os("HEY_DESKTOP_CACHE").is_some();
        let path = cache_path()?;
        if let Some(parent) = path.parent() {
            if custom_path {
                // A caller-chosen location may be a shared directory; only the
                // database file itself is forced owner-only.
                fs::create_dir_all(parent).ok()?;
            } else {
                create_private_dir(parent)?;
            }
        }
        let connection = open_private_database(&path)?;
        Some(Self::prepare(connection))
    }

    fn prepare(connection: Connection) -> Self {
        // The app and its background agent both write here. Write-ahead logging
        // lets one read while the other writes, and a writer that finds the file
        // busy waits its turn instead of silently losing the row.
        let _ = connection.pragma_update(None, "journal_mode", "WAL");
        let _ = connection.busy_timeout(BUSY_WAIT);
        let version: i64 = connection
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap_or(0);
        if version != SCHEMA_VERSION {
            // Mail is a disposable snapshot. Preferences are not.
            let _ = connection.execute_batch(
                "DROP TABLE IF EXISTS postings; DROP TABLE IF EXISTS boxes; DROP TABLE IF EXISTS threads;",
            );
        }
        let _ = connection.execute_batch(SCHEMA);
        let _ = connection.execute_batch(&format!("PRAGMA user_version = {SCHEMA_VERSION}"));
        let _ = connection.execute(
            "DELETE FROM threads WHERE fetched_at < datetime('now', ?1)",
            params![THREAD_DAYS],
        );
        Self {
            inner: Arc::new(Mutex::new(Cache { connection })),
            scope: Arc::new(Mutex::new("default".to_owned())),
            held: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Selects the HEY identity/account filter subsequent mail operations use.
    pub fn set_scope(&self, scope: &str) {
        if let Ok(mut current) = self.scope.lock() {
            *current = scope.to_owned();
        }
    }

    /// A handle on the same database pinned to `scope`, whatever the original
    /// handle is later pointed at. Work started for one account keeps writing to
    /// that account's rows after the session moves on.
    pub fn scoped(&self, scope: &str) -> Self {
        Self {
            inner: self.inner.clone(),
            scope: Arc::new(Mutex::new(scope.to_owned())),
            held: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Stops (or resumes) writing mail through this handle. Reading, settings
    /// and drafts are unaffected.
    pub fn hold_mail(&self, held: bool) {
        self.held.store(held, Ordering::SeqCst);
    }

    fn held(&self) -> bool {
        self.held.load(Ordering::SeqCst)
    }

    fn scope(&self) -> String {
        self.scope
            .lock()
            .map(|scope| scope.clone())
            .unwrap_or_else(|_| "default".to_owned())
    }

    /// The stored snapshot for a mailbox, in display order.
    pub fn page(&self, mailbox: Mailbox) -> Option<BoxPage> {
        let scope = self.scope();
        let cache = self.inner.lock().ok()?;
        read_page(&cache, &scope, mailbox)
    }

    /// Replaces a mailbox's snapshot with a freshly fetched first page.
    #[cfg(test)]
    pub fn store_page(&self, mailbox: Mailbox, page: &BoxPage) {
        if self.held() {
            return;
        }
        let scope = self.scope();
        if let Ok(mut cache) = self.inner.lock() {
            let _ = write_snapshot(
                &mut cache,
                &scope,
                mailbox,
                &page.postings,
                page.next_page.as_deref(),
            );
        }
    }

    /// Stores a complete in-memory snapshot after a refresh has reconciled it.
    pub fn store_snapshot(&self, mailbox: Mailbox, postings: &[Posting], next_page: Option<&str>) {
        if self.held() {
            return;
        }
        let scope = self.scope();
        if let Ok(mut cache) = self.inner.lock() {
            let _ = write_snapshot(&mut cache, &scope, mailbox, postings, next_page);
        }
    }

    /// Appends a fetched later page, skipping rows the snapshot already holds.
    pub fn append_page(&self, mailbox: Mailbox, page: &BoxPage) {
        if self.held() {
            return;
        }
        let scope = self.scope();
        if let Ok(mut cache) = self.inner.lock() {
            let _ = append_page(&mut cache, &scope, mailbox, page);
        }
    }

    pub fn thread(&self, topic_id: i64) -> Option<(Vec<Entry>, Vec<String>)> {
        let scope = self.scope();
        let cache = self.inner.lock().ok()?;
        read_thread(&cache, &scope, topic_id)
    }

    /// Puts a posting the live feed carried into a mailbox's stored list. A posting
    /// the list already holds keeps its position and takes the new body; a new one
    /// goes on top, which is where mail arrives.
    pub fn put_posting(&self, mailbox: Mailbox, posting: &Posting) {
        if self.held() {
            return;
        }
        let scope = self.scope();
        let Ok(cache) = self.inner.lock() else {
            return;
        };
        write_live_posting(&cache, &scope, mailbox, posting);
    }

    /// Updates a posting only when this mailbox already holds it. Used for
    /// `updated` events, which must never insert an old row at the top.
    pub fn touch_posting(&self, mailbox: Mailbox, posting: &Posting) {
        if self.held() {
            return;
        }
        let scope = self.scope();
        let Ok(cache) = self.inner.lock() else {
            return;
        };
        let Ok(body) = serde_json::to_string(posting) else {
            return;
        };
        let _ = cache.connection.execute(
            "UPDATE postings SET body = ?1
             WHERE account = ?2 AND mailbox = ?3 AND posting_id = ?4",
            params![body, scope, mailbox.cli_name(), posting.id],
        );
    }

    /// Drops a posting the feed says left a mailbox.
    pub fn drop_posting(&self, mailbox: Mailbox, posting_id: i64) {
        if self.held() {
            return;
        }
        let scope = self.scope();
        let Ok(cache) = self.inner.lock() else {
            return;
        };
        let _ = cache.connection.execute(
            "DELETE FROM postings WHERE account = ?1 AND mailbox = ?2 AND posting_id = ?3",
            params![scope, mailbox.cli_name(), posting_id],
        );
    }

    pub fn store_thread(&self, topic_id: i64, entries: &[Entry], pictures: &[String]) {
        if self.held() {
            return;
        }
        let scope = self.scope();
        if let Ok(cache) = self.inner.lock() {
            let _ = write_thread(&cache, &scope, topic_id, entries, pictures);
        }
    }

    /// Saves an unfinished compose sheet under a stable key ("new", "reply:ID",
    /// "forward:ID"). Returns false when the cache is unavailable.
    pub fn save_draft(&self, key: &str, recipient: &str, subject: &str, body: &str) -> bool {
        let scope = self.scope();
        let Ok(cache) = self.inner.lock() else {
            return false;
        };
        cache
            .connection
            .execute(
                "INSERT INTO drafts (account, key, recipient, subject, body, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, datetime('now'))
                 ON CONFLICT(account, key) DO UPDATE SET
                     recipient = excluded.recipient,
                     subject = excluded.subject,
                     body = excluded.body,
                     updated_at = excluded.updated_at",
                params![scope, key, recipient, subject, body],
            )
            .is_ok()
    }

    pub fn draft(&self, key: &str) -> Option<DraftRecord> {
        let scope = self.scope();
        let cache = self.inner.lock().ok()?;
        cache
            .connection
            .query_row(
                "SELECT key, recipient, subject, body FROM drafts
                 WHERE account = ?1 AND key = ?2",
                params![scope, key],
                |row| {
                    Ok(DraftRecord {
                        key: row.get(0)?,
                        recipient: row.get(1)?,
                        subject: row.get(2)?,
                        body: row.get(3)?,
                    })
                },
            )
            .ok()
    }

    pub fn list_drafts(&self) -> Vec<DraftRecord> {
        let scope = self.scope();
        let Ok(cache) = self.inner.lock() else {
            return Vec::new();
        };
        let Ok(mut stmt)=cache.connection.prepare("SELECT key, recipient, subject, body FROM drafts WHERE account = ?1 ORDER BY updated_at DESC") else{return Vec::new()};
        stmt.query_map(params![scope], |row| {
            Ok(DraftRecord {
                key: row.get(0)?,
                recipient: row.get(1)?,
                subject: row.get(2)?,
                body: row.get(3)?,
            })
        })
        .ok()
        .map(|rows| rows.filter_map(Result::ok).collect())
        .unwrap_or_default()
    }

    pub fn delete_draft(&self, key: &str) {
        let scope = self.scope();
        if let Ok(cache) = self.inner.lock() {
            let _ = cache.connection.execute(
                "DELETE FROM drafts WHERE account = ?1 AND key = ?2",
                params![scope, key],
            );
        }
    }

    /// Drops the disposable mail snapshot. Preferences and saved drafts remain.
    pub fn clear_mail(&self) {
        if let Ok(cache) = self.inner.lock() {
            let _ = cache
                .connection
                .execute_batch("DELETE FROM postings; DELETE FROM boxes; DELETE FROM threads;");
        }
    }

    /// One global setting, as stored under `key`.
    pub fn setting(&self, key: &str) -> Option<String> {
        let cache = self.inner.lock().ok()?;
        cache
            .connection
            .query_row(
                "SELECT value FROM settings WHERE key = ?1",
                params![key],
                |row| row.get(0),
            )
            .ok()
    }

    pub fn set_setting(&self, key: &str, value: &str) {
        if let Ok(cache) = self.inner.lock() {
            let _ = cache.connection.execute(
                "INSERT INTO settings (key, value) VALUES (?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![key, value],
            );
        }
    }

    /// How a sender's mail is read when it does not render right: `"rich"`, or
    /// nothing when no choice was remembered.
    pub fn sender_render_mode(&self, email: &str) -> Option<String> {
        let cache = self.inner.lock().ok()?;
        cache
            .connection
            .query_row(
                "SELECT mode FROM sender_render WHERE email = ?1",
                params![email],
                |row| row.get(0),
            )
            .ok()
    }

    pub fn set_sender_render_mode(&self, email: &str, mode: &str) {
        if let Ok(cache) = self.inner.lock() {
            let _ = cache.connection.execute(
                "INSERT INTO sender_render (email, mode) VALUES (?1, ?2)
                 ON CONFLICT(email) DO UPDATE SET mode = excluded.mode",
                params![email, mode],
            );
        }
    }

    /// Every remembered sender choice, for the settings pane.
    pub fn sender_render_modes(&self) -> Vec<(String, String)> {
        let Ok(cache) = self.inner.lock() else {
            return Vec::new();
        };
        let Ok(mut statement) = cache
            .connection
            .prepare("SELECT email, mode FROM sender_render ORDER BY email")
        else {
            return Vec::new();
        };
        statement
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .ok()
            .map(|rows| rows.flatten().collect())
            .unwrap_or_default()
    }

    /// Forgets a sender's remembered rendering choice.
    pub fn remove_sender_render_mode(&self, email: &str) {
        if let Ok(cache) = self.inner.lock() {
            let _ = cache
                .connection
                .execute("DELETE FROM sender_render WHERE email = ?1", params![email]);
        }
    }

    #[cfg(test)]
    fn in_memory() -> Self {
        Self::prepare(Connection::open_in_memory().expect("in-memory database"))
    }
}

/// Replaces a mailbox snapshot with `postings` and its continuation cursor.
fn write_snapshot(
    cache: &mut Cache,
    account: &str,
    mailbox: Mailbox,
    postings: &[Posting],
    next_page: Option<&str>,
) -> rusqlite::Result<()> {
    let transaction = cache
        .connection
        .transaction_with_behavior(TransactionBehavior::Immediate)?;
    transaction.execute(
        "DELETE FROM postings WHERE account = ?1 AND mailbox = ?2",
        params![account, mailbox.cli_name()],
    )?;
    for (position, posting) in postings.iter().enumerate() {
        let Ok(body) = serde_json::to_string(posting) else {
            continue;
        };
        transaction.execute(
            "INSERT INTO postings (account, mailbox, position, posting_id, body)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                account,
                mailbox.cli_name(),
                position as i64,
                posting.id,
                body
            ],
        )?;
    }
    transaction.execute(
        "INSERT INTO boxes (account, mailbox, next_page) VALUES (?1, ?2, ?3)
         ON CONFLICT(account, mailbox) DO UPDATE SET next_page = excluded.next_page",
        params![account, mailbox.cli_name(), next_page],
    )?;
    transaction.commit()
}

/// Appends only rows the snapshot does not already hold, preserving the order of
/// both the existing rows and the new page.
fn append_page(
    cache: &mut Cache,
    account: &str,
    mailbox: Mailbox,
    page: &BoxPage,
) -> rusqlite::Result<()> {
    // Taking the write lock up front: a transaction that reads first and writes
    // later fails outright when the other process wrote in between.
    let transaction = cache
        .connection
        .transaction_with_behavior(TransactionBehavior::Immediate)?;
    let mut position: i64 = transaction.query_row(
        "SELECT COALESCE(MAX(position), -1) + 1 FROM postings
         WHERE account = ?1 AND mailbox = ?2",
        params![account, mailbox.cli_name()],
        |row| row.get(0),
    )?;
    for posting in &page.postings {
        let exists: bool = transaction.query_row(
            "SELECT EXISTS(
                SELECT 1 FROM postings
                WHERE account = ?1 AND mailbox = ?2 AND posting_id = ?3
             )",
            params![account, mailbox.cli_name(), posting.id],
            |row| row.get(0),
        )?;
        if exists {
            continue;
        }
        let Ok(body) = serde_json::to_string(posting) else {
            continue;
        };
        transaction.execute(
            "INSERT INTO postings (account, mailbox, position, posting_id, body)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![account, mailbox.cli_name(), position, posting.id, body],
        )?;
        position += 1;
    }
    transaction.execute(
        "INSERT INTO boxes (account, mailbox, next_page) VALUES (?1, ?2, ?3)
         ON CONFLICT(account, mailbox) DO UPDATE SET next_page = excluded.next_page",
        params![account, mailbox.cli_name(), page.next_page],
    )?;
    transaction.commit()
}

/// Stores one posting the live feed carried. A posting already stored keeps its
/// position; a new one takes the position just above the first stored row.
fn write_live_posting(cache: &Cache, account: &str, mailbox: Mailbox, posting: &Posting) {
    let Ok(body) = serde_json::to_string(posting) else {
        return;
    };
    let _ = cache.connection.execute(
        "INSERT INTO postings (account, mailbox, position, posting_id, body)
         VALUES (
             ?1,
             ?2,
             (SELECT COALESCE(MIN(position), 0) - 1 FROM postings
              WHERE account = ?1 AND mailbox = ?2),
             ?3,
             ?4
         )
         ON CONFLICT(account, mailbox, posting_id) DO UPDATE SET body = excluded.body",
        params![account, mailbox.cli_name(), posting.id, body],
    );
}

fn read_page(cache: &Cache, account: &str, mailbox: Mailbox) -> Option<BoxPage> {
    // One read transaction, so the rows and the cursor come from the same
    // snapshot even while the other process replaces it.
    let reading = cache.connection.unchecked_transaction().ok()?;
    let page = read_page_rows(cache, account, mailbox);
    let _ = reading.finish();
    page
}

fn read_page_rows(cache: &Cache, account: &str, mailbox: Mailbox) -> Option<BoxPage> {
    let mut statement = cache
        .connection
        .prepare(
            "SELECT body FROM postings
             WHERE account = ?1 AND mailbox = ?2 ORDER BY position",
        )
        .ok()?;
    let rows = statement
        .query_map(params![account, mailbox.cli_name()], |row| {
            row.get::<_, String>(0)
        })
        .ok()?;
    let postings: Vec<Posting> = rows
        .flatten()
        .filter_map(|body| serde_json::from_str(&body).ok())
        .collect();
    if postings.is_empty() {
        return None;
    }

    let next_page = cache
        .connection
        .query_row(
            "SELECT next_page FROM boxes WHERE account = ?1 AND mailbox = ?2",
            params![account, mailbox.cli_name()],
            |row| row.get::<_, Option<String>>(0),
        )
        .ok()
        .flatten();

    Some(BoxPage {
        postings,
        next_page,
    })
}

fn read_thread(cache: &Cache, account: &str, topic_id: i64) -> Option<(Vec<Entry>, Vec<String>)> {
    let (entries, pictures): (String, String) = cache
        .connection
        .query_row(
            "SELECT entries, pictures FROM threads
             WHERE account = ?1 AND topic_id = ?2",
            params![account, topic_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .ok()?;
    let entries: Vec<Entry> = serde_json::from_str(&entries).ok()?;
    let pictures: Vec<String> = serde_json::from_str(&pictures).unwrap_or_default();
    (!entries.is_empty()).then_some((entries, pictures))
}

fn write_thread(
    cache: &Cache,
    account: &str,
    topic_id: i64,
    entries: &[Entry],
    pictures: &[String],
) -> rusqlite::Result<()> {
    let Ok(body) = serde_json::to_string(entries) else {
        return Ok(());
    };
    let pictures = serde_json::to_string(pictures).unwrap_or_else(|_| "[]".to_owned());
    cache.connection.execute(
        "INSERT INTO threads (account, topic_id, entries, pictures, fetched_at)
         VALUES (?1, ?2, ?3, ?4, datetime('now'))
         ON CONFLICT(account, topic_id) DO UPDATE SET
             entries = excluded.entries,
             pictures = excluded.pictures,
             fetched_at = excluded.fetched_at",
        params![account, topic_id, body, pictures],
    )?;
    Ok(())
}

fn create_private_dir(path: &Path) -> Option<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    builder.mode(0o700);
    builder.create(path).ok()?;
    #[cfg(unix)]
    fs::set_permissions(path, fs::Permissions::from_mode(0o700)).ok()?;
    Some(())
}

/// Creates the database owner-only before SQLite opens it, so mail is never
/// briefly readable through a process-default umask.
fn open_private_database(path: &Path) -> Option<Connection> {
    let mut options = fs::OpenOptions::new();
    options.read(true).write(true).create(true);
    #[cfg(unix)]
    options.mode(0o600);
    options.open(path).ok()?;
    #[cfg(unix)]
    let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
    Connection::open(path).ok()
}

/// The private directory the cache lives in, where the background agent also
/// keeps its socket and lock.
pub fn data_dir() -> Option<PathBuf> {
    let custom_path = std::env::var_os("HEY_DESKTOP_CACHE").is_some();
    let dir = cache_path()?.parent()?.to_path_buf();
    if custom_path {
        fs::create_dir_all(&dir).ok()?;
    } else {
        create_private_dir(&dir)?;
    }
    Some(dir)
}

/// `HEY_DESKTOP_CACHE` overrides the file, for tests and for a throwaway cache.
fn cache_path() -> Option<PathBuf> {
    if let Ok(path) = std::env::var("HEY_DESKTOP_CACHE") {
        return Some(PathBuf::from(path));
    }
    let home = PathBuf::from(std::env::var("HOME").ok()?);

    #[cfg(target_os = "macos")]
    let path = home
        .join("Library")
        .join("Application Support")
        .join("HEY Desktop")
        .join("cache.db");

    #[cfg(not(target_os = "macos"))]
    let path = std::env::var("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| home.join(".local").join("share"))
        .join("hey-desktop")
        .join("cache.db");

    Some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(json: &str) -> BoxPage {
        serde_json::from_str(json).expect("box page")
    }

    fn thread(json: &str) -> Vec<Entry> {
        serde_json::from_str(json).expect("thread")
    }

    #[test]
    fn stores_and_reads_a_page_in_order() {
        let cache = CacheHandle::in_memory();
        assert!(cache.page(Mailbox::Imbox).is_none());

        cache.store_page(
            Mailbox::Imbox,
            &page(
                r#"{"postings": [
                    {"id": 1, "topic_id": 11, "name": "First"},
                    {"id": 2, "topic_id": 12, "name": "Second"}
                ], "next_page": "cursor-2"}"#,
            ),
        );

        let stored = cache.page(Mailbox::Imbox).expect("stored page");
        assert_eq!(stored.postings.len(), 2);
        assert_eq!(stored.postings[0].name, "First");
        assert_eq!(stored.postings[1].topic_id, Some(12));
        assert_eq!(stored.next_page.as_deref(), Some("cursor-2"));
    }

    #[test]
    fn settings_and_sender_choices_are_remembered_and_forgotten() {
        let cache = CacheHandle::in_memory();
        assert_eq!(cache.setting("render_ask"), None);
        cache.set_setting("render_ask", "off");
        assert_eq!(cache.setting("render_ask").as_deref(), Some("off"));
        cache.set_setting("render_ask", "on");
        assert_eq!(cache.setting("render_ask").as_deref(), Some("on"));

        assert_eq!(cache.sender_render_mode("news@example.com"), None);
        cache.set_sender_render_mode("news@example.com", "rich");
        assert_eq!(
            cache.sender_render_mode("news@example.com").as_deref(),
            Some("rich")
        );
        cache.set_sender_render_mode("other@example.com", "rich");
        assert_eq!(
            cache.sender_render_modes(),
            vec![
                ("news@example.com".to_owned(), "rich".to_owned()),
                ("other@example.com".to_owned(), "rich".to_owned())
            ]
        );
        cache.remove_sender_render_mode("news@example.com");
        assert_eq!(cache.sender_render_mode("news@example.com"), None);
        assert_eq!(cache.sender_render_modes().len(), 1);
    }

    #[test]
    fn a_refetched_first_page_replaces_the_whole_snapshot() {
        let cache = CacheHandle::in_memory();
        cache.store_page(
            Mailbox::Imbox,
            &page(r#"{"postings": [{"id": 1, "topic_id": 11}, {"id": 2, "topic_id": 12}]}"#),
        );
        cache.append_page(
            Mailbox::Imbox,
            &page(r#"{"postings": [{"id": 3, "topic_id": 13}], "next_page": "cursor-3"}"#),
        );
        cache.store_page(
            Mailbox::Imbox,
            &page(r#"{"postings": [{"id": 4, "topic_id": 14}], "next_page": "cursor-2"}"#),
        );

        let stored = cache.page(Mailbox::Imbox).expect("stored page");
        assert_eq!(stored.postings.len(), 1);
        assert_eq!(stored.postings[0].id, 4);
        assert_eq!(stored.next_page.as_deref(), Some("cursor-2"));
    }

    #[test]
    fn a_later_page_is_appended_after_the_ones_already_held() {
        let cache = CacheHandle::in_memory();
        cache.store_page(
            Mailbox::Imbox,
            &page(r#"{"postings": [{"id": 1, "topic_id": 11}], "next_page": "cursor-2"}"#),
        );
        cache.append_page(
            Mailbox::Imbox,
            &page(r#"{"postings": [{"id": 2, "topic_id": 12}], "next_page": null}"#),
        );

        let stored = cache.page(Mailbox::Imbox).expect("stored page");
        assert_eq!(stored.postings.len(), 2);
        assert_eq!(stored.postings[0].id, 1);
        assert_eq!(stored.postings[1].id, 2);
        assert_eq!(stored.next_page, None);
    }

    #[test]
    fn appending_a_page_skips_rows_already_in_the_snapshot() {
        let cache = CacheHandle::in_memory();
        cache.store_page(
            Mailbox::Imbox,
            &page(r#"{"postings": [{"id": 1}, {"id": 2}], "next_page": "cursor-2"}"#),
        );
        cache.append_page(
            Mailbox::Imbox,
            &page(r#"{"postings": [{"id": 2}, {"id": 3}], "next_page": null}"#),
        );

        let stored = cache.page(Mailbox::Imbox).expect("stored page");
        let ids: Vec<i64> = stored.postings.iter().map(|posting| posting.id).collect();
        assert_eq!(ids, [1, 2, 3]);
    }

    #[test]
    fn an_updated_posting_never_inserts_an_unknown_row() {
        let cache = CacheHandle::in_memory();
        cache.store_page(
            Mailbox::Imbox,
            &page(r#"{"postings": [{"id": 1, "name": "Old"}]}"#),
        );
        let updated: Posting = serde_json::from_str(r#"{"id": 1, "name": "New"}"#).unwrap();
        let unknown: Posting = serde_json::from_str(r#"{"id": 99, "name": "Elsewhere"}"#).unwrap();
        cache.touch_posting(Mailbox::Imbox, &updated);
        cache.touch_posting(Mailbox::Imbox, &unknown);

        let stored = cache.page(Mailbox::Imbox).expect("stored page");
        assert_eq!(stored.postings.len(), 1);
        assert_eq!(stored.postings[0].name, "New");
    }

    #[test]
    fn mailboxes_and_accounts_do_not_share_stored_rows() {
        let cache = CacheHandle::in_memory();
        cache.set_scope("install-a:all");
        cache.store_page(
            Mailbox::Imbox,
            &page(r#"{"postings": [{"id": 1, "topic_id": 11}]}"#),
        );
        assert!(cache.page(Mailbox::Feed).is_none());

        cache.set_scope("install-b:all");
        assert!(cache.page(Mailbox::Imbox).is_none());
        cache.store_page(
            Mailbox::Imbox,
            &page(r#"{"postings": [{"id": 2, "topic_id": 22}]}"#),
        );
        assert_eq!(cache.page(Mailbox::Imbox).unwrap().postings[0].id, 2);

        cache.set_scope("install-a:all");
        assert_eq!(cache.page(Mailbox::Imbox).unwrap().postings[0].id, 1);
    }

    #[test]
    fn a_pinned_handle_keeps_its_account_when_the_session_moves_on() {
        let cache = CacheHandle::in_memory();
        cache.set_scope("install-a:all");
        let pinned = cache.scoped("install-a:all");
        cache.set_scope("install-b:all");

        let posting = page(r#"{"postings": [{"id": 1, "topic_id": 11}]}"#).postings[0].clone();
        pinned.put_posting(Mailbox::Imbox, &posting);
        assert!(cache.page(Mailbox::Imbox).is_none());
        assert_eq!(pinned.page(Mailbox::Imbox).unwrap().postings[0].id, 1);
    }

    #[test]
    fn held_mail_is_not_written_and_settings_still_are() {
        let cache = CacheHandle::in_memory();
        cache.hold_mail(true);
        cache.store_page(
            Mailbox::Imbox,
            &page(r#"{"postings": [{"id": 1, "topic_id": 11}]}"#),
        );
        let posting = page(r#"{"postings": [{"id": 2, "topic_id": 22}]}"#).postings[0].clone();
        cache.put_posting(Mailbox::Imbox, &posting);
        cache.set_setting("render_ask", "off");
        assert!(cache.page(Mailbox::Imbox).is_none());
        assert_eq!(cache.setting("render_ask").as_deref(), Some("off"));

        cache.hold_mail(false);
        cache.put_posting(Mailbox::Imbox, &posting);
        assert_eq!(cache.page(Mailbox::Imbox).unwrap().postings[0].id, 2);
    }

    #[test]
    fn the_app_and_the_agent_write_the_same_file() {
        let dir = std::env::temp_dir().join(format!("hey-cache-shared-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("cache.db");
        let app = CacheHandle::prepare(open_private_database(&path).unwrap());
        let agent = CacheHandle::prepare(open_private_database(&path).unwrap());

        app.store_page(
            Mailbox::Imbox,
            &page(r#"{"postings": [{"id": 1, "topic_id": 11}], "next_page": "p2"}"#),
        );
        // Mail the agent heard arrive goes on top of the list the app stored.
        let arrived = page(r#"{"postings": [{"id": 2, "topic_id": 22}]}"#).postings[0].clone();
        agent.put_posting(Mailbox::Imbox, &arrived);
        app.append_page(
            Mailbox::Imbox,
            &page(r#"{"postings": [{"id": 3, "topic_id": 33}]}"#),
        );

        let ids = |cache: &CacheHandle| -> Vec<i64> {
            cache
                .page(Mailbox::Imbox)
                .unwrap()
                .postings
                .iter()
                .map(|posting| posting.id)
                .collect()
        };
        assert_eq!(ids(&app), [2, 1, 3]);
        assert_eq!(ids(&agent), [2, 1, 3]);
        drop((app, agent));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_schema_upgrade_keeps_preferences() {
        let connection = Connection::open_in_memory().expect("in-memory database");
        connection
            .execute_batch(
                "CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
                 CREATE TABLE sender_render (email TEXT PRIMARY KEY, mode TEXT NOT NULL);
                 INSERT INTO settings VALUES ('render_ask', 'off');
                 INSERT INTO sender_render VALUES ('news@example.com', 'rich');
                 PRAGMA user_version = 5;",
            )
            .unwrap();
        let cache = CacheHandle::prepare(connection);
        assert_eq!(cache.setting("render_ask").as_deref(), Some("off"));
        assert_eq!(
            cache.sender_render_mode("news@example.com").as_deref(),
            Some("rich")
        );
    }

    #[test]
    fn drafts_are_saved_per_account_and_deleted() {
        let cache = CacheHandle::in_memory();
        cache.set_scope("install-a:all");
        assert!(cache.save_draft("reply:1", "", "", "hello"));
        assert_eq!(cache.draft("reply:1").unwrap().body, "hello");

        cache.set_scope("install-b:all");
        assert!(cache.draft("reply:1").is_none());
        assert!(cache.save_draft("new", "a@example.com", "Subject", "body"));
        assert_eq!(
            cache.draft("new"),
            Some(DraftRecord {
                key: "new".to_owned(),
                recipient: "a@example.com".to_owned(),
                subject: "Subject".to_owned(),
                body: "body".to_owned(),
            })
        );

        cache.delete_draft("new");
        assert!(cache.draft("new").is_none());
    }

    #[test]
    fn stores_and_reads_a_thread() {
        let cache = CacheHandle::in_memory();
        assert!(cache.thread(11).is_none());

        cache.store_thread(
            11,
            &thread(r#"[{"id": 5, "body": "Hello", "creator": {"name": "Maya", "email_address": "maya@example.com"}}]"#),
            &["https://gopher.hey.com/a.png".to_owned()],
        );

        let (stored, pictures) = cache.thread(11).expect("stored thread");
        assert_eq!(stored.len(), 1);
        assert_eq!(stored[0].body, "Hello");
        assert_eq!(stored[0].sender(), "Maya");
        assert_eq!(pictures, vec!["https://gopher.hey.com/a.png".to_owned()]);
        assert!(cache.thread(12).is_none());
    }

    #[test]
    fn storing_a_thread_again_replaces_its_entries() {
        let cache = CacheHandle::in_memory();
        cache.store_thread(11, &thread(r#"[{"id": 5, "body": "Old"}]"#), &[]);
        cache.store_thread(11, &thread(r#"[{"id": 6, "body": "New"}]"#), &[]);

        let (stored, pictures) = cache.thread(11).expect("stored thread");
        assert!(pictures.is_empty());
        assert_eq!(stored.len(), 1);
        assert_eq!(stored[0].body, "New");
    }

    #[test]
    fn lists_saved_drafts_for_current_account_only() {
        let cache = CacheHandle::in_memory();
        cache.set_scope("a");
        cache.save_draft("new", "to", "sub", "body");
        cache.set_scope("b");
        assert!(cache.list_drafts().is_empty());
        cache.set_scope("a");
        assert_eq!(cache.list_drafts().len(), 1);
    }
}
