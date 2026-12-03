use std::ffi::OsString;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mailbox {
    Imbox,
    Feed,
    PaperTrail,
    ReplyLater,
    SetAside,
    BubbleUp,
}

impl Mailbox {
    pub const ALL: [Self; 6] = [
        Self::Imbox,
        Self::Feed,
        Self::PaperTrail,
        Self::ReplyLater,
        Self::SetAside,
        Self::BubbleUp,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Imbox => "Imbox",
            Self::Feed => "Feed",
            Self::PaperTrail => "Paper Trail",
            Self::ReplyLater => "Reply Later",
            Self::SetAside => "Set Aside",
            Self::BubbleUp => "Bubble Up",
        }
    }

    pub fn shortcut(self) -> char {
        match self {
            Self::Imbox => '1',
            Self::Feed => '2',
            Self::PaperTrail => '3',
            Self::ReplyLater => '4',
            Self::SetAside => '5',
            Self::BubbleUp => '6',
        }
    }

    pub fn cli_name(self) -> &'static str {
        match self {
            Self::Imbox => "imbox",
            Self::Feed => "feedbox",
            Self::PaperTrail => "trailbox",
            Self::ReplyLater => "laterbox",
            Self::SetAside => "asidebox",
            Self::BubbleUp => "bubblebox",
        }
    }

    pub fn move_name(self) -> &'static str {
        match self {
            Self::Imbox => "imbox",
            Self::Feed => "feed",
            Self::PaperTrail => "paper trail",
            Self::ReplyLater => "reply later",
            Self::SetAside => "set aside",
            Self::BubbleUp => "imbox",
        }
    }

    pub fn from_shortcut(shortcut: char) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|mailbox| mailbox.shortcut() == shortcut)
    }

    /// The mailbox a CLI box name or kind refers to, as `hey watch` writes it.
    pub fn from_cli_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|mailbox| {
            mailbox.cli_name().eq_ignore_ascii_case(name)
                || mailbox.name().eq_ignore_ascii_case(name)
                || name.eq_ignore_ascii_case(&format!("the {}", mailbox.name()))
        })
    }
}

#[derive(Clone, Debug)]
pub struct HeyCli {
    path: PathBuf,
}

/// A reply envelope resolved by the CLI's `--dry-run`, before anything is sent.
///
/// The lists are the complete To/Cc/Bcc lines HEY would use. Missing metadata
/// is defaulted so an older CLI response still parses.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct ReplyEnvelope {
    #[serde(default)]
    pub thread_id: i64,
    #[serde(default)]
    pub entry_id: i64,
    #[serde(default)]
    pub account_id: i64,
    #[serde(default)]
    pub subject: String,
    #[serde(default)]
    pub from: Option<ReplySender>,
    #[serde(default)]
    pub to: Vec<String>,
    #[serde(default)]
    pub cc: Vec<String>,
    #[serde(default)]
    pub bcc: Vec<String>,
}

/// The configured sender identity HEY resolved for a reply.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct ReplySender {
    #[serde(default)]
    pub id: i64,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub email_address: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BubbleSchedule {
    Now,
    LaterToday(String),
    Tomorrow,
    Weekend,
    NextWeek,
    OnDate(String),
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct MailAccount {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub active: bool,
}

pub fn posting_action_args(command: &str, posting_ids: &[i64]) -> Vec<String> {
    let mut args = vec![command.to_owned()];
    args.extend(posting_ids.iter().map(i64::to_string));
    args
}

pub fn move_postings_args(posting_ids: &[i64], mailbox: Mailbox) -> Vec<String> {
    let mut args = vec!["move".to_owned()];
    args.extend(posting_ids.iter().map(i64::to_string));
    args.push("--to".to_owned());
    args.push(mailbox.move_name().to_owned());
    args
}

pub fn bubble_up_args(posting_ids: &[i64], schedule: &BubbleSchedule) -> Vec<String> {
    let mut args = vec!["bubble".to_owned(), "up".to_owned()];
    args.extend(posting_ids.iter().map(i64::to_string));
    match schedule {
        BubbleSchedule::Now => args.push("--now".to_owned()),
        BubbleSchedule::LaterToday(date) | BubbleSchedule::OnDate(date) => {
            args.push("--on".to_owned());
            args.push(date.clone());
        }
        BubbleSchedule::Tomorrow => args.push("--tomorrow".to_owned()),
        BubbleSchedule::Weekend => args.push("--weekend".to_owned()),
        BubbleSchedule::NextWeek => args.push("--next-week".to_owned()),
    }
    args
}

pub fn bubble_pop_args(posting_ids: &[i64]) -> Vec<String> {
    let mut args = vec!["bubble".to_owned(), "pop".to_owned()];
    args.extend(posting_ids.iter().map(i64::to_string));
    args
}

/// The signed-in identity and account filter, used to partition local mail.
#[derive(Clone, Debug)]
pub struct AuthStatus {
    pub authenticated: bool,
    pub install_id: Option<String>,
    pub mail_account: Option<String>,
    pub base_url: Option<String>,
}

impl AuthStatus {
    pub fn scope(&self) -> String {
        format!(
            "{}|{}|{}",
            self.base_url.as_deref().unwrap_or("https://app.hey.com"),
            self.install_id.as_deref().unwrap_or("unknown"),
            self.mail_account.as_deref().unwrap_or("all")
        )
    }
}

impl HeyCli {
    pub fn discover() -> Self {
        if let Ok(path) = std::env::var("HEY_CLI_PATH") {
            return Self {
                path: PathBuf::from(path),
            };
        }

        if let Ok(exe) = std::env::current_exe() {
            // .app/Contents/MacOS/hey-desktop -> .app/Contents/Resources/hey
            if let Some(contents) = exe.parent().and_then(|p| p.parent()) {
                let bundled = contents.join("Resources").join("hey");
                if bundled.exists() {
                    return Self { path: bundled };
                }
            }
        }

        Self {
            path: PathBuf::from("hey"),
        }
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(&self.path);
        command
            .args(args)
            .env("HEY_NONINTERACTIVE", "1")
            .stdin(Stdio::null());
        command
    }

    fn command_os(&self, args: &[OsString]) -> Command {
        let mut command = Command::new(&self.path);
        command
            .args(args)
            .env("HEY_NONINTERACTIVE", "1")
            .stdin(Stdio::null());
        command
    }

    /// Starts following the mailboxes: one JSON object per line, until the process
    /// is stopped or its `timeout` runs out. The caller owns the child and reads its
    /// standard output. `since` replays changes from a previous watch, so a restart
    /// does not leave a gap.
    pub fn watch(&self, events: &str, timeout: &str, since: Option<&str>) -> Result<Child, String> {
        let mut args = vec!["watch", "--events", events, "--timeout", timeout];
        if let Some(since) = since {
            args.push("--since");
            args.push(since);
        }
        self.command(&args)
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|error| format!("Could not follow HEY: {error}"))
    }

    fn json(&self, args: &[&str]) -> Result<Value, String> {
        let output = self
            .command(args)
            .output()
            .map_err(|error| format!("Could not run HEY: {error}"))?;

        if !output.status.success() {
            return Err(error_message(&output.stdout, &output.stderr));
        }

        let value: Value = serde_json::from_slice(&output.stdout)
            .map_err(|error| format!("Invalid response from HEY: {error}"))?;

        if value.get("ok").and_then(Value::as_bool) != Some(true) {
            return Err(error_message(&output.stdout, &output.stderr));
        }

        Ok(value)
    }

    fn json_os(&self, args: &[OsString]) -> Result<Value, String> {
        let output = self
            .command_os(args)
            .output()
            .map_err(|error| format!("Could not run HEY: {error}"))?;
        if !output.status.success() {
            return Err(error_message(&output.stdout, &output.stderr));
        }
        let value: Value = serde_json::from_slice(&output.stdout)
            .map_err(|error| format!("Invalid response from HEY: {error}"))?;
        if value.get("ok").and_then(Value::as_bool) != Some(true) {
            return Err(error_message(&output.stdout, &output.stderr));
        }
        Ok(value)
    }

    fn mutate(&self, args: &[&str]) -> Result<(), String> {
        let mut full_args = args.to_vec();
        full_args.push("--json");
        self.json(&full_args).map(|_| ())
    }

    fn mutate_os(&self, args: &[OsString]) -> Result<(), String> {
        let mut full_args = args.to_vec();
        full_args.push("--json".into());
        self.json_os(&full_args).map(|_| ())
    }

    fn posting_action(&self, command: &str, posting_id: i64) -> Result<(), String> {
        let posting_id = posting_id.to_string();
        self.mutate(&[command, &posting_id])
    }

    pub fn auth_status(&self) -> Result<AuthStatus, String> {
        let value = self.json(&["auth", "status", "--json"])?;
        let data = value
            .get("data")
            .ok_or_else(|| "HEY did not report an authentication status".to_owned())?;
        let authenticated = data
            .get("authenticated")
            .and_then(Value::as_bool)
            .ok_or_else(|| "HEY did not report an authentication status".to_owned())?;
        Ok(AuthStatus {
            authenticated,
            install_id: data
                .get("install_id")
                .and_then(Value::as_str)
                .map(str::to_owned),
            mail_account: data
                .get("mail_account")
                .and_then(Value::as_str)
                .map(str::to_owned),
            base_url: data
                .get("base_url")
                .and_then(Value::as_str)
                .map(str::to_owned),
        })
    }

    /// The cache partition for the signed-in HEY identity and account filter.
    pub fn account_scope(&self) -> Result<String, String> {
        let status = self.auth_status()?;
        if !status.authenticated {
            return Err("Sign-in did not complete".to_owned());
        }
        Ok(status.scope())
    }

    pub fn logout(&self) -> Result<(), String> {
        let output = self
            .command(&["auth", "logout", "--json"])
            .output()
            .map_err(|error| format!("Could not run HEY: {error}"))?;
        if output.status.success() {
            Ok(())
        } else {
            Err(error_message(&output.stdout, &output.stderr))
        }
    }

    pub fn box_page(&self, mailbox: Mailbox, page: Option<&str>) -> Result<BoxPage, String> {
        let mut args = vec!["box", "view", mailbox.cli_name(), "--json"];
        if let Some(page) = page {
            args.push("--page");
            args.push(page);
        }
        let value = self.json(&args)?;
        let page = value
            .get("data")
            .ok_or_else(|| format!("HEY did not return {}", mailbox.name()))?;
        serde_json::from_value(page.clone())
            .map_err(|error| format!("Could not read {}: {error}", mailbox.name()))
    }

    pub fn thread(&self, topic_id: i64) -> Result<Vec<Entry>, String> {
        let id = topic_id.to_string();
        let value = self.json(&["thread", "read", &id, "--json"])?;
        let entries = value
            .get("data")
            .ok_or_else(|| "HEY did not return a thread".to_owned())?;
        serde_json::from_value(entries.clone())
            .map_err(|error| format!("Could not read thread: {error}"))
    }

    /// The message HTML the CLI keeps, which is where a wrapped picture's real
    /// address still exists.
    pub fn thread_html(&self, topic_id: i64) -> Result<String, String> {
        let id = topic_id.to_string();
        let output = self
            .command(&["thread", "read", &id, "--html"])
            .output()
            .map_err(|error| format!("Could not run HEY: {error}"))?;
        if !output.status.success() {
            return Err(error_message(&output.stdout, &output.stderr));
        }
        String::from_utf8(output.stdout).map_err(|error| format!("Unreadable thread HTML: {error}"))
    }

    /// Resolves a reply's complete envelope without sending it or reading the
    /// message body. HEY's dry run can fail rather than guess when its reply
    /// prefill is unavailable.
    pub fn reply_envelope(&self, topic_id: i64) -> Result<ReplyEnvelope, String> {
        let id = topic_id.to_string();
        let value = self.json(&["reply", &id, "--dry-run", "--json"])?;
        let envelope = value
            .get("data")
            .ok_or_else(|| "HEY did not return a reply envelope".to_owned())?;
        serde_json::from_value(envelope.clone())
            .map_err(|error| format!("Could not read the reply envelope: {error}"))
    }

    /// Replies to a thread's latest entry. HEY addresses the reply itself, the way
    /// its own web app does, so no recipient is named here.
    pub fn reply(
        &self,
        topic_id: i64,
        cc: &str,
        bcc: &str,
        body: &str,
        attachments: &[PathBuf],
    ) -> Result<(), String> {
        self.mutate_with_stdin_os(&reply_args(topic_id, cc, bcc, false, attachments), body)
    }

    /// Saves a reply on its thread as a draft. The body travels on stdin.
    pub fn save_reply_draft(
        &self,
        topic_id: i64,
        cc: &str,
        bcc: &str,
        body: &str,
    ) -> Result<(), String> {
        self.mutate_with_stdin_os(&reply_args(topic_id, cc, bcc, true, &[]), body)
    }

    /// Forwards a thread's latest entry, with an optional note above it.
    pub fn forward(
        &self,
        topic_id: i64,
        to: &str,
        cc: &str,
        bcc: &str,
        note: &str,
    ) -> Result<(), String> {
        self.mutate_os(&forward_args(topic_id, to, cc, bcc, note))
    }

    /// Writes a new message.
    #[allow(clippy::too_many_arguments)]
    pub fn compose(
        &self,
        to: &str,
        cc: &str,
        bcc: &str,
        from: Option<&str>,
        subject: &str,
        body: &str,
        attachments: &[PathBuf],
    ) -> Result<(), String> {
        self.mutate_with_stdin_os(
            &compose_args(to, cc, bcc, from, subject, false, attachments),
            body,
        )
    }

    /// Saves a new message as a draft. The body travels on stdin. HEY has no
    /// forward-draft command, so forwards must not use this path.
    pub fn save_compose_draft(
        &self,
        to: &str,
        cc: &str,
        bcc: &str,
        from: Option<&str>,
        subject: &str,
        body: &str,
    ) -> Result<(), String> {
        self.mutate_with_stdin_os(&compose_args(to, cc, bcc, from, subject, true, &[]), body)
    }

    pub fn senders(&self) -> Result<Vec<SenderAccount>, String> {
        let v = self.json(&["account", "senders", "--json"])?;
        serde_json::from_value(v.get("data").cloned().unwrap_or(Value::Null))
            .map_err(|e| e.to_string())
    }
    pub fn contacts(&self) -> Result<Vec<Contact>, String> {
        let v = self.json(&["contact", "list", "--all", "--json"])?;
        serde_json::from_value(v.get("data").cloned().unwrap_or(Value::Null))
            .map_err(|e| e.to_string())
    }
    pub fn draft_list(&self) -> Result<Vec<ServerDraft>, String> {
        let v = self.json(&["draft", "list", "--json"])?;
        serde_json::from_value(v.get("data").cloned().unwrap_or(Value::Null))
            .map_err(|e| e.to_string())
    }
    pub fn draft_show(&self, id: i64) -> Result<ServerDraft, String> {
        let id = id.to_string();
        let v = self.json(&["draft", "show", &id, "--json"])?;
        serde_json::from_value(v.get("data").cloned().unwrap_or(Value::Null))
            .map_err(|e| e.to_string())
    }
    pub fn draft_delete(&self, id: i64) -> Result<(), String> {
        let id = id.to_string();
        self.mutate(&["draft", "delete", &id])
    }

    pub fn attachments(&self, topic_id: i64) -> Result<Vec<Attachment>, String> {
        let id = topic_id.to_string();
        let value = self.json(&["attachment", "list", &id, "--allow-partial", "--json"])?;
        let Some(data) = value.get("data") else {
            return Ok(Vec::new());
        };
        if data.is_null() {
            return Ok(Vec::new());
        }
        serde_json::from_value(data.clone())
            .map_err(|error| format!("Could not read attachments: {error}"))
    }

    pub fn save_attachment(&self, attachment_id: &str, dest: &Path) -> Result<(), String> {
        self.json_os(&save_attachment_args(attachment_id, dest))
            .map(|_| ())
    }

    pub fn mark_seen(&self, posting_id: i64) -> Result<(), String> {
        self.posting_action("seen", posting_id)
    }

    pub fn mark_unseen(&self, posting_id: i64) -> Result<(), String> {
        self.posting_action("unseen", posting_id)
    }

    pub fn move_posting(&self, posting_id: i64, mailbox: Mailbox) -> Result<(), String> {
        let posting_id = posting_id.to_string();
        self.mutate(&["move", &posting_id, "--to", mailbox.move_name()])
    }

    pub fn trash(&self, posting_id: i64) -> Result<(), String> {
        self.posting_action("trash", posting_id)
    }

    pub fn spam(&self, posting_id: i64) -> Result<(), String> {
        self.posting_action("spam", posting_id)
    }

    pub fn ignore(&self, posting_id: i64) -> Result<(), String> {
        self.posting_action("ignore", posting_id)
    }

    pub fn stop_ignoring(&self, posting_id: i64) -> Result<(), String> {
        self.posting_action("stop-ignoring", posting_id)
    }

    pub fn bubble_up(&self, posting_id: i64) -> Result<(), String> {
        self.bubble_up_many(&[posting_id], &BubbleSchedule::Now)
    }

    pub fn posting_action_many(&self, command: &str, posting_ids: &[i64]) -> Result<(), String> {
        let args = posting_action_args(command, posting_ids);
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        self.mutate(&refs)
    }

    pub fn move_postings_many(&self, posting_ids: &[i64], mailbox: Mailbox) -> Result<(), String> {
        let args = move_postings_args(posting_ids, mailbox);
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        self.mutate(&refs)
    }

    pub fn bubble_up_many(
        &self,
        posting_ids: &[i64],
        schedule: &BubbleSchedule,
    ) -> Result<(), String> {
        let args = bubble_up_args(posting_ids, schedule);
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        self.mutate(&refs)
    }

    pub fn bubble_pop_many(&self, posting_ids: &[i64]) -> Result<(), String> {
        let args = bubble_pop_args(posting_ids);
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        self.mutate(&refs)
    }

    pub fn accounts(&self) -> Result<Vec<MailAccount>, String> {
        let value = self.json(&["account", "list", "--json"])?;
        let mut accounts: Vec<MailAccount> =
            serde_json::from_value(value.get("data").cloned().unwrap_or(Value::Null))
                .map_err(|error| error.to_string())?;
        accounts.retain(|account| account.id != "all");
        Ok(accounts)
    }

    pub fn use_account(&self, target: &str) -> Result<(), String> {
        self.mutate(&["account", "use", target])
    }

    pub fn labels(&self) -> Result<Vec<Label>, String> {
        let value = self.json(&["label", "list", "--json"])?;
        serde_json::from_value(value.get("data").cloned().unwrap_or(Value::Null))
            .map_err(|error| error.to_string())
    }

    pub fn label_view(&self, label_id: i64) -> Result<Vec<Posting>, String> {
        let id = label_id.to_string();
        let value = self.json(&["label", "view", &id, "--json"])?;
        parse_posting_list(value.get("data").unwrap_or(&Value::Null))
    }

    pub fn label_add(&self, posting_ids: &[i64], label_id: i64) -> Result<(), String> {
        let args = label_add_args(posting_ids, label_id);
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        self.mutate(&refs)
    }

    pub fn label_create(&self, name: &str, posting_ids: &[i64]) -> Result<(), String> {
        let args = label_create_args(name, posting_ids);
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        self.mutate(&refs)
    }

    pub fn label_remove(&self, posting_ids: &[i64], label: &str) -> Result<(), String> {
        let args = label_remove_args(posting_ids, label);
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        self.mutate(&refs)
    }

    pub fn collections(&self) -> Result<Vec<Collection>, String> {
        let value = self.json(&["collection", "list", "--json"])?;
        serde_json::from_value(value.get("data").cloned().unwrap_or(Value::Null))
            .map_err(|error| error.to_string())
    }

    pub fn collection_view(&self, collection_id: i64) -> Result<Vec<Posting>, String> {
        let id = collection_id.to_string();
        let value = self.json(&["collection", "view", &id, "--json"])?;
        parse_posting_list(value.get("data").unwrap_or(&Value::Null))
    }

    pub fn collection_create(&self, name: &str, summary: Option<&str>) -> Result<(), String> {
        let mut args = vec!["collection", "create", name];
        if let Some(summary) = summary.filter(|summary| !summary.trim().is_empty()) {
            args.push("--summary");
            args.push(summary);
        }
        self.mutate(&args)
    }

    pub fn collection_add(&self, topic_ids: &[i64], collection_id: i64) -> Result<(), String> {
        let args = collection_add_args(topic_ids, collection_id);
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        self.mutate(&refs)
    }

    pub fn workflows(&self) -> Result<Vec<Workflow>, String> {
        let value = self.json(&["workflow", "list", "--json"])?;
        serde_json::from_value(value.get("data").cloned().unwrap_or(Value::Null))
            .map_err(|error| error.to_string())
    }

    pub fn workflow_view(&self, workflow_id: i64) -> Result<Workflow, String> {
        let id = workflow_id.to_string();
        let value = self.json(&["workflow", "view", &id, "--json"])?;
        serde_json::from_value(value.get("data").cloned().unwrap_or(Value::Null))
            .map_err(|error| error.to_string())
    }

    pub fn bundle_view(&self, posting_id: i64) -> Result<Vec<Posting>, String> {
        let id = posting_id.to_string();
        let value = self.json(&["bundle", "view", &id, "--json"])?;
        parse_posting_list(value.get("data").unwrap_or(&Value::Null))
    }

    pub fn clips(&self) -> Result<Vec<Clip>, String> {
        let value = self.json(&["clip", "list", "--json"])?;
        serde_json::from_value(value.get("data").cloned().unwrap_or(Value::Null))
            .map_err(|error| error.to_string())
    }

    pub fn clip_create(&self, entry_id: i64, content: &str) -> Result<(), String> {
        let args = clip_create_args(entry_id, content);
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        self.mutate(&refs)
    }

    pub fn clip_delete(&self, clip_id: i64) -> Result<(), String> {
        let id = clip_id.to_string();
        self.mutate(&["clip", "delete", &id])
    }

    pub fn snippets(&self) -> Result<Vec<Snippet>, String> {
        let value = self.json(&["snippet", "list", "--json"])?;
        serde_json::from_value(value.get("data").cloned().unwrap_or(Value::Null))
            .map_err(|error| error.to_string())
    }

    pub fn snippet_list(&self) -> Result<Vec<Snippet>, String> {
        self.snippets()
    }

    pub fn snippet_create(&self, name: &str, content: &str) -> Result<(), String> {
        let args = snippet_create_args(name, content);
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        self.mutate(&refs)
    }

    pub fn snippet_delete(&self, snippet_id: i64) -> Result<(), String> {
        let id = snippet_id.to_string();
        self.mutate(&["snippet", "delete", &id])
    }

    /// Searches mail across HEY, one page at a time.
    pub fn search(&self, query: &SearchQuery, page: u32) -> Result<Vec<SearchResult>, String> {
        let args = search_args(query, page);
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let value = self.json(&refs)?;
        let data = value
            .get("data")
            .ok_or_else(|| "HEY did not return search results".to_owned())?;
        serde_json::from_value(data.clone())
            .map_err(|error| format!("Could not read search results: {error}"))
    }

    /// The senders waiting in the Screener, oldest first.
    pub fn screener_list(&self) -> Result<Vec<Clearance>, String> {
        self.screener_read("list")
    }

    /// The senders already screened, newest decision first.
    pub fn screener_history(&self) -> Result<Vec<Clearance>, String> {
        self.screener_read("history")
    }

    fn screener_read(&self, command: &str) -> Result<Vec<Clearance>, String> {
        let value = self.json(&["screener", command, "--json"])?;
        let data = value
            .get("data")
            .ok_or_else(|| "HEY did not return the Screener".to_owned())?;
        serde_json::from_value(data.clone())
            .map_err(|error| format!("Could not read the Screener: {error}"))
    }

    /// How many senders are waiting, as a bare number on standard output.
    pub fn screener_count(&self) -> Result<i64, String> {
        let output = self
            .command(&["screener", "list", "--count"])
            .output()
            .map_err(|error| format!("Could not run HEY: {error}"))?;
        if !output.status.success() {
            return Err(error_message(&output.stdout, &output.stderr));
        }
        String::from_utf8_lossy(&output.stdout)
            .trim()
            .parse()
            .map_err(|_| "HEY did not return a Screener count".to_owned())
    }

    /// Lets a sender through: what they sent is delivered and their future mail arrives.
    pub fn screener_approve(&self, clearance_id: i64) -> Result<(), String> {
        let id = clearance_id.to_string();
        self.mutate(&["screener", "approve", &id])
    }

    /// Turns a sender away, optionally marking what they sent as spam.
    pub fn screener_deny(&self, clearance_id: i64, spam: bool) -> Result<(), String> {
        let id = clearance_id.to_string();
        let mut args = vec!["screener", "deny", &id];
        if spam {
            args.push("--spam");
        }
        self.mutate(&args)
    }

    /// Empties the Screener without deciding anyone: each sender is asked again on
    /// their next email.
    pub fn screener_clear(&self) -> Result<(), String> {
        self.mutate(&["screener", "clear"])
    }

    /// Starts browser sign-in. The CLI prints the authorization URL on stderr;
    /// only a HEY OAuth URL is accepted. The child is bounded by a timeout and a
    /// cancellation flag so a dismissed or stuck sign-in cannot linger.
    fn mutate_with_stdin_os(&self, args: &[OsString], body: &str) -> Result<(), String> {
        let mut full_args = args.to_vec();
        full_args.push("--json".into());
        let mut child = self
            .command_os(&full_args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| format!("Could not run HEY: {error}"))?;
        if let Some(mut stdin) = child.stdin.take()
            && let Err(error) = stdin.write_all(body.as_bytes())
        {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("Could not send the message to HEY: {error}"));
        }
        let output = child
            .wait_with_output()
            .map_err(|error| format!("Could not run HEY: {error}"))?;
        if !output.status.success() {
            return Err(error_message(&output.stdout, &output.stderr));
        }
        let value: Value = serde_json::from_slice(&output.stdout)
            .map_err(|error| format!("Invalid response from HEY: {error}"))?;
        if value.get("ok").and_then(Value::as_bool) != Some(true) {
            return Err(error_message(&output.stdout, &output.stderr));
        }
        Ok(())
    }

    pub fn login<F>(&self, mut on_url: F, cancel: Arc<AtomicBool>) -> Result<(), String>
    where
        F: FnMut(&str),
    {
        const TIMEOUT: Duration = Duration::from_secs(300);

        let mut child = self
            .command(&["auth", "login", "--no-browser", "--json"])
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| format!("Could not start sign-in: {error}"))?;

        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| "Could not read sign-in status".to_owned())?;
        let (url_tx, url_rx) = mpsc::channel();
        std::thread::spawn(move || {
            let mut sent = false;
            for line in BufReader::new(stderr).lines() {
                let Ok(line) = line else { break };
                if !sent && let Some(url) = extract_https_url(&line) {
                    let _ = url_tx.send(url.to_owned());
                    sent = true;
                }
            }
        });

        let deadline = Instant::now() + TIMEOUT;
        let mut opened = false;
        while !opened {
            if cancel.load(Ordering::SeqCst) {
                let _ = child.kill();
                let _ = child.wait();
                return Err("Sign-in cancelled".to_owned());
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                return Err("Sign-in timed out".to_owned());
            }
            match url_rx.recv_timeout(Duration::from_millis(200)) {
                Ok(url) => {
                    on_url(&url);
                    opened = true;
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }

        loop {
            if cancel.load(Ordering::SeqCst) {
                let _ = child.kill();
                let _ = child.wait();
                return Err("Sign-in cancelled".to_owned());
            }
            if let Some(status) = child
                .try_wait()
                .map_err(|error| format!("Sign-in failed: {error}"))?
            {
                return if status.success() {
                    Ok(())
                } else {
                    Err("Sign-in did not complete".to_owned())
                };
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                return Err("Sign-in timed out".to_owned());
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    }
}

fn error_message(stdout: &[u8], stderr: &[u8]) -> String {
    if let Ok(value) = serde_json::from_slice::<Value>(stdout) {
        if let Some(message) = value
            .get("error")
            .and_then(|error| error.get("message"))
            .and_then(Value::as_str)
        {
            return message.to_owned();
        }
        if let Some(message) = value.get("error").and_then(Value::as_str) {
            return message.to_owned();
        }
    }

    let stderr = String::from_utf8_lossy(stderr);
    if !stderr.trim().is_empty() {
        stderr.trim().to_owned()
    } else {
        "HEY request failed".to_owned()
    }
}

pub fn extract_https_url(line: &str) -> Option<&str> {
    let mut rest = line;
    while let Some(start) = rest.find("https://") {
        let candidate = &rest[start..];
        let end = candidate
            .find(|character: char| {
                character.is_whitespace() || matches!(character, '"' | '\'' | '<' | '>')
            })
            .unwrap_or(candidate.len());
        let url = candidate[..end].trim_end_matches(['.', ',', ';', ')', ']', '}']);
        if is_hey_auth_url(url) {
            return Some(url);
        }
        rest = &candidate[end..];
    }
    None
}

/// The only URL the login flow is allowed to open: HEY's own OAuth page.
fn is_hey_auth_url(url: &str) -> bool {
    url.strip_prefix("https://app.hey.com/oauth/").is_some()
}

/// A parsed mail search: free text plus the refinements HEY understands.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SearchQuery {
    pub query: String,
    pub in_box: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
    pub subject: Option<String>,
    pub date: Option<String>,
    pub attachment: Option<String>,
    pub label: Option<String>,
}

impl SearchQuery {
    pub fn is_empty(&self) -> bool {
        self.query.trim().is_empty()
            && self.in_box.is_none()
            && self.from.is_none()
            && self.to.is_none()
            && self.subject.is_none()
            && self.date.is_none()
            && self.attachment.is_none()
            && self.label.is_none()
    }
}

/// Splits a search line on whitespace except inside double quotes. Quotes stay
/// attached to the token so a multi-word free-text phrase can be quoted again.
fn search_lexemes(raw: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    for character in raw.chars() {
        match character {
            '"' => {
                quoted = !quoted;
                current.push(character);
            }
            character if character.is_whitespace() && !quoted => {
                if !current.is_empty() {
                    tokens.push(std::mem::take(&mut current));
                }
            }
            character => current.push(character),
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

fn unquote_search_value(value: &str) -> String {
    value
        .strip_prefix('"')
        .and_then(|value| value.strip_suffix('"'))
        .unwrap_or(value)
        .to_owned()
}

fn normalize_search_box(value: &str) -> Option<String> {
    match value.trim().to_ascii_lowercase().as_str() {
        "imbox" => Some("imbox".to_owned()),
        "feed" => Some("feed".to_owned()),
        "papertrail" | "paper-trail" | "paper_trail" => Some("papertrail".to_owned()),
        "trash" => Some("trash".to_owned()),
        _ => None,
    }
}

fn normalize_search_attachment(value: &str) -> Option<String> {
    match value.trim().to_ascii_lowercase().as_str() {
        "any" | "attachment" | "attachments" => Some("any".to_owned()),
        "image" | "images" => Some("images".to_owned()),
        "pdf" | "pdfs" => Some("pdfs".to_owned()),
        "doc" | "docs" | "document" | "documents" => Some("documents".to_owned()),
        "sheet" | "sheets" | "spreadsheet" | "spreadsheets" => Some("spreadsheets".to_owned()),
        "slide" | "slides" | "presentation" | "presentations" => Some("presentations".to_owned()),
        "calendar" | "invite" | "invites" | "calendar_invites" => {
            Some("calendar_invites".to_owned())
        }
        "media" => Some("media".to_owned()),
        "zip" | "zips" | "zip_files" => Some("zip_files".to_owned()),
        _ => None,
    }
}

/// Parses Gmail-style operators in the search line into the flags the HEY CLI
/// exposes. Chip values act as defaults: an inline operator always wins.
pub fn parse_search_query(
    raw: &str,
    in_box: Option<&str>,
    date: Option<&str>,
    attachment: Option<&str>,
) -> SearchQuery {
    let mut parsed = SearchQuery::default();
    let mut free_text = Vec::new();

    for token in search_lexemes(raw) {
        let mut handled = false;
        if let Some((operator, value)) = token.split_once(':') {
            let value = unquote_search_value(value);
            if !value.is_empty() {
                match operator.to_ascii_lowercase().as_str() {
                    "from" => {
                        parsed.from = Some(value);
                        handled = true;
                    }
                    "to" => {
                        parsed.to = Some(value);
                        handled = true;
                    }
                    "subject" => {
                        parsed.subject = Some(value);
                        handled = true;
                    }
                    "label" => {
                        parsed.label = Some(value);
                        handled = true;
                    }
                    "in" => {
                        if let Some(normalized) = normalize_search_box(&value) {
                            parsed.in_box = Some(normalized);
                            handled = true;
                        }
                    }
                    "has" => {
                        if let Some(normalized) = normalize_search_attachment(&value) {
                            parsed.attachment = Some(normalized);
                            handled = true;
                        }
                    }
                    _ => {}
                }
            }
        }
        if !handled {
            free_text.push(token);
        }
    }

    parsed.query = free_text.join(" ").trim().to_owned();
    if parsed.in_box.is_none() {
        parsed.in_box = in_box.and_then(normalize_search_box);
    }
    if parsed.date.is_none() {
        parsed.date = date
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned);
    }
    if parsed.attachment.is_none() {
        parsed.attachment = attachment.and_then(normalize_search_attachment);
    }
    parsed
}

/// Builds argv with every option before the free-text query. `--` keeps a query
/// starting with a dash from ever being read as another option.
pub fn search_args(query: &SearchQuery, page: u32) -> Vec<String> {
    let mut args = vec!["search".to_owned()];
    let mut push = |flag: &str, value: &Option<String>| {
        if let Some(value) = value.as_ref().filter(|value| !value.trim().is_empty()) {
            args.push(flag.to_owned());
            args.push(value.clone());
        }
    };
    push("--in", &query.in_box);
    push("--from", &query.from);
    push("--to", &query.to);
    push("--subject", &query.subject);
    push("--date", &query.date);
    push("--attachment", &query.attachment);
    push("--label", &query.label);
    args.push("--page".to_owned());
    args.push(page.to_string());
    args.push("--json".to_owned());
    if !query.query.trim().is_empty() {
        args.push("--".to_owned());
        args.push(query.query.clone());
    }
    args
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct SearchMessage {
    pub id: i64,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub summary: Option<String>,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub updated_at: Option<String>,
    #[serde(default)]
    pub creator: Option<Contact>,
    #[serde(default)]
    pub alternative_sender_name: Option<String>,
    #[serde(default)]
    pub app_url: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct SearchResult {
    pub id: i64,
    #[serde(default)]
    pub topic_id: Option<i64>,
    #[serde(default)]
    pub subject: String,
    #[serde(default)]
    pub updated_at: Option<String>,
    #[serde(default)]
    pub messages: Vec<SearchMessage>,
}

impl SearchResult {
    pub fn topic_id(&self) -> i64 {
        self.topic_id.unwrap_or(self.id)
    }

    fn latest_message(&self) -> Option<&SearchMessage> {
        self.messages.last()
    }

    pub fn sender(&self) -> String {
        let latest = self.latest_message();
        if let Some(name) = latest
            .and_then(|message| message.alternative_sender_name.as_deref())
            .filter(|name| !name.trim().is_empty())
        {
            return name.trim().to_owned();
        }
        latest
            .and_then(|message| message.creator.as_ref())
            .map(contact_label)
            .unwrap_or_else(|| "Unknown sender".to_owned())
    }

    pub fn sender_email(&self) -> Option<String> {
        self.latest_message()
            .and_then(|message| message.creator.as_ref())
            .map(|contact| contact.email_address.clone())
    }

    pub fn summary(&self) -> Option<&str> {
        self.latest_message()
            .and_then(|message| message.summary.as_deref())
            .filter(|summary| !summary.trim().is_empty())
            .or_else(|| {
                self.messages.iter().rev().find_map(|message| {
                    message
                        .summary
                        .as_deref()
                        .filter(|summary| !summary.trim().is_empty())
                })
            })
    }

    pub fn app_url(&self) -> Option<String> {
        self.latest_message()
            .and_then(|message| message.app_url.clone())
    }

    pub fn message_count(&self) -> usize {
        self.messages.len()
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct SenderAccount {
    #[serde(default)]
    pub id: i64,
    #[serde(default)]
    pub account_id: i64,
    #[serde(default)]
    pub email: String,
    #[serde(default)]
    pub default: bool,
}

fn deserialize_address_list<'de, D>(deserializer: D) -> Result<Vec<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = Option::<Value>::deserialize(deserializer)?.unwrap_or(Value::Null);
    Ok(match value {
        Value::Null => Vec::new(),
        Value::String(text) => text
            .split(',')
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(str::to_owned)
            .collect(),
        Value::Array(items) => items
            .into_iter()
            .filter_map(|item| match item {
                Value::String(text) => Some(text),
                Value::Object(mut obj) => obj
                    .remove("email_address")
                    .and_then(|v| v.as_str().map(str::to_owned)),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    })
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct ServerDraft {
    pub id: i64,
    #[serde(default)]
    pub subject: String,
    #[serde(default)]
    pub summary: Option<String>,
    #[serde(default)]
    pub body: String,
    #[serde(default, deserialize_with = "deserialize_address_list")]
    pub to: Vec<String>,
    #[serde(default, deserialize_with = "deserialize_address_list")]
    pub cc: Vec<String>,
    #[serde(default, deserialize_with = "deserialize_address_list")]
    pub bcc: Vec<String>,
    #[serde(default)]
    pub updated_at: Option<String>,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub topic_id: Option<i64>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct Contact {
    pub name: Option<String>,
    pub email_address: String,
}

pub fn format_byte_size(bytes: u64) -> String {
    match bytes {
        0 => "—".to_owned(),
        n if n < 1024 => format!("{n} B"),
        n if n < 1024 * 1024 => {
            let kb = n as f64 / 1024.0;
            if n < 10 * 1024 {
                format!("{kb:.1} KB")
            } else {
                format!("{kb:.0} KB")
            }
        }
        n if n < 1024 * 1024 * 1024 => format!("{:.1} MB", n as f64 / (1024.0 * 1024.0)),
        n => format!("{:.1} GB", n as f64 / (1024.0 * 1024.0 * 1024.0)),
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Attachment {
    pub id: String,
    #[serde(default)]
    pub message_id: i64,
    #[serde(default)]
    pub filename: String,
    #[serde(default)]
    pub content_type: String,
    #[serde(default)]
    pub byte_size: u64,
}

impl Attachment {
    pub fn display_name(&self) -> &str {
        let name = self.filename.trim();
        if name.is_empty() {
            "Untitled attachment"
        } else {
            name
        }
    }

    pub fn formatted_size(&self) -> String {
        format_byte_size(self.byte_size)
    }

    pub fn safe_filename(&self) -> String {
        let mut cleaned = String::new();
        for part in self.display_name().split(['/', '\\']) {
            if part == ".." {
                continue;
            }
            if !cleaned.is_empty() && !part.is_empty() {
                cleaned.push('_');
            }
            cleaned.push_str(part);
        }
        let cleaned: String = cleaned
            .chars()
            .filter(|ch| !ch.is_ascii_control())
            .collect();
        let cleaned = cleaned
            .trim_start_matches(['.', ' ', '\t'])
            .trim()
            .to_owned();
        if cleaned.is_empty() {
            "attachment".to_owned()
        } else {
            cleaned
        }
    }
}

pub fn compose_args(
    to: &str,
    cc: &str,
    bcc: &str,
    from: Option<&str>,
    subject: &str,
    draft: bool,
    attachments: &[PathBuf],
) -> Vec<OsString> {
    let mut args: Vec<OsString> = vec!["compose".into()];
    if draft || !to.trim().is_empty() {
        args.extend(["--to".into(), to.trim().into()]);
    }
    if !cc.trim().is_empty() {
        args.extend(["--cc".into(), cc.trim().into()]);
    }
    if !bcc.trim().is_empty() {
        args.extend(["--bcc".into(), bcc.trim().into()]);
    }
    if let Some(from) = from.filter(|v| !v.trim().is_empty()) {
        args.extend(["--from".into(), from.trim().into()]);
    }
    args.extend(["--subject".into(), subject.into()]);
    if draft {
        args.push("--draft".into());
    }
    for path in attachments {
        args.push("--attach".into());
        args.push(path.clone().into_os_string());
    }
    args
}

pub fn reply_args(
    topic_id: i64,
    cc: &str,
    bcc: &str,
    draft: bool,
    attachments: &[PathBuf],
) -> Vec<OsString> {
    let mut args: Vec<OsString> = vec!["reply".into(), topic_id.to_string().into()];
    if !cc.trim().is_empty() {
        args.extend(["--cc".into(), cc.trim().into()]);
    }
    if !bcc.trim().is_empty() {
        args.extend(["--bcc".into(), bcc.trim().into()]);
    }
    if draft {
        args.push("--draft".into());
    }
    for path in attachments {
        args.push("--attach".into());
        args.push(path.clone().into_os_string());
    }
    args
}

pub fn forward_args(topic_id: i64, to: &str, cc: &str, bcc: &str, note: &str) -> Vec<OsString> {
    let mut args: Vec<OsString> = vec![
        "forward".into(),
        topic_id.to_string().into(),
        "--to".into(),
        to.into(),
    ];
    if !cc.trim().is_empty() {
        args.extend(["--cc".into(), cc.trim().into()]);
    }
    if !bcc.trim().is_empty() {
        args.extend(["--bcc".into(), bcc.trim().into()]);
    }
    if !note.is_empty() {
        args.extend(["--message".into(), note.into()]);
    }
    args
}

pub fn save_attachment_args(attachment_id: &str, dest: &Path) -> Vec<OsString> {
    vec![
        "attachment".into(),
        "save".into(),
        attachment_id.into(),
        "--output".into(),
        dest.as_os_str().to_owned(),
        "--force".into(),
        "--json".into(),
    ]
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct Posting {
    pub id: i64,
    pub topic_id: Option<i64>,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub summary: Option<String>,
    #[serde(default)]
    pub seen: bool,
    #[serde(default)]
    pub muted: bool,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub contacts: Vec<Contact>,
    #[serde(default)]
    pub creator: Option<Contact>,
    /// The actual From address when HEY used a send-as alias.
    #[serde(default)]
    pub sender: Option<Value>,
    #[serde(default)]
    pub blocked_trackers: Option<bool>,
    /// Where this thread lives in HEY on the web, for the rare mail that needs it.
    #[serde(default)]
    pub app_url: Option<String>,
}

impl Posting {
    pub fn sender(&self) -> String {
        self.sender
            .as_ref()
            .and_then(contact_from_value)
            .or_else(|| self.creator.clone())
            .or_else(|| self.contacts.first().cloned())
            .map(|contact| contact_label(&contact))
            .unwrap_or_else(|| "Unknown sender".to_owned())
    }

    pub fn is_actionable(&self) -> bool {
        self.kind.is_empty() || self.kind == "topic"
    }

    pub fn is_bundle(&self) -> bool {
        self.kind == "bundle"
    }

    /// The address of whoever sent this, used to remember per-sender choices.
    pub fn sender_email(&self) -> Option<String> {
        self.sender
            .as_ref()
            .and_then(contact_from_value)
            .or_else(|| self.creator.clone())
            .or_else(|| self.contacts.first().cloned())
            .map(|contact| contact.email_address)
    }
}

/// One sender in the Screener, waiting or already decided. The CLI flattens the
/// clearance and its petitioner into these fields.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct Clearance {
    pub id: i64,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub email_address: String,
    #[serde(default)]
    pub decided_at: Option<String>,
}

impl Clearance {
    /// The name to show, falling back to the address when the sender sent none.
    pub fn sender(&self) -> String {
        let name = self.name.trim();
        if name.is_empty() {
            self.email_address.clone()
        } else {
            name.to_owned()
        }
    }

    /// Whether this row is still waiting for a decision.
    pub fn is_pending(&self) -> bool {
        self.status.is_empty() || self.status.eq_ignore_ascii_case("pending")
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Label {
    pub id: i64,
    #[serde(default, alias = "title")]
    pub name: String,
    #[serde(default)]
    pub postings_count: Option<i64>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Collection {
    pub id: i64,
    #[serde(default, alias = "title")]
    pub name: String,
    #[serde(default)]
    pub summary: Option<String>,
    #[serde(default)]
    pub topics_count: Option<i64>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct WorkflowStage {
    pub id: i64,
    #[serde(default, alias = "title")]
    pub name: String,
    #[serde(default, alias = "topics", alias = "threads")]
    pub postings: Vec<Posting>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct Workflow {
    pub id: i64,
    #[serde(default, alias = "title")]
    pub name: String,
    #[serde(default)]
    pub stages: Vec<WorkflowStage>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Clip {
    pub id: i64,
    #[serde(default, alias = "body", alias = "plain_text")]
    pub content: String,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub topic_id: Option<i64>,
    #[serde(default)]
    pub entry_id: Option<i64>,
    #[serde(default)]
    pub sender: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Snippet {
    pub id: i64,
    #[serde(default, alias = "title")]
    pub name: String,
    #[serde(default, alias = "body", alias = "plain_text")]
    pub content: String,
}

pub fn parse_posting_list(data: &Value) -> Result<Vec<Posting>, String> {
    if data.is_array() {
        return serde_json::from_value(data.clone()).map_err(|error| error.to_string());
    }
    if let Some(postings) = data.get("postings").or_else(|| data.get("topics")) {
        return serde_json::from_value(postings.clone()).map_err(|error| error.to_string());
    }
    Err("HEY did not return postings".to_owned())
}

pub fn label_add_args(posting_ids: &[i64], label_id: i64) -> Vec<String> {
    let mut args = vec!["label".to_owned(), "add".to_owned()];
    args.extend(posting_ids.iter().map(i64::to_string));
    args.push("--to".to_owned());
    args.push(label_id.to_string());
    args
}

pub fn label_create_args(name: &str, posting_ids: &[i64]) -> Vec<String> {
    let mut args = vec!["label".to_owned(), "create".to_owned(), name.to_owned()];
    args.extend(posting_ids.iter().map(i64::to_string));
    args
}

pub fn label_remove_args(posting_ids: &[i64], label: &str) -> Vec<String> {
    let mut args = vec!["label".to_owned(), "remove".to_owned()];
    args.extend(posting_ids.iter().map(i64::to_string));
    args.push("--from".to_owned());
    args.push(label.to_owned());
    args
}

pub fn collection_add_args(topic_ids: &[i64], collection_id: i64) -> Vec<String> {
    let mut args = vec!["collection".to_owned(), "add".to_owned()];
    args.extend(topic_ids.iter().map(i64::to_string));
    args.push("--to".to_owned());
    args.push(collection_id.to_string());
    args
}

pub fn clip_create_args(entry_id: i64, content: &str) -> Vec<String> {
    vec![
        "clip".to_owned(),
        "create".to_owned(),
        entry_id.to_string(),
        "--content".to_owned(),
        content.to_owned(),
    ]
}

pub fn snippet_create_args(name: &str, content: &str) -> Vec<String> {
    vec![
        "snippet".to_owned(),
        "create".to_owned(),
        "--name".to_owned(),
        name.to_owned(),
        "--content".to_owned(),
        content.to_owned(),
    ]
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct BoxPage {
    pub postings: Vec<Posting>,
    #[serde(default)]
    pub next_page: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct Entry {
    pub id: i64,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub summary: Option<String>,
    #[serde(default)]
    pub creator: Option<Contact>,
    /// The actual From address when HEY used a send-as alias.
    #[serde(default)]
    pub sender: Option<Value>,
    /// Where this entry lives in HEY on the web.
    #[serde(default)]
    pub app_url: Option<String>,
}

impl Entry {
    pub fn sender(&self) -> String {
        self.sender
            .as_ref()
            .and_then(contact_from_value)
            .or_else(|| self.creator.clone())
            .map(|contact| contact_label(&contact))
            .unwrap_or_else(|| "Unknown sender".to_owned())
    }

    pub fn sender_email(&self) -> Option<String> {
        self.sender
            .as_ref()
            .and_then(contact_from_value)
            .or_else(|| self.creator.clone())
            .map(|contact| contact.email_address)
    }
}

fn contact_label(contact: &Contact) -> String {
    contact
        .name
        .clone()
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| contact.email_address.clone())
}

/// The CLI may expose sender as a contact object or a bare address.
fn contact_from_value(value: &Value) -> Option<Contact> {
    if let Ok(contact) = serde_json::from_value::<Contact>(value.clone()) {
        return Some(contact);
    }
    value.as_str().map(|email| Contact {
        name: None,
        email_address: email.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_oauth_url_in_cli_output() {
        let line = "level=INFO msg=\"Open this URL in your browser: https://app.hey.com/oauth/authorizations/new?state=abc\"";
        assert_eq!(
            extract_https_url(line),
            Some("https://app.hey.com/oauth/authorizations/new?state=abc")
        );
    }

    #[test]
    fn ignores_non_hey_urls_in_cli_output() {
        let line = "docs at https://example.com/oauth/help then https://app.hey.com/oauth/authorizations/new?state=abc";
        assert_eq!(
            extract_https_url(line),
            Some("https://app.hey.com/oauth/authorizations/new?state=abc")
        );
        assert_eq!(extract_https_url("https://evil.example/oauth/x"), None);
        assert_eq!(extract_https_url("http://app.hey.com/oauth/x"), None);
    }

    #[test]
    fn a_send_as_alias_is_the_sender() {
        let entry: Entry = serde_json::from_str(
            r#"{
                "id": 1,
                "body": "Hello",
                "creator": {"name": "Account Owner", "email_address": "owner@example.com"},
                "sender": {"name": "Alias", "email_address": "alias@example.com"}
            }"#,
        )
        .unwrap();
        assert_eq!(entry.sender(), "Alias");
        assert_eq!(entry.sender_email().as_deref(), Some("alias@example.com"));

        let bare: Entry = serde_json::from_str(
            r#"{"id": 2, "creator": {"name": "Owner", "email_address": "owner@example.com"}, "sender": "alias@example.com"}"#,
        )
        .unwrap();
        assert_eq!(bare.sender(), "alias@example.com");
    }

    #[test]
    fn auth_scope_partitions_identity_and_account_filter() {
        let status = AuthStatus {
            authenticated: true,
            install_id: Some("install-a".to_owned()),
            mail_account: Some("all".to_owned()),
            base_url: Some("https://app.hey.com".to_owned()),
        };
        assert_eq!(status.scope(), "https://app.hey.com|install-a|all");
        let other = AuthStatus {
            mail_account: Some("261266".to_owned()),
            ..status
        };
        assert_ne!(other.scope(), "https://app.hey.com|install-a|all");
    }

    #[cfg(unix)]
    #[test]
    fn compose_and_reply_bodies_travel_on_stdin_not_argv() {
        use std::os::unix::fs::PermissionsExt;

        let dir = std::env::temp_dir().join(format!("hey-cli-stdin-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("hey");
        let args_log = dir.join("args");
        let body_log = dir.join("body");
        std::fs::write(
            &script,
            format!(
                "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"{}\"\ncat > \"{}\"\nprintf '{{\"ok\":true,\"data\":{{}}}}'\n",
                args_log.display(),
                body_log.display()
            ),
        )
        .unwrap();
        let mut permissions = std::fs::metadata(&script).unwrap().permissions();
        permissions.set_mode(0o755);
        std::fs::set_permissions(&script, permissions).unwrap();

        let cli = HeyCli { path: script };
        cli.compose(
            "to@example.com",
            "",
            "",
            None,
            "Subject",
            "secret body",
            &[],
        )
        .unwrap();
        let args = std::fs::read_to_string(&args_log).unwrap();
        assert!(!args.contains("secret body"));
        assert!(args.contains("--json"));
        assert_eq!(std::fs::read_to_string(&body_log).unwrap(), "secret body");

        cli.reply(42, "", "", "reply body", &[]).unwrap();
        let args = std::fs::read_to_string(&args_log).unwrap();
        assert!(!args.contains("reply body"));
        assert!(args.contains("reply"));
        assert_eq!(std::fs::read_to_string(&body_log).unwrap(), "reply body");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn parses_a_reply_envelope() {
        let value: Value = serde_json::from_str(
            r#"{
                "data": {
                    "thread_id": 7,
                    "entry_id": 12,
                    "account_id": 3,
                    "subject": "Re: Plans",
                    "from": {"id": 42, "name": "Me", "email_address": "me@example.com"},
                    "to": ["maya@example.com"],
                    "cc": ["team@example.com"],
                    "bcc": []
                }
            }"#,
        )
        .unwrap();
        let envelope: ReplyEnvelope = serde_json::from_value(value["data"].clone()).unwrap();
        assert_eq!(envelope.thread_id, 7);
        assert_eq!(envelope.entry_id, 12);
        assert_eq!(envelope.subject, "Re: Plans");
        assert_eq!(envelope.from.unwrap().email_address, "me@example.com");
        assert_eq!(envelope.to, ["maya@example.com"]);
        assert_eq!(envelope.cc, ["team@example.com"]);
        assert!(envelope.bcc.is_empty());

        let minimal: ReplyEnvelope = serde_json::from_str(r#"{"subject":"Re: Hi"}"#).unwrap();
        assert!(minimal.to.is_empty());
        assert!(minimal.cc.is_empty());
        assert!(minimal.bcc.is_empty());
    }

    #[test]
    fn parses_box_pages_and_postings() {
        let value: Value = serde_json::from_str(
            r#"{
                "postings": [{
                    "id": 1,
                    "topic_id": 2,
                    "kind": "topic",
                    "name": "Hello",
                    "summary": "A short summary",
                    "seen": false,
                    "muted": true,
                    "contacts": [{"name": "Maya", "email_address": "maya@example.com"}],
                    "creator": {"name": "SiriusXM", "email_address": "service@example.com"},
                    "blocked_trackers": true
                }],
                "next_page": "next-cursor"
            }"#,
        )
        .unwrap();
        let page: BoxPage = serde_json::from_value(value).unwrap();
        assert_eq!(page.postings.len(), 1);
        assert_eq!(page.postings[0].sender(), "SiriusXM");
        assert_eq!(page.postings[0].topic_id, Some(2));
        assert!(page.postings[0].muted);
        assert_eq!(page.next_page.as_deref(), Some("next-cursor"));
    }

    #[test]
    fn maps_mailbox_shortcuts() {
        assert_eq!(Mailbox::from_shortcut('1'), Some(Mailbox::Imbox));
        assert_eq!(Mailbox::from_shortcut('6'), Some(Mailbox::BubbleUp));
        assert_eq!(Mailbox::from_shortcut('9'), None);
    }

    #[test]
    fn parses_screener_clearances() {
        let value: Value = serde_json::from_str(
            r#"{
                "data": [
                    {"id": 11, "status": "pending", "name": "New Person", "email_address": "new@example.com"},
                    {"id": 12, "status": "denied", "name": "", "email_address": "no-reply@spam.example", "decided_at": "2026-11-27"}
                ]
            }"#,
        )
        .unwrap();
        let rows: Vec<Clearance> = serde_json::from_value(value["data"].clone()).unwrap();
        assert_eq!(rows.len(), 2);
        assert!(rows[0].is_pending());
        assert_eq!(rows[0].sender(), "New Person");
        assert!(!rows[1].is_pending());
        // A sender with no name is shown by their address.
        assert_eq!(rows[1].sender(), "no-reply@spam.example");
        assert_eq!(rows[1].decided_at.as_deref(), Some("2026-11-27"));
    }

    #[test]
    fn parses_thread_entries() {
        let value: Value = serde_json::from_str(
            r#"{
                "data": [{
                    "id": 3,
                    "body": "Hello there",
                    "creator": {"name": null, "email_address": "maya@example.com"}
                }]
            }"#,
        )
        .unwrap();
        let entries: Vec<Entry> = serde_json::from_value(value["data"].clone()).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].sender(), "maya@example.com");
        assert_eq!(entries[0].body, "Hello there");
    }

    #[test]
    fn parses_search_results() {
        let value: Value = serde_json::from_str(
            r#"{
                "data": [{
                    "id": 123,
                    "topic_id": 124,
                    "subject": "Subject",
                    "updated_at": "2026-12-01T10:00:00Z",
                    "messages": [{
                        "id": 456,
                        "kind": "email",
                        "summary": "Snippet",
                        "created_at": "2026-12-01T10:00:00Z",
                        "updated_at": "2026-12-01T10:00:00Z",
                        "creator": {"name": "Alice", "email_address": "alice@example.com"},
                        "alternative_sender_name": "Alice Team",
                        "app_url": "https://app.hey.com/topics/124"
                    }]
                }]
            }"#,
        )
        .unwrap();
        let results: Vec<SearchResult> = serde_json::from_value(value["data"].clone()).unwrap();
        assert_eq!(results.len(), 1);
        let result = &results[0];
        assert_eq!(result.topic_id(), 124);
        assert_eq!(result.sender(), "Alice Team");
        assert_eq!(result.sender_email().as_deref(), Some("alice@example.com"));
        assert_eq!(result.summary(), Some("Snippet"));
        assert_eq!(
            result.app_url().as_deref(),
            Some("https://app.hey.com/topics/124")
        );
        assert_eq!(result.message_count(), 1);
    }

    #[test]
    fn search_operator_parser_extracts_refinements() {
        let parsed = parse_search_query(
            r#"quarterly from:"Jane Doe" to:team@example.com subject:"Road map" in:paper-trail has:pdf label:Finance "exact words""#,
            Some("imbox"),
            Some("last_30_days"),
            Some("images"),
        );
        assert_eq!(parsed.query, r#"quarterly "exact words""#);
        assert_eq!(parsed.from.as_deref(), Some("Jane Doe"));
        assert_eq!(parsed.to.as_deref(), Some("team@example.com"));
        assert_eq!(parsed.subject.as_deref(), Some("Road map"));
        assert_eq!(parsed.in_box.as_deref(), Some("papertrail"));
        assert_eq!(parsed.attachment.as_deref(), Some("pdfs"));
        assert_eq!(parsed.label.as_deref(), Some("Finance"));
        assert_eq!(parsed.date.as_deref(), Some("last_30_days"));

        let chips = parse_search_query("", Some("feed"), Some("year"), Some("calendar"));
        assert_eq!(chips.in_box.as_deref(), Some("feed"));
        assert_eq!(chips.attachment.as_deref(), Some("calendar_invites"));
        assert!(!chips.is_empty());
        assert!(parse_search_query("", None, None, None).is_empty());
    }

    #[test]
    fn search_args_put_flags_before_double_dash_query() {
        let query = SearchQuery {
            query: "-panic plans".to_owned(),
            in_box: Some("imbox".to_owned()),
            from: Some("Alice".to_owned()),
            to: Some("team@example.com".to_owned()),
            subject: Some("Roadmap".to_owned()),
            date: Some("last_7_days".to_owned()),
            attachment: Some("pdfs".to_owned()),
            label: Some("Finance".to_owned()),
        };
        assert_eq!(
            search_args(&query, 2),
            [
                "search",
                "--in",
                "imbox",
                "--from",
                "Alice",
                "--to",
                "team@example.com",
                "--subject",
                "Roadmap",
                "--date",
                "last_7_days",
                "--attachment",
                "pdfs",
                "--label",
                "Finance",
                "--page",
                "2",
                "--json",
                "--",
                "-panic plans"
            ]
        );
    }

    #[test]
    fn parses_attachments_and_formats_sizes() {
        let value: serde_json::Value = serde_json::from_str(r#"{"data":[{"id":"67890:1","message_id":67890,"filename":"quarterly-report.pdf","content_type":"application/pdf","byte_size":123456}]}"#).unwrap();
        let rows: Vec<Attachment> = serde_json::from_value(value["data"].clone()).unwrap();
        assert_eq!(rows[0].display_name(), "quarterly-report.pdf");
        assert_eq!(rows[0].formatted_size(), "121 KB");
        assert_eq!(format_byte_size(2 * 1024 * 1024), "2.0 MB");
        assert_eq!(format_byte_size(3 * 1024 * 1024 * 1024), "3.0 GB");
        assert_eq!(
            Attachment {
                id: "a".into(),
                message_id: 0,
                filename: String::new(),
                content_type: String::new(),
                byte_size: 0
            }
            .formatted_size(),
            "—"
        );
        assert_eq!(
            Attachment {
                id: "a".into(),
                message_id: 0,
                filename: "x".into(),
                content_type: String::new(),
                byte_size: 512
            }
            .formatted_size(),
            "512 B"
        );
    }

    #[test]
    fn attachment_safe_filename_blocks_path_traversal() {
        let a = Attachment {
            id: "a".into(),
            message_id: 0,
            filename: " ../../\\evil/./report.pdf ".into(),
            content_type: String::new(),
            byte_size: 0,
        };
        assert!(!a.safe_filename().contains('/'));
        assert!(!a.safe_filename().contains('\\'));
        assert!(!a.safe_filename().starts_with('.'));
        assert_eq!(
            Attachment {
                id: "a".into(),
                message_id: 0,
                filename: "../..".into(),
                content_type: String::new(),
                byte_size: 0
            }
            .safe_filename(),
            "attachment"
        );
    }

    #[test]
    fn compose_and_reply_args_include_repeatable_attach_flags() {
        let paths = vec![
            PathBuf::from("/tmp/a file.pdf"),
            PathBuf::from("/tmp/ümlaut.png"),
        ];
        let compose = compose_args("a@example.com", "", "", None, "Hi", false, &paths);
        assert_eq!(compose.iter().filter(|arg| *arg == "--attach").count(), 2);
        assert!(compose.contains(&PathBuf::from("/tmp/a file.pdf").into_os_string()));
        let reply = reply_args(42, "", "", true, &paths);
        assert_eq!(reply[0], "reply");
        assert_eq!(reply[1], "42");
        assert!(reply.iter().any(|arg| *arg == "--draft"));
        let save = save_attachment_args("1:2", Path::new("/tmp/out file"));
        assert_eq!(save.iter().filter(|arg| *arg == "--json").count(), 1);
    }

    #[test]
    fn compose_reply_forward_args_include_cc_bcc_and_from() {
        let c = compose_args("to", "", "bcc", Some("me@example.com"), "s", false, &[]);
        assert!(c.iter().any(|a| a == "--from"));
        assert!(!c.iter().any(|a| a == "--cc"));
        let r = reply_args(1, "cc", "bcc", false, &[]);
        assert!(r.iter().any(|a| a == "--cc") && r.iter().any(|a| a == "--bcc"));
        let f = forward_args(2, "to", "cc", "", "note");
        assert!(f.iter().any(|a| a == "--message"));
    }

    #[test]
    fn parses_senders_contacts_and_server_drafts() {
        let sender: SenderAccount = serde_json::from_str(
            r#"{"id":1,"account_id":2,"email":"me@example.com","default":true}"#,
        )
        .unwrap();
        assert!(sender.default);
        let draft:ServerDraft=serde_json::from_str(r#"{"id":3,"subject":"Hi","to":"a@example.com,b@example.com","cc":[{"email_address":"c@example.com"}]}"#).unwrap();
        assert_eq!(draft.to, ["a@example.com", "b@example.com"]);
        assert_eq!(draft.cc, ["c@example.com"]);
    }

    #[test]
    fn bubble_and_bulk_args_build_correctly() {
        assert_eq!(
            posting_action_args("seen", &[1, 2]),
            vec!["seen".to_owned(), "1".to_owned(), "2".to_owned()]
        );
        assert_eq!(
            move_postings_args(&[1, 2], Mailbox::Feed),
            vec![
                "move".to_owned(),
                "1".to_owned(),
                "2".to_owned(),
                "--to".to_owned(),
                "feed".to_owned()
            ]
        );
        assert_eq!(
            bubble_up_args(&[1, 2], &BubbleSchedule::Now),
            vec![
                "bubble".to_owned(),
                "up".to_owned(),
                "1".to_owned(),
                "2".to_owned(),
                "--now".to_owned()
            ]
        );
        assert_eq!(
            bubble_up_args(&[1], &BubbleSchedule::OnDate("2026-12-04".into())),
            vec![
                "bubble".to_owned(),
                "up".to_owned(),
                "1".to_owned(),
                "--on".to_owned(),
                "2026-12-04".to_owned()
            ]
        );
        assert_eq!(
            bubble_pop_args(&[1, 2]),
            vec![
                "bubble".to_owned(),
                "pop".to_owned(),
                "1".to_owned(),
                "2".to_owned()
            ]
        );
    }

    #[test]
    fn parses_mail_accounts() {
        let accounts: Vec<MailAccount> = serde_json::from_str(
            r#"[{"id":"1","name":"Personal","active":true},{"id":"2","name":"Work","active":false}]"#,
        )
        .unwrap();
        assert_eq!(accounts[0].name, "Personal");
        assert!(accounts[0].active);
        assert_eq!(accounts[1].id, "2");
    }
    #[test]
    fn organize_and_saved_content_args_and_parsing() {
        assert_eq!(
            label_add_args(&[1, 2], 7),
            vec![
                "label".to_owned(),
                "add".to_owned(),
                "1".to_owned(),
                "2".to_owned(),
                "--to".to_owned(),
                "7".to_owned()
            ]
        );
        assert_eq!(
            label_remove_args(&[1], "all"),
            vec![
                "label".to_owned(),
                "remove".to_owned(),
                "1".to_owned(),
                "--from".to_owned(),
                "all".to_owned()
            ]
        );
        assert_eq!(
            collection_add_args(&[10], 3),
            vec![
                "collection".to_owned(),
                "add".to_owned(),
                "10".to_owned(),
                "--to".to_owned(),
                "3".to_owned()
            ]
        );
        assert_eq!(
            clip_create_args(44, "remember this"),
            vec![
                "clip".to_owned(),
                "create".to_owned(),
                "44".to_owned(),
                "--content".to_owned(),
                "remember this".to_owned()
            ]
        );
        assert_eq!(
            snippet_create_args("Hi", "Hello there"),
            vec![
                "snippet".to_owned(),
                "create".to_owned(),
                "--name".to_owned(),
                "Hi".to_owned(),
                "--content".to_owned(),
                "Hello there".to_owned()
            ]
        );

        let labels: Vec<Label> =
            serde_json::from_str(r#"[{"id":1,"title":"Receipts","postings_count":4}]"#).unwrap();
        assert_eq!(labels[0].name, "Receipts");
        let workflow: Workflow = serde_json::from_str(
            r#"{"id":2,"title":"Launch","stages":[{"id":3,"title":"Doing","topics":[{"id":9}]}]}"#,
        )
        .unwrap();
        assert_eq!(workflow.stages[0].postings[0].id, 9);
        let clip: Clip = serde_json::from_str(r#"{"id":4,"plain_text":"passage"}"#).unwrap();
        assert_eq!(clip.content, "passage");
        let postings = parse_posting_list(&serde_json::json!({"topics":[{"id":5}]})).unwrap();
        assert_eq!(postings[0].id, 5);
        let postings = parse_posting_list(&serde_json::json!([{"id":6}])).unwrap();
        assert_eq!(postings[0].id, 6);
    }
}
