pub mod compose;
pub mod keys;
pub mod library;
pub mod mail;
pub mod search;
pub mod triage;

pub use compose::*;
pub use keys::*;
pub use library::*;
pub use mail::*;
pub use search::*;
pub use triage::*;

pub use std::collections::HashSet;
pub use std::path::PathBuf;
pub use std::sync::Arc;
pub use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
pub use std::time::Duration;

pub use crate::cache::{CacheHandle, DraftRecord};
pub use crate::hey::{
    Attachment, BoxPage, BubbleSchedule, Clearance, Clip, Collection, Contact, Entry, HeyCli,
    Label, MailAccount, Mailbox, Posting, SearchResult, SenderAccount, ServerDraft, Snippet,
    Workflow, parse_search_query,
};
pub(crate) use crate::{
    agent, commands, images, login_item, notify, reading, rich, updater, watch,
};
pub use rune::{App, AppHandle, AppSpec, Key, KeyEvent, Mods, Spring, TextEdit, Tx, Waker};

/// How long the cursor rests on a posting before its thread is fetched, so
/// holding a key down does not start a CLI read for every row it passes.
pub const PREVIEW_DELAY: Duration = Duration::from_millis(120);
/// How long a thread stays on screen before its posting counts as read.
pub const READ_DELAY: Duration = Duration::from_millis(900);

/// How long startup keeps the splash up for a fresh Imbox before it shows the
/// stored one instead. A fetch usually lands inside this, so the list appears
/// once, already current, rather than appearing and then changing.
pub const RESUME_HOLD: Duration = Duration::from_millis(400);

/// The last session, picked up before `hey auth status` has answered: the account
/// it belonged to, and the fresh Imbox if that arrived before the answer did.
pub(crate) struct Resume {
    pub scope: String,
    /// The mailbox request the fresh page answers.
    pub seq: u64,
    pub page: Option<Result<BoxPage, String>>,
    /// The sign-in check could not run. A fresh page that arrives now is dropped
    /// rather than kept for a confirmation that may be minutes away.
    pub unanswered: bool,
}

/// How long to wait before asking again when the sign-in check could not run.
pub const AUTH_RETRY: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Loading,
    Onboarding,
    Mail,
}

/// Which Screener list is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenerTab {
    Waiting,
    History,
}

/// The Screener: senders waiting to be let in, and the ones already decided. The
/// feed says nothing about clearances, so the waiting count is asked for on a slow
/// clock and the badge keeps it.
pub struct Screener {
    /// Whether the Screener is on screen instead of a mailbox.
    pub open: bool,
    pub tab: ScreenerTab,
    pub waiting: Vec<Clearance>,
    pub history: Vec<Clearance>,
    pub cursor: Option<usize>,
    pub loading: bool,
    pub error: Option<String>,
    /// Senders waiting, as the sidebar badge counts them. Kept even while the
    /// Screener is closed, so the badge survives coming and going.
    pub pending: i64,
}

impl Screener {
    fn new() -> Self {
        Self {
            open: false,
            tab: ScreenerTab::Waiting,
            waiting: Vec::new(),
            history: Vec::new(),
            cursor: None,
            loading: false,
            error: None,
            pending: 0,
        }
    }

    /// The rows of the tab on screen.
    pub fn entries(&self) -> &[Clearance] {
        match self.tab {
            ScreenerTab::Waiting => &self.waiting,
            ScreenerTab::History => &self.history,
        }
    }
}

/// The full-canvas mail search screen.
pub struct SearchState {
    pub open: bool,
    pub query: TextEdit,
    pub box_filter: Option<String>,
    pub date_filter: Option<String>,
    pub attachment_filter: Option<String>,
    pub results: Vec<SearchResult>,
    pub cursor: Option<usize>,
    pub page: u32,
    pub has_more: bool,
    pub loading: bool,
    pub loading_more: bool,
    pub searched: bool,
    pub error: Option<String>,
}

impl SearchState {
    fn new() -> Self {
        Self {
            open: false,
            query: TextEdit::default(),
            box_filter: None,
            date_filter: None,
            attachment_filter: None,
            results: Vec::new(),
            cursor: None,
            page: 1,
            has_more: false,
            loading: false,
            loading_more: false,
            searched: false,
            error: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PostingAction {
    Seen,
    Unseen,
    Move(Mailbox),
    Trash,
    Spam,
    Ignore,
    StopIgnoring,
    BubbleUp,
}

/// A transient confirmation with an optional undo action.
#[derive(Clone, Debug)]
pub struct Toast {
    pub id: u64,
    pub message: String,
    pub action: Option<ToastAction>,
}

#[derive(Clone, Debug)]
pub enum ToastAction {
    UndoPosting {
        posting_ids: Vec<i64>,
        action: PostingAction,
        mailbox: Mailbox,
    },
    RevealPath(PathBuf),
}

/// The open "not looking right?" question about the current thread.
pub struct RenderAsk {
    pub app_url: String,
    pub sender_name: String,
    pub sender_email: String,
}

/// What the sheet under the cursor is writing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DraftKind {
    Reply { topic_id: i64 },
    Forward { topic_id: i64 },
    New,
}

impl DraftKind {
    /// Stable local key for this compose session.
    pub fn key(self) -> String {
        match self {
            Self::Reply { topic_id } => format!("reply:{topic_id}"),
            Self::Forward { topic_id } => format!("forward:{topic_id}"),
            Self::New => "new".to_owned(),
        }
    }

    pub fn supports_attachments(self) -> bool {
        !matches!(self, Self::Forward { .. })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DraftAttachment {
    pub path: PathBuf,
    pub name: String,
    pub byte_size: Option<u64>,
}

/// An open message being written. The fields themselves live beside it on [`State`],
/// so the view can bind each one without unwrapping an option.
pub struct Draft {
    pub kind: DraftKind,
    pub sending: bool,
    pub error: Option<String>,
}

impl Draft {
    pub fn title(&self) -> &'static str {
        match self.kind {
            DraftKind::Reply { .. } => "Reply",
            DraftKind::Forward { .. } => "Forward",
            DraftKind::New => "New message",
        }
    }

    /// A reply is addressed by HEY itself, so it names no recipient.
    pub fn wants_recipient(&self) -> bool {
        !matches!(self.kind, DraftKind::Reply { .. })
    }

    pub fn wants_subject(&self) -> bool {
        matches!(self.kind, DraftKind::New)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecipientField {
    To,
    Cc,
    Bcc,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DraftEntry {
    Local(DraftRecord),
    Server(ServerDraft),
}

impl DraftEntry {
    pub fn recipient_display(&self) -> String {
        match self {
            Self::Local(d) => d.recipient.clone(),
            Self::Server(d) => d.to.join(", "),
        }
    }
    pub fn subject_display(&self) -> String {
        match self {
            Self::Local(d) => d.subject.clone(),
            Self::Server(d) => d.subject.clone(),
        }
    }
    pub fn snippet(&self) -> String {
        match self {
            Self::Local(d) => d.body.clone(),
            Self::Server(d) => d.summary.clone().unwrap_or_else(|| d.body.clone()),
        }
    }
    pub fn source_label(&self) -> &'static str {
        match self {
            Self::Local(_) => "Local",
            Self::Server(_) => "HEY",
        }
    }
    pub fn date(&self) -> Option<String> {
        match self {
            Self::Local(_) => None,
            Self::Server(d) => d.updated_at.clone().or_else(|| d.created_at.clone()),
        }
    }
}

#[derive(Clone, Debug)]
pub struct BundleView {
    pub posting_id: i64,
    pub name: String,
    pub postings: Vec<Posting>,
    pub cursor: Option<usize>,
    pub loading: bool,
    pub error: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LibraryTab {
    Labels,
    Collections,
    Workflows,
    Clips,
    Snippets,
}

impl LibraryTab {
    pub fn name(self) -> &'static str {
        match self {
            Self::Labels => "Labels",
            Self::Collections => "Collections",
            Self::Workflows => "Workflows",
            Self::Clips => "Clips",
            Self::Snippets => "Snippets",
        }
    }
}

#[derive(Clone, Debug)]
pub enum LibraryDrill {
    Label {
        id: i64,
        name: String,
        postings: Vec<Posting>,
        cursor: Option<usize>,
        loading: bool,
    },
    Collection {
        id: i64,
        name: String,
        postings: Vec<Posting>,
        cursor: Option<usize>,
        loading: bool,
    },
    Workflow {
        workflow: Workflow,
        loading: bool,
    },
}

#[derive(Clone, Debug)]
pub struct LibraryState {
    pub open: bool,
    pub tab: LibraryTab,
    pub drill: Option<LibraryDrill>,
    pub cursor: Option<usize>,
    pub loading: bool,
    pub error: Option<String>,
    pub labels: Vec<Label>,
    pub collections: Vec<Collection>,
    pub workflows: Vec<Workflow>,
    pub clips: Vec<Clip>,
    pub snippets: Vec<Snippet>,
    pub creating: bool,
    pub create_name: TextEdit,
    pub create_body: TextEdit,
}

impl LibraryState {
    fn new() -> Self {
        Self {
            open: false,
            tab: LibraryTab::Labels,
            drill: None,
            cursor: None,
            loading: false,
            error: None,
            labels: Vec::new(),
            collections: Vec::new(),
            workflows: Vec::new(),
            clips: Vec::new(),
            snippets: Vec::new(),
            creating: false,
            create_name: TextEdit::default(),
            create_body: TextEdit::default(),
        }
    }
}

pub struct State {
    pub cli: HeyCli,
    pub handle: AppHandle<State>,
    pub screen: Screen,
    /// Whether the focused full-canvas thread reader is open over the inbox list.
    pub thread_open: bool,
    pub mailbox: Mailbox,
    pub screener: Screener,
    pub search: SearchState,
    pub postings: Vec<Posting>,
    pub next_page: Option<String>,
    pub cursor: Option<usize>,
    /// Whether the reader has explicitly chosen a row since this mailbox loaded.
    pub cursor_touched: bool,
    pub selected: Option<i64>,
    pub selected_subject: Option<String>,
    pub thread: Vec<Entry>,
    pub thread_attachments: Vec<Attachment>,
    pub thread_attachments_topic: Option<i64>,
    pub saving_attachment: Option<String>,
    pub attachment_seq: u64,
    pub loading_mail: bool,
    pub loading_more: bool,
    pub loading_thread: bool,
    pub error: Option<String>,
    pub thread_error: Option<String>,
    pub auth_url: Option<String>,
    pub show_help: bool,
    pub show_settings: bool,
    /// The "not looking right?" question, while it is up.
    pub render_ask: Option<RenderAsk>,
    /// The app's native window, captured when it is created, for the webview.
    pub window: Option<rune::WindowHandle>,
    /// The attached webview, created on first use.
    pub rich: Option<rich::Rich>,
    /// The thread shown in the webview instead of the cleaned reading pane.
    pub rich_view: Option<i64>,
    /// The reading pane's rect in window points, reported by its layout.
    pub(crate) rich_rect: Option<[f32; 4]>,
    /// Why the webview could not attach, shown in the reading pane.
    pub rich_error: Option<String>,
    /// The message being written, and its fields.
    pub draft: Option<Draft>,
    pub draft_to: TextEdit,
    pub draft_subject: TextEdit,
    pub draft_body: TextEdit,
    pub draft_cc: TextEdit,
    pub draft_bcc: TextEdit,
    pub draft_show_cc: bool,
    pub draft_from: Option<String>,
    pub draft_drop_hover: bool,
    pub draft_ac_field: Option<RecipientField>,
    pub draft_ac_cursor: usize,
    pub draft_ac_dismissed: bool,
    pub draft_server_id: Option<i64>,
    pub draft_attachments: Vec<DraftAttachment>,
    /// Stable local key for the open compose session, and the values it started
    /// with so closing can tell whether there is anything to save.
    pub draft_key: Option<String>,
    pub draft_snapshot: (String, String, String, String, String),
    /// Whether this sheet was restored from a saved draft.
    pub draft_saved: bool,
    /// Whether the discard confirmation is showing.
    pub draft_prompt: bool,
    /// Resolved reply recipients / forward context, shown under the title.
    pub draft_recipient_hint: Option<String>,
    /// The command palette.
    pub show_palette: bool,
    pub palette_query: TextEdit,
    pub palette_cursor: usize,
    /// A transient confirmation/undo message.
    pub senders: Vec<SenderAccount>,
    pub contacts: Vec<Contact>,
    pub accounts: Vec<MailAccount>,
    pub selected_ids: HashSet<i64>,
    pub bubble_prompt: Option<Vec<i64>>,
    pub bubble_date: TextEdit,
    pub bubble_error: Option<String>,
    pub bubble_cursor: usize,
    pub bundle: Option<BundleView>,
    pub bundle_seq: u64,
    pub library: LibraryState,
    pub library_seq: u64,
    pub label_prompt: Option<Vec<i64>>,
    pub label_new_name: TextEdit,
    pub label_error: Option<String>,
    pub label_cursor: usize,
    pub clip_prompt: Option<i64>,
    pub clip_content: TextEdit,
    pub clip_error: Option<String>,
    pub drafts_open: bool,
    pub server_drafts: Vec<ServerDraft>,
    pub local_drafts: Vec<DraftRecord>,
    pub drafts_cursor: Option<usize>,
    pub drafts_loading: bool,
    pub drafts_error: Option<String>,
    pub drafts_seq: u64,
    pub toast: Option<Toast>,
    pub toast_seq: u64,
    /// Whether a 900 ms dwell marks mail read, or only Enter/click does.
    pub read_on_preview: bool,
    /// Quiet selective notifications for newly arriving Imbox mail.
    pub notify_imbox: bool,
    /// Whether the Dock icon carries the unread Imbox + waiting Screener count.
    pub dock_badge: bool,
    pub notify_permission: Option<rune_notify::Permission>,
    pub imbox_unread: u32,
    /// Sparkle when running from a packaged macOS bundle.
    pub updater: Option<updater::Updater>,
    pub auto_check_updates: bool,
    /// Whether the reading pane shows the raw body instead of the cleaned pass.
    pub expand_trimmed: bool,
    /// A live reply arrived while the rich view was open; offer a reload rather
    /// than resetting the reader's scroll position.
    pub rich_stale: bool,
    /// The signed-in account filter, for the settings pane.
    pub account_label: Option<String>,
    /// Whether the Screener's clear-all confirmation is showing.
    pub screener_confirm_clear: bool,
    /// Proxied picture addresses for the open thread, in document order.
    pub pictures: Vec<String>,
    /// Pictures from HEY pass, once their bytes are on disk.
    pub images: Option<images::Images>,
    /// Bumped when a picture lands, so the body is drawn again with it.
    pub image_epoch: u64,
    thread_scroll: f32,
    /// Local SQLite cache: instant boxes and threads, and reading with no network.
    pub(crate) cache: Option<CacheHandle>,
    /// Whether mail is arriving on its own, and the watch that brings it.
    watcher: Option<watch::Watcher>,
    /// Bumped whenever the highlighted posting changes. Delayed work compares it
    /// so a fetch for a row the cursor left does nothing.
    preview_seq: Arc<AtomicU64>,
    /// Request generations for mailbox, Screener, read-mark and rich-view work.
    pub mail_seq: u64,
    pub screener_seq: u64,
    pub search_seq: u64,
    /// Worker-visible mirror of `search_seq`, so debounced work can stop before the network.
    search_seq_guard: Arc<AtomicU64>,
    pub read_seq: u64,
    pub rich_seq: u64,
    /// Bumped when the signed-in HEY identity/account filter changes, so work
    /// started for the previous account cannot touch the new one.
    pub account_seq: u64,
    /// Whether the rich document is being fetched; the native view stays hidden
    /// until the new document is ready, so stale mail is never shown under a new
    /// subject.
    pub rich_loading: bool,
    /// Whether the live feed is currently connected.
    pub live_connected: bool,
    /// Browser sign-in is in flight, and its cancellation flag.
    pub login_in_flight: bool,
    pub login_cancel: Arc<AtomicBool>,
    /// Sign-in succeeded and the first Imbox page is being fetched before
    /// revealing the three-pane mail view.
    pub opening_mail: bool,
    /// Startup auth check failed (for example, offline) rather than reporting
    /// signed-out; retrying re-checks auth status before forcing a new login.
    pub startup_auth_failed: bool,
    /// The Screener poll is started once per process.
    screener_poll_started: bool,
    /// The signed-in HEY identity and account filter, as the cache partitions by.
    pub(crate) scope: Option<String>,
    /// Startup's head start, until the sign-in check confirms or refuses it.
    pub(crate) resume: Option<Resume>,
    /// The stored Imbox startup read, until it is shown or a fresh one wins.
    pub(crate) stored_first: Option<(u64, BoxPage)>,
    /// Whether mail keeps arriving while the app is closed, whether this build
    /// can do that at all, and whether System Settings has switched it off.
    pub background_agent: bool,
    pub background_supported: bool,
    pub background_blocked: bool,
}

impl State {
    pub fn new(handle: AppHandle<State>) -> Self {
        let cache = CacheHandle::open();
        let read_on_preview = cache
            .as_ref()
            .and_then(|cache| cache.setting("read_on_preview"))
            .as_deref()
            != Some("off");
        let notify_imbox = cache
            .as_ref()
            .and_then(|cache| cache.setting("notify_imbox"))
            .as_deref()
            == Some("on");
        let dock_badge = cache
            .as_ref()
            .and_then(|cache| cache.setting("dock_badge"))
            .as_deref()
            != Some("off");
        let background_agent = cache
            .as_ref()
            .and_then(|cache| cache.setting(agent::SETTING))
            .as_deref()
            != Some("off");
        agent::set_wanted(background_agent);
        Self {
            cli: HeyCli::discover(),
            handle,
            screen: Screen::Loading,
            thread_open: false,
            mailbox: Mailbox::Imbox,
            screener: Screener::new(),
            search: SearchState::new(),
            postings: Vec::new(),
            next_page: None,
            cursor: None,
            cursor_touched: false,
            selected: None,
            selected_subject: None,
            thread: Vec::new(),
            thread_attachments: Vec::new(),
            thread_attachments_topic: None,
            saving_attachment: None,
            attachment_seq: 0,
            loading_mail: false,
            loading_more: false,
            loading_thread: false,
            error: None,
            thread_error: None,
            auth_url: None,
            show_help: false,
            show_settings: false,
            render_ask: None,
            window: None,
            rich: None,
            rich_view: None,
            rich_rect: None,
            rich_error: None,
            draft: None,
            draft_to: TextEdit::default(),
            draft_subject: TextEdit::default(),
            draft_body: TextEdit::default(),
            draft_cc: TextEdit::default(),
            draft_bcc: TextEdit::default(),
            draft_show_cc: false,
            draft_from: None,
            draft_drop_hover: false,
            draft_ac_field: None,
            draft_ac_cursor: 0,
            draft_ac_dismissed: false,
            draft_server_id: None,
            draft_attachments: Vec::new(),
            draft_key: None,
            draft_snapshot: (
                String::new(),
                String::new(),
                String::new(),
                String::new(),
                String::new(),
            ),
            draft_saved: false,
            draft_prompt: false,
            draft_recipient_hint: None,
            show_palette: false,
            palette_query: TextEdit::default(),
            palette_cursor: 0,
            senders: Vec::new(),
            contacts: Vec::new(),
            accounts: Vec::new(),
            selected_ids: HashSet::new(),
            bubble_prompt: None,
            bubble_date: TextEdit::default(),
            bubble_error: None,
            bubble_cursor: 0,
            bundle: None,
            bundle_seq: 0,
            library: LibraryState::new(),
            library_seq: 0,
            label_prompt: None,
            label_new_name: TextEdit::default(),
            label_error: None,
            label_cursor: 0,
            clip_prompt: None,
            clip_content: TextEdit::default(),
            clip_error: None,
            drafts_open: false,
            server_drafts: Vec::new(),
            local_drafts: Vec::new(),
            drafts_cursor: None,
            drafts_loading: false,
            drafts_error: None,
            drafts_seq: 0,
            toast: None,
            toast_seq: 0,
            read_on_preview,
            notify_imbox,
            dock_badge,
            notify_permission: None,
            imbox_unread: 0,
            updater: None,
            auto_check_updates: true,
            expand_trimmed: false,
            rich_stale: false,
            account_label: None,
            screener_confirm_clear: false,
            pictures: Vec::new(),
            images: None,
            image_epoch: 0,
            thread_scroll: 0.0,
            cache,
            watcher: None,
            preview_seq: Arc::new(AtomicU64::new(0)),
            mail_seq: 0,
            screener_seq: 0,
            search_seq: 0,
            search_seq_guard: Arc::new(AtomicU64::new(0)),
            read_seq: 0,
            rich_seq: 0,
            account_seq: 0,
            rich_loading: false,
            live_connected: false,
            login_in_flight: false,
            login_cancel: Arc::new(AtomicBool::new(false)),
            opening_mail: false,
            startup_auth_failed: false,
            screener_poll_started: false,
            scope: None,
            resume: None,
            stored_first: None,
            background_agent,
            background_supported: agent::supported(),
            background_blocked: false,
        }
    }
}

pub fn should_show_rich(
    thread_open: bool,
    rich_view: Option<i64>,
    rich_loading: bool,
    has_error: bool,
    overlay: bool,
) -> bool {
    thread_open && rich_view.is_some() && !rich_loading && !has_error && !overlay
}

impl State {
    /// Keeps the native webview below Rune overlays and hidden whenever the user
    /// is in the inbox list or Screener.
    pub fn sync_rich(&self) {
        let Some(rich) = &self.rich else {
            return;
        };
        let overlay = self.show_help
            || self.show_settings
            || self.show_palette
            || self.draft.is_some()
            || self.draft_prompt
            || self.render_ask.is_some()
            || self.screener.open
            || self.screener_confirm_clear
            || self.bubble_prompt.is_some()
            || self.label_prompt.is_some()
            || self.clip_prompt.is_some();
        if !should_show_rich(
            self.thread_open,
            self.rich_view,
            self.rich_loading,
            self.rich_error.is_some(),
            overlay,
        ) {
            rich.hide();
        } else if let Some(rect) = self.rich_rect {
            rich.show(rect);
        }
    }
}

pub fn startup(handle: AppHandle<State>, cli: HeyCli, window: rune::WindowHandle) {
    handle.update(move |state, _| {
        if let Some(updater) = updater::Updater::start() {
            state.auto_check_updates = updater.automatically_checks();
            state.updater = Some(updater);
        }
        state.window = Some(window);
        resume(state);
        refresh_background_status(state);
    });
    let click_handle = handle.clone();
    notify::init(
        move |click| {
            click_handle.update(move |state, tx| handle_notification_click(state, tx, click));
        },
        {
            let handle = handle.clone();
            move |permission| {
                handle.update(move |state, _| state.notify_permission = Some(permission));
            }
        },
    );
    check_auth_status(handle, cli, None);
}

/// Picks the last session up where it stopped, before the sign-in check has
/// answered: the stored Imbox is read, a fresh one is asked for, and whichever is
/// right to show first goes on screen. With the background agent following HEY the
/// stored list is already current and shows at once; without it the splash waits
/// [`RESUME_HOLD`] for the fresh one. The sign-in check, running alongside, then
/// confirms the session or takes it back.
pub fn resume(state: &mut State) {
    let Some(cache) = state.cache.clone() else {
        return;
    };
    let Some(scope) = cache.setting(LAST_SCOPE).filter(|scope| !scope.is_empty()) else {
        return;
    };
    cache.set_scope(&scope);
    let Some(stored) = cache.page(Mailbox::Imbox) else {
        return;
    };
    // Until the sign-in check confirms this account, nothing read from HEY is
    // written under it: the CLI may have been pointed elsewhere since.
    cache.hold_mail(true);
    state.scope = Some(scope.clone());
    state.account_label = cache
        .setting(LAST_ACCOUNT)
        .filter(|label| !label.is_empty());
    state.mailbox = Mailbox::Imbox;
    state.mail_seq = state.mail_seq.wrapping_add(1);
    let seq = state.mail_seq;
    state.resume = Some(Resume {
        scope: scope.clone(),
        seq,
        page: None,
        unanswered: false,
    });
    state.stored_first = Some((seq, stored));
    state.loading_mail = true;
    state.opening_mail = true;
    // Following starts before the fresh page is asked for, so mail that arrives
    // while it is on its way is not lost between the two.
    start_watch(state);

    let cli = state.cli.clone();
    let handle = state.handle.clone();
    std::thread::spawn(move || {
        let result = fetch_initial_box_page(&cli, Mailbox::Imbox);
        handle.update(move |state, tx| {
            if state.mail_seq != seq || state.mailbox != Mailbox::Imbox {
                return;
            }
            match &mut state.resume {
                Some(resume) if resume.unanswered => state.loading_mail = false,
                // Not confirmed yet: this page may belong to another account.
                Some(resume) => resume.page = Some(result),
                None => finish_load(state, tx, Mailbox::Imbox, result, false),
            }
        });
    });

    // The stored list shows as soon as the agent says it is current, and after
    // the hold whatever the agent says.
    let handle = state.handle.clone();
    std::thread::spawn(move || {
        if agent::live(&scope) {
            handle.update(move |state, _| show_stored_first(state, seq));
        }
    });
    let handle = state.handle.clone();
    std::thread::spawn(move || {
        std::thread::sleep(RESUME_HOLD);
        handle.update(move |state, _| show_stored_first(state, seq));
    });
}

/// Shows the Imbox startup read from the cache, once, unless a fresh one has
/// been shown since or the reader has moved on.
pub fn show_stored_first(state: &mut State, seq: u64) {
    let Some((stored_seq, stored)) = state.stored_first.take() else {
        return;
    };
    if stored_seq != seq || state.mail_seq != seq || state.mailbox != Mailbox::Imbox {
        return;
    }
    apply_page(state, stored, false, None);
    if state.opening_mail {
        state.opening_mail = false;
        state.screen = Screen::Mail;
    }
}

const LAST_SCOPE: &str = "last_scope";
const LAST_ACCOUNT: &str = "last_account";

/// Points the cache at the signed-in account and remembers it for the next
/// launch, which is what lets [`resume`] start before the sign-in check answers.
pub fn remember_session(state: &mut State, scope: &str, label: Option<&str>) {
    state.scope = Some(scope.to_owned());
    if let Some(cache) = &state.cache {
        cache.set_scope(scope);
        cache.hold_mail(false);
        cache.set_setting(LAST_SCOPE, scope);
        cache.set_setting(LAST_ACCOUNT, label.unwrap_or(""));
    }
}

/// Forgets the remembered session, so the next launch waits for a sign-in.
pub fn forget_session(state: &mut State) {
    state.scope = None;
    state.resume = None;
    state.stored_first = None;
    if let Some(cache) = &state.cache {
        cache.hold_mail(false);
        cache.set_setting(LAST_SCOPE, "");
        cache.set_setting(LAST_ACCOUNT, "");
    }
}

/// Takes back whatever [`resume`] put on screen or has in flight.
fn abandon_resume(state: &mut State) {
    stop_watch(state);
    state.resume = None;
    state.stored_first = None;
    state.mail_seq = state.mail_seq.wrapping_add(1);
    state.loading_mail = false;
    state.postings.clear();
    state.next_page = None;
    state.cursor = None;
    state.cursor_touched = false;
    clear_preview(state);
}

/// Asks the system whether the background agent was switched off there.
pub fn refresh_background_status(state: &mut State) {
    if !state.background_supported {
        return;
    }
    let handle = state.handle.clone();
    std::thread::spawn(move || {
        let blocked = login_item::status() == login_item::Status::RequiresApproval;
        handle.update(move |state, _| state.background_blocked = blocked);
    });
}

/// Switches whether mail keeps arriving while the app is closed. Off removes the
/// login item and stops the agent; the app then follows HEY itself, as it does in
/// a build with no agent.
pub fn toggle_background_agent(state: &mut State) {
    if !state.background_supported {
        show_toast(
            state,
            "Running in the background needs the packaged app".to_owned(),
            None,
        );
        return;
    }
    state.background_agent = !state.background_agent;
    let on = state.background_agent;
    agent::set_wanted(on);
    if let Some(cache) = &state.cache {
        cache.set_setting(agent::SETTING, if on { "on" } else { "off" });
    }
    // The watch is started again either way: through the agent, which that
    // starts, or on its own.
    if state.watcher.is_some() {
        stop_watch(state);
        start_watch(state);
    }
    if on {
        refresh_background_status(state);
    } else {
        state.background_blocked = false;
        std::thread::spawn(|| {
            let _ = login_item::unregister();
            agent::quit();
        });
    }
}

pub fn handle_notification_click(state: &mut State, tx: &mut Tx, click: rune_notify::Click) {
    if click.action() == Some("mark_seen") {
        if let Some(posting_id) = click.get("posting_id").and_then(|id| id.parse().ok()) {
            if state.mailbox != Mailbox::Imbox
                && let Some(cache) = &state.cache
                && let Some(mut page) = cache.page(Mailbox::Imbox)
                && let Some(posting) = page
                    .postings
                    .iter_mut()
                    .find(|posting| posting.id == posting_id)
            {
                posting.seen = true;
                cache.touch_posting(Mailbox::Imbox, posting);
            }
            if !posting_action(state, posting_id, PostingAction::Seen) {
                execute_posting_action(state, posting_id, PostingAction::Seen, false);
            }
        }
        return;
    }

    notify::bring_to_front();
    let Some(topic_id) = click.get("topic_id").and_then(|id| id.parse().ok()) else {
        return;
    };
    state.show_help = false;
    state.show_settings = false;
    state.show_palette = false;
    state.render_ask = None;
    state.screener.open = false;
    state.drafts_open = false;
    dismiss_search(state);
    if state.mailbox != Mailbox::Imbox {
        switch_mailbox(state, Mailbox::Imbox);
    }
    if let Some(index) = state
        .postings
        .iter()
        .position(|posting| posting.topic_id == Some(topic_id))
    {
        state.cursor = Some(index);
    }
    state.thread_open = true;
    tx.blur();
    preview_thread(state, topic_id, false);
    fetch_attachments(state, topic_id, false);
}

pub fn check_auth_status(
    handle: AppHandle<State>,
    cli: HeyCli,
    window: Option<rune::WindowHandle>,
) {
    std::thread::spawn(move || {
        let result = cli.auth_status();
        handle.update(move |state, tx| {
            if let Some(window) = window {
                state.window = Some(window);
            }
            match result {
                Ok(status) if status.authenticated => {
                    let scope = status.scope();
                    let label = status
                        .mail_account
                        .clone()
                        .or_else(|| status.install_id.clone());
                    let resumed = state.resume.take();
                    remember_session(state, &scope, label.as_deref());
                    state.account_label = label;
                    state.startup_auth_failed = false;
                    state.error = None;
                    match resumed {
                        // The session startup picked up is the one signed in:
                        // its Imbox is on screen or on its way there.
                        Some(resume) if resume.scope == scope => {
                            let current =
                                state.mail_seq == resume.seq && state.mailbox == Mailbox::Imbox;
                            if resume.unanswered {
                                // The fresh page was let go while the check
                                // could not run: ask again.
                                load_mail(state, false);
                            } else if current && let Some(page) = resume.page {
                                finish_load(state, tx, Mailbox::Imbox, page, false);
                            }
                        }
                        other => {
                            // Another account signed in since: none of what
                            // startup read is this one's.
                            if other.is_some() {
                                abandon_resume(state);
                            }
                            state.account_seq = state.account_seq.wrapping_add(1);
                            state.opening_mail = false;
                            state.screen = Screen::Mail;
                            load_mail(state, false);
                        }
                    }
                    start_watch(state);
                    start_screener_poll(state);
                    fetch_senders_and_contacts(state);
                    refresh_drafts(state);
                }
                Ok(_) => {
                    if state.resume.is_some() {
                        abandon_resume(state);
                    }
                    forget_session(state);
                    state.account_label = None;
                    state.startup_auth_failed = false;
                    state.opening_mail = false;
                    state.error = None;
                    state.screen = Screen::Onboarding;
                }
                // The CLI could not say, which is what offline looks like. With
                // stored mail to read, reading goes on, but the account stays
                // unconfirmed: nothing fetched is kept, and the check is asked
                // again until it answers.
                Err(_) if state.resume.is_some() => {
                    let seq = state.resume.as_mut().map(|resume| {
                        resume.unanswered = true;
                        resume.page = None;
                        resume.seq
                    });
                    state.loading_mail = false;
                    if let Some(seq) = seq {
                        show_stored_first(state, seq);
                    }
                    let handle = state.handle.clone();
                    let cli = state.cli.clone();
                    std::thread::spawn(move || {
                        std::thread::sleep(AUTH_RETRY);
                        let again = handle.clone();
                        handle.update(move |state, _| {
                            if state.resume.is_some() {
                                check_auth_status(again, cli, None);
                            }
                        });
                    });
                }
                Err(error) => {
                    state.startup_auth_failed = true;
                    state.opening_mail = false;
                    state.error = Some(error);
                    state.screen = Screen::Onboarding;
                }
            }
        });
    });
}

pub fn retry_auth_status(state: &mut State) {
    if state.login_in_flight || state.opening_mail {
        return;
    }
    state.error = None;
    state.startup_auth_failed = false;
    state.screen = Screen::Loading;
    check_auth_status(state.handle.clone(), state.cli.clone(), None);
}

pub fn dismiss_onboarding_error(state: &mut State) {
    state.error = None;
    state.startup_auth_failed = false;
}

pub fn cancel_login(state: &mut State) {
    state.login_cancel.store(true, Ordering::SeqCst);
}

pub fn start_login(state: &mut State) {
    if state.login_in_flight || state.opening_mail {
        return;
    }
    state.search = SearchState::new();
    state.senders.clear();
    state.contacts.clear();
    state.accounts.clear();
    state.library = LibraryState::new();
    state.bundle = None;
    state.label_prompt = None;
    state.clip_prompt = None;
    state.selected_ids.clear();
    state.bubble_prompt = None;
    state.bubble_date.clear();
    state.bubble_error = None;
    state.drafts_open = false;
    state.server_drafts.clear();
    state.local_drafts.clear();
    state.drafts_cursor = None;
    state.drafts_error = None;
    state.drafts_seq = state.drafts_seq.wrapping_add(1);
    reset_compose_transient(state);
    state.imbox_unread = 0;
    sync_dock_badge(state);
    bump_search_seq(state);
    state.error = None;
    state.startup_auth_failed = false;
    state.auth_url = None;
    state.login_in_flight = true;
    state.login_cancel = Arc::new(AtomicBool::new(false));
    let cancel = state.login_cancel.clone();

    let cli = state.cli.clone();
    let handle = state.handle.clone();
    std::thread::spawn(move || {
        let url_handle = handle.clone();
        let result = cli
            .login(
                |url| {
                    let url = url.to_owned();
                    let update = url_handle.clone();
                    update.update(move |state, tx| {
                        state.auth_url = Some(url.clone());
                        let _ = tx.open_url(&url);
                    });
                },
                cancel,
            )
            .and_then(|()| cli.auth_status());

        handle.update(move |state, _| {
            state.login_in_flight = false;
            state.auth_url = None;
            match result {
                Ok(status) if status.authenticated => {
                    let label = status
                        .mail_account
                        .clone()
                        .or_else(|| status.install_id.clone());
                    remember_session(state, &status.scope(), label.as_deref());
                    state.account_seq = state.account_seq.wrapping_add(1);
                    state.account_label = label;
                    // A different HEY identity or account filter must never see
                    // the previous account's rows, thread, or live feed.
                    stop_watch(state);
                    state.postings.clear();
                    state.next_page = None;
                    state.cursor = None;
                    state.cursor_touched = false;
                    state.screener = Screener::new();
                    state.search = SearchState::new();
                    state.screener_seq = state.screener_seq.wrapping_add(1);
                    bump_search_seq(state);
                    state.live_connected = false;
                    clear_preview(state);
                    // Hold the calm onboarding canvas until the first Imbox page
                    // lands so sign-in hands straight into populated mail.
                    state.opening_mail = true;
                    load_mail(state, false);
                    start_watch(state);
                    start_screener_poll(state);
                }
                Ok(_) => state.error = Some("Sign-in did not complete".to_owned()),
                Err(error) if error == "Sign-in cancelled" => state.error = None,
                Err(error) => state.error = Some(error),
            }
        });
    });
}

pub fn sign_out(state: &mut State) {
    let cli = state.cli.clone();
    let handle = state.handle.clone();
    state.show_settings = false;
    std::thread::spawn(move || {
        let result = cli.logout();
        // The agent was following this account; it stops when it reads the
        // sign-in again.
        agent::reload();
        handle.update(move |state, _| {
            stop_watch(state);
            forget_session(state);
            state.account_seq = state.account_seq.wrapping_add(1);
            state.screen = Screen::Onboarding;
            state.account_label = None;
            state.postings.clear();
            state.next_page = None;
            state.cursor = None;
            state.cursor_touched = false;
            state.screener = Screener::new();
            state.search = SearchState::new();
            state.senders.clear();
            state.contacts.clear();
            state.accounts.clear();
            state.library = LibraryState::new();
            state.bundle = None;
            state.label_prompt = None;
            state.clip_prompt = None;
            state.selected_ids.clear();
            state.bubble_prompt = None;
            state.bubble_date.clear();
            state.bubble_error = None;
            state.server_drafts.clear();
            state.local_drafts.clear();
            state.drafts_open = false;
            state.drafts_cursor = None;
            state.drafts_error = None;
            state.drafts_seq = state.drafts_seq.wrapping_add(1);
            reset_compose_transient(state);
            state.imbox_unread = 0;
            sync_dock_badge(state);
            state.screener_seq = state.screener_seq.wrapping_add(1);
            bump_search_seq(state);
            state.login_in_flight = false;
            state.login_cancel = Arc::new(AtomicBool::new(false));
            state.opening_mail = false;
            state.startup_auth_failed = false;
            clear_preview(state);
            state.draft_attachments.clear();
            state.error = result.err();
        });
    });
}

/// Clears the disposable mail snapshot and downloaded pictures. Preferences and
/// local drafts stay.
pub fn clear_cache(state: &mut State) {
    if let Some(cache) = &state.cache {
        cache.clear_mail();
    }
    if let Some(images) = &state.images {
        images.clear_cache();
    }
    state.postings.clear();
    state.next_page = None;
    state.cursor = None;
    state.cursor_touched = false;
    clear_preview(state);
    show_toast(state, "Cache cleared".to_owned(), None);
    load_mail(state, false);
}

pub fn toggle_settings(state: &mut State) {
    state.show_help = false;
    state.show_palette = false;
    state.show_settings = !state.show_settings;
}

/// Switches the one global rendering setting: whether the "not looking right?"
/// question is asked per sender (on) or mail just opens once (off).
pub fn toggle_read_on_preview(state: &mut State) {
    state.read_on_preview = !state.read_on_preview;
    if let Some(cache) = &state.cache {
        cache.set_setting(
            "read_on_preview",
            if state.read_on_preview { "on" } else { "off" },
        );
    }
}

pub fn check_for_updates(state: &mut State, tx: &mut Tx) {
    if let Some(updater) = &state.updater {
        updater.check_for_updates();
    } else {
        let _ = tx.open_url("https://github.com/dantemoon1/hey-desktop/releases/latest");
    }
}

pub fn toggle_auto_check_updates(state: &mut State) {
    if let Some(updater) = &state.updater {
        updater.set_automatically_checks(!state.auto_check_updates);
        state.auto_check_updates = updater.automatically_checks();
    }
}

pub fn toggle_notify_imbox(state: &mut State) {
    state.notify_imbox = !state.notify_imbox;
    if let Some(cache) = &state.cache {
        cache.set_setting(
            "notify_imbox",
            if state.notify_imbox { "on" } else { "off" },
        );
    }
    if state.notify_imbox {
        let handle = state.handle.clone();
        notify::request_permission(move |permission| {
            handle.update(move |state, _| state.notify_permission = Some(permission));
        });
    }
}

pub fn toggle_dock_badge(state: &mut State) {
    state.dock_badge = !state.dock_badge;
    if let Some(cache) = &state.cache {
        cache.set_setting("dock_badge", if state.dock_badge { "on" } else { "off" });
    }
    sync_dock_badge(state);
}

pub fn refresh_imbox_unread(state: &mut State) {
    if state.mailbox == Mailbox::Imbox {
        state.imbox_unread = state
            .postings
            .iter()
            .filter(|posting| !posting.seen && posting.is_actionable())
            .count() as u32;
    } else if let Some(page) = state
        .cache
        .as_ref()
        .and_then(|cache| cache.page(Mailbox::Imbox))
    {
        state.imbox_unread = page
            .postings
            .iter()
            .filter(|posting| !posting.seen && posting.is_actionable())
            .count() as u32;
    }
}

pub fn sync_dock_badge(state: &State) {
    let count = notify::dock_badge_count(
        state.dock_badge,
        state.screen == Screen::Mail,
        state.imbox_unread,
        state.screener.pending,
    );
    if let Some(window) = &state.window {
        window
            .set_taskbar(rune::Taskbar::new().badge(count, notify::dock_badge_description(count)));
    }
}

pub fn toggle_render_ask_setting(state: &mut State) {
    let off = state
        .cache
        .as_ref()
        .and_then(|cache| cache.setting("render_ask"))
        .as_deref()
        == Some("off");
    if let Some(cache) = &state.cache {
        cache.set_setting("render_ask", if off { "on" } else { "off" });
    }
}

/// Forgets a sender's remembered rendering choice.
pub fn forget_sender(state: &mut State, email: &str) {
    if let Some(cache) = &state.cache {
        cache.remove_sender_render_mode(email);
    }
}

pub fn fetch_senders_and_contacts(state: &mut State) {
    preload_library_state(state);
    let account = state.account_seq;
    let cli = state.cli.clone();
    let h = state.handle.clone();
    std::thread::spawn(move || {
        let senders = cli.senders().unwrap_or_default();
        let contacts = cli.contacts().unwrap_or_default();
        let accounts = cli.accounts().unwrap_or_default();
        h.update(move |state, _| {
            if state.account_seq == account {
                state.senders = senders;
                state.contacts = contacts;
                state.accounts = accounts;
            }
        })
    });
}

pub fn active_account_label(accounts: &[MailAccount], account_label: Option<&str>) -> String {
    let active: Vec<&MailAccount> = accounts.iter().filter(|account| account.active).collect();
    if account_label == Some("all") || active.len() != 1 {
        return "All accounts".to_owned();
    }
    let name = active[0].name.trim();
    if !name.is_empty() {
        name.to_owned()
    } else {
        account_label.unwrap_or("All accounts").to_owned()
    }
}

pub fn switch_account(state: &mut State, target: String, display_name: String) {
    let cli = state.cli.clone();
    let handle = state.handle.clone();
    let account_seq = state.account_seq;
    std::thread::spawn(move || {
        let result = cli.use_account(&target).and_then(|()| cli.auth_status());
        handle.update(move |state, _| {
            if state.account_seq != account_seq {
                return;
            }
            match result {
                Ok(status) => {
                    state.account_seq = state.account_seq.wrapping_add(1);
                    state.account_label = Some(if target == "all" {
                        status.mail_account.clone().unwrap_or(display_name.clone())
                    } else {
                        display_name.clone()
                    });
                    let label = state.account_label.clone();
                    remember_session(state, &status.scope(), label.as_deref());
                    for account in &mut state.accounts {
                        account.active = target == "all" || account.id == target;
                    }
                    stop_watch(state);
                    state.postings.clear();
                    state.next_page = None;
                    state.cursor = None;
                    state.cursor_touched = false;
                    state.selected_ids.clear();
                    state.screener = Screener::new();
                    state.search = SearchState::new();
                    state.drafts_open = false;
                    state.library = LibraryState::new();
                    state.bundle = None;
                    state.label_prompt = None;
                    state.clip_prompt = None;
                    state.server_drafts.clear();
                    state.local_drafts.clear();
                    state.thread.clear();
                    state.thread_open = false;
                    state.senders.clear();
                    state.contacts.clear();
                    state.imbox_unread = 0;
                    clear_preview(state);
                    state.screen = Screen::Mail;
                    load_mail(state, false);
                    start_watch(state);
                    fetch_senders_and_contacts(state);
                    refresh_drafts(state);
                    sync_dock_badge(state);
                    show_toast(state, format!("Switched to {display_name}"), None);
                }
                Err(error) => state.error = Some(error),
            }
        });
    });
}

pub fn cycle_account(state: &mut State) {
    if state.accounts.len() <= 1 {
        show_toast(state, "Only one linked account".to_owned(), None);
        return;
    }
    let current_all = state.account_label.as_deref() == Some("all")
        || state
            .accounts
            .iter()
            .filter(|account| account.active)
            .count()
            != 1;
    let active_index = state.accounts.iter().position(|account| account.active);
    let (target, name) = if current_all {
        let account = &state.accounts[0];
        (account.id.to_string(), account.name.clone())
    } else if let Some(index) = active_index {
        if index + 1 < state.accounts.len() {
            let account = &state.accounts[index + 1];
            (account.id.to_string(), account.name.clone())
        } else {
            ("all".to_owned(), "all accounts".to_owned())
        }
    } else {
        ("all".to_owned(), "all accounts".to_owned())
    };
    switch_account(state, target, name);
}

/// Shows a transient message. A newer toast replaces the old one, and the
/// timer only clears the toast it belongs to.
pub fn show_toast(state: &mut State, message: String, action: Option<ToastAction>) {
    state.toast_seq = state.toast_seq.wrapping_add(1);
    let id = state.toast_seq;
    state.toast = Some(Toast {
        id,
        message,
        action,
    });
    let handle = state.handle.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(6));
        handle.update(move |state, _| {
            if state.toast.as_ref().is_some_and(|toast| toast.id == id) {
                state.toast = None;
            }
        });
    });
}

pub fn dismiss_toast(state: &mut State) {
    state.toast = None;
}

pub fn run_toast_action(state: &mut State, tx: &mut Tx) {
    let Some(toast) = state.toast.take() else {
        return;
    };
    match toast.action {
        Some(ToastAction::UndoPosting {
            posting_ids,
            action,
            ..
        }) => execute_posting_actions(state, posting_ids, action, false),
        Some(ToastAction::RevealPath(path)) => {
            let _ = tx.reveal_path(&path);
        }
        None => {}
    }
}

#[cfg(test)]
mod tests;
