//! Keeping the app current.
//!
//! `hey watch` follows the mailboxes over HEY's live feed and writes one JSON object
//! per line: a change to a posting, a word from the watch about itself (`ready`,
//! `disconnected`), or `resync` when a box changed more than the feed can list one
//! change at a time. This module runs that process as a child, turns its lines into
//! [`Change`]s, and keeps it running: when the CLI exits or the connection drops, the
//! watch is started again after a wait, so a laptop closing its lid or a network
//! coming and going does not leave the app silently stale.

use std::io::{BufRead, BufReader};
use std::process::Child;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use chrono::{DateTime, Utc};
use serde_json::Value;

use crate::hey::{HeyCli, Mailbox, Posting};

/// How long to wait before starting the watch again after it stops, and the longest
/// that wait grows to while it keeps failing.
const BACKOFF: Duration = Duration::from_secs(2);
const BACKOFF_MAX: Duration = Duration::from_secs(60);

/// The mail changes the app follows. Naming only mail changes keeps the calendars
/// out of the stream, which is the next milestone's business.
const EVENTS: &str = "added,updated,deleted,resync";
/// The watch gives up on its own after this, and the app starts it again. That is
/// what keeps a watch left behind by a crash from living forever: the child outlives
/// a parent that was killed outright, and has nothing else to tell it to stop.
const TIMEOUT: &str = "20m";

/// One line of the feed, in the terms the app thinks in.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    /// The watch is caught up and following: the app is live.
    Ready,
    /// The connection dropped; the watch will catch up and say `ready` again.
    Disconnected,
    /// A box changed too much to list one change at a time: read it again.
    Resync(Option<Mailbox>),
    /// A posting arrived in a box.
    Arrived {
        mailbox: Mailbox,
        posting: Posting,
        /// Unseen, unmuted, and active since the watch last looked.
        is_new: bool,
    },
    /// A posting the app may already show changed.
    Touched {
        mailbox: Mailbox,
        posting: Posting,
        is_new: bool,
    },
    /// A posting left a box.
    Gone { mailbox: Mailbox, posting_id: i64 },
}

/// Reads one line of the feed. Anything the app does not act on — a calendar change,
/// a line that is not JSON — is `None`.
pub fn parse(line: &str) -> Option<Change> {
    let value: Value = serde_json::from_str(line).ok()?;
    match value.get("change")?.as_str()? {
        "ready" => Some(Change::Ready),
        "disconnected" => Some(Change::Disconnected),
        "resync" | "calendar_resync" => Some(Change::Resync(mailbox_of(&value))),
        "added" => some_posting(&value, true),
        "updated" => some_posting(&value, false),
        "deleted" => Some(Change::Gone {
            mailbox: mailbox_of(&value)?,
            posting_id: value.get("posting_id")?.as_i64()?,
        }),
        _ => None,
    }
}

/// The event's own timestamp, used as the replay cursor after a restart.
fn event_time(line: &str) -> Option<DateTime<Utc>> {
    let at = serde_json::from_str::<Value>(line)
        .ok()?
        .get("at")?
        .as_str()?
        .to_owned();
    DateTime::parse_from_rfc3339(&at)
        .ok()
        .map(|at| at.with_timezone(&Utc))
}

fn some_posting(value: &Value, arrived: bool) -> Option<Change> {
    let mailbox = mailbox_of(value)?;
    let mut posting: Posting = serde_json::from_value(value.get("posting")?.clone()).ok()?;
    // The event's posting names its thread at the top level, not inside the posting;
    // without it the row could not be previewed until the next full read.
    if posting.topic_id.is_none() {
        posting.topic_id = value.get("thread_id").and_then(Value::as_i64);
    }
    let is_new = value.get("new").and_then(Value::as_bool).unwrap_or(false);
    Some(if arrived {
        Change::Arrived {
            mailbox,
            posting,
            is_new,
        }
    } else {
        Change::Touched {
            mailbox,
            posting,
            is_new,
        }
    })
}

fn mailbox_of(value: &Value) -> Option<Mailbox> {
    let mailbox = value.get("box")?;
    mailbox
        .get("kind")
        .and_then(Value::as_str)
        .and_then(Mailbox::from_cli_name)
        .or_else(|| {
            mailbox
                .get("name")
                .and_then(Value::as_str)
                .and_then(Mailbox::from_cli_name)
        })
}

/// The running watch. Dropping it stops the child, so quitting the app does not leave
/// a `hey watch` behind.
pub struct Watcher {
    stop: Arc<AtomicBool>,
    child: Arc<Mutex<Option<Child>>>,
}

impl Watcher {
    /// Starts following the mailboxes, handing every change to `deliver` on the
    /// watch's own thread.
    pub fn start(cli: &HeyCli, deliver: impl Fn(Change) + Send + 'static) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let child = Arc::new(Mutex::new(None));
        let thread_stop = stop.clone();
        let thread_child = child.clone();
        let cli = cli.clone();

        thread::spawn(move || {
            let mut wait = BACKOFF;
            // The first run starts clean; later runs replay from the previous
            // run's last event (or its start), so a crash or the 20-minute
            // timeout cannot leave a gap.
            let mut since: Option<DateTime<Utc>> = None;
            while !thread_stop.load(Ordering::SeqCst) {
                let started = std::time::Instant::now();
                let run_started = Utc::now();
                let replay = since.as_ref().map(|since| since.to_rfc3339());
                match cli.watch(EVENTS, TIMEOUT, replay.as_deref()) {
                    Ok(mut watching) => {
                        let stdout = watching.stdout.take();
                        if let Ok(mut slot) = thread_child.lock() {
                            *slot = Some(watching);
                        }
                        if let Some(stdout) = stdout {
                            for line in BufReader::new(stdout).lines() {
                                if thread_stop.load(Ordering::SeqCst) {
                                    break;
                                }
                                let Ok(line) = line else { break };
                                if let Some(at) = event_time(&line) {
                                    let at = at.min(Utc::now());
                                    since = Some(match since {
                                        Some(current) => current.max(at),
                                        None => at,
                                    });
                                }
                                if let Some(change) = parse(&line) {
                                    deliver(change);
                                }
                            }
                        }
                        // The stream ended: the CLI exited or its connection died.
                        if let Ok(mut slot) = thread_child.lock()
                            && let Some(mut child) = slot.take()
                        {
                            let _ = child.kill();
                            let _ = child.wait();
                        }
                        // Say so, rather than leaving the app looking current while
                        // it is not.
                        if !thread_stop.load(Ordering::SeqCst) {
                            deliver(Change::Disconnected);
                        }
                    }
                    Err(_) => {
                        if !thread_stop.load(Ordering::SeqCst) {
                            deliver(Change::Disconnected);
                        }
                    }
                }
                if since.is_none_or(|since| since < run_started) {
                    since = Some(run_started);
                }
                if thread_stop.load(Ordering::SeqCst) {
                    break;
                }
                // A watch that stayed up for a while reconnects at once; one that
                // keeps failing backs off, up to a minute.
                wait = if started.elapsed() > BACKOFF_MAX {
                    BACKOFF
                } else {
                    (wait * 2).min(BACKOFF_MAX)
                };
                let slept = std::time::Instant::now();
                while slept.elapsed() < wait && !thread_stop.load(Ordering::SeqCst) {
                    thread::sleep(Duration::from_millis(200));
                }
            }
        });

        Self { stop, child }
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Ok(mut slot) = self.child.lock()
            && let Some(mut child) = slot.take()
        {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Change;
    use super::parse;
    use crate::hey::Mailbox;

    fn posting() -> String {
        r#"{"id": 11, "topic_id": 101, "kind": "topic", "name": "Second"}"#.to_owned()
    }

    #[test]
    fn an_added_posting_names_its_box_and_whether_it_is_new() {
        let line = format!(
            r#"{{"change":"added","at":"2026-12-01T01:00:00Z","box":{{"id":1,"kind":"imbox","name":"Imbox"}},"posting_id":11,"thread_id":101,"new":true,"posting":{}}}"#,
            posting()
        );
        let change = parse(&line).expect("a change");
        assert!(matches!(
            change,
            Change::Arrived {
                mailbox: Mailbox::Imbox,
                is_new: true,
                ..
            }
        ));
    }

    #[test]
    fn a_watch_posting_takes_its_thread_from_the_events_thread_id() {
        // A real event line: the thread id sits beside the posting, not inside it.
        let line = r#"{"change":"updated","box":{"id":1,"kind":"feedbox","name":"The Feed"},"posting_id":11,"thread_id":101,"new":false,"posting":{"id":11,"kind":"topic","name":"Hi"}}"#;
        let Some(Change::Touched { posting, .. }) = parse(line) else {
            panic!("a touched change");
        };
        assert_eq!(posting.topic_id, Some(101));
    }

    #[test]
    fn an_updated_posting_is_not_new_mail() {
        let line = format!(
            r#"{{"change":"updated","box":{{"id":1,"kind":"feedbox","name":"The Feed"}},"new":false,"posting":{}}}"#,
            posting()
        );
        assert!(matches!(
            parse(&line),
            Some(Change::Touched {
                mailbox: Mailbox::Feed,
                is_new: false,
                ..
            })
        ));
    }

    #[test]
    fn a_deletion_carries_no_posting() {
        let line = r#"{"change":"deleted","box":{"id":1,"kind":"trailbox","name":"Paper Trail"},"posting_id":12}"#;
        assert_eq!(
            parse(line),
            Some(Change::Gone {
                mailbox: Mailbox::PaperTrail,
                posting_id: 12
            })
        );
    }

    #[test]
    fn the_watchs_own_words_are_read() {
        assert_eq!(
            parse(r#"{"change":"ready","at":"2026-12-01T01:00:00Z"}"#),
            Some(Change::Ready)
        );
        assert_eq!(
            parse(r#"{"change":"disconnected"}"#),
            Some(Change::Disconnected)
        );
        assert_eq!(
            parse(r#"{"change":"resync","box":{"kind":"imbox","name":"Imbox"}}"#),
            Some(Change::Resync(Some(Mailbox::Imbox)))
        );
        assert_eq!(parse(r#"{"change":"resync"}"#), Some(Change::Resync(None)));
    }

    #[test]
    fn lines_from_the_calendars_and_lines_that_are_not_json_are_ignored() {
        assert_eq!(
            parse(r#"{"change":"recording_added","calendar":{"id":1}}"#),
            None
        );
        assert_eq!(parse(r#"{"change":"calendar_deleted"}"#), None);
        assert_eq!(parse("not json at all"), None);
        assert_eq!(parse(""), None);
    }

    #[test]
    fn an_event_time_is_available_for_the_replay_cursor() {
        assert_eq!(
            super::event_time(r#"{"change":"ready","at":"2026-12-01T01:00:00Z"}"#)
                .map(|at| at.to_rfc3339()),
            Some("2026-12-01T01:00:00+00:00".to_owned())
        );
        assert_eq!(super::event_time(r#"{"change":"ready"}"#), None);
        assert_eq!(super::event_time("not json"), None);
    }
}
