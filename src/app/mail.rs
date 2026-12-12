use super::*;

/// Stops following HEY, killing the child the watch runs as.
pub fn stop_watch(state: &mut State) {
    state.watcher = None;
    state.live_connected = false;
}

/// Starts following the mailboxes, if the app is signed in and not already
/// following. Every change lands on the UI thread through the handle.
pub fn start_watch(state: &mut State) {
    if state.watcher.is_some() {
        return;
    }
    // Optimistic until the supervisor reports a failure; the first ready then
    // does not duplicate startup's own load.
    state.live_connected = true;
    let account_seq = state.account_seq;
    let handle = state.handle.clone();
    let deliver = move |change| {
        handle.update(move |state, tx| {
            if state.account_seq == account_seq {
                apply_change(state, tx, change);
            }
        });
    };
    // The background agent already follows HEY; the app reads its feed rather
    // than opening a second one, and follows HEY itself when there is no agent.
    state.watcher = Some(match &state.scope {
        Some(scope) if agent::enabled(state.cache.as_ref()) => {
            watch::Watcher::start_through_agent(&state.cli, scope.clone(), deliver)
        }
        _ => watch::Watcher::start(&state.cli, deliver),
    });
}

/// Puts one change from the feed where it belongs: the list when it is the box on
/// screen, the cache always, and the open thread when the change is in it.
pub fn apply_change(state: &mut State, tx: &mut Tx, change: watch::Change) {
    match change {
        watch::Change::Ready => {
            // The first ready follows startup's own load. Later ones mean the
            // feed reconnected, so reconcile whatever happened while it was away.
            let reconnected = !state.live_connected;
            state.live_connected = true;
            if reconnected {
                load_mail(state, false);
                if let Some(topic_id) = state.selected {
                    refresh_open_thread(state, Some(topic_id));
                }
                if state.screener.open {
                    load_screener(state);
                }
            }
        }
        watch::Change::Disconnected => {
            state.live_connected = false;
        }
        watch::Change::Resync(mailbox) => {
            // The feed skipped ahead: re-read the box on screen, once.
            if mailbox.is_none_or(|mailbox| mailbox == state.mailbox) {
                refetch_open_box(state);
            }
        }
        watch::Change::Arrived {
            mailbox,
            posting,
            is_new,
        } => {
            let should_notify = notify::should_notify_arrival(
                state.notify_imbox,
                notify::app_focused(),
                mailbox,
                &posting,
                is_new,
            );
            show_posting(state, mailbox, posting.clone(), true);
            if should_notify {
                notify::post_mail(&posting);
            }
            if mailbox == Mailbox::Imbox {
                refresh_imbox_unread(state);
                sync_dock_badge(state);
            }
        }
        watch::Change::Touched {
            mailbox, posting, ..
        } => {
            if posting.seen || posting.muted {
                notify::clear_mail(posting.id);
            }
            show_posting(state, mailbox, posting, false);
            if mailbox == Mailbox::Imbox {
                refresh_imbox_unread(state);
                sync_dock_badge(state);
            }
        }
        watch::Change::Gone {
            mailbox,
            posting_id,
        } => {
            notify::clear_mail(posting_id);
            if let Some(cache) = &state.cache {
                cache.drop_posting(mailbox, posting_id);
            }
            if mailbox == state.mailbox {
                forget_posting(state, tx, posting_id);
            }
            if mailbox == Mailbox::Imbox {
                refresh_imbox_unread(state);
                sync_dock_badge(state);
            }
        }
    }
}

pub fn refresh_anchor(
    postings: &[Posting],
    cursor: Option<usize>,
    cursor_touched: bool,
    thread_open: bool,
    has_selection: bool,
) -> Option<i64> {
    if thread_open || has_selection {
        return cursor.and_then(|i| postings.get(i)).map(|p| p.id);
    }
    if !cursor_touched || cursor.is_none_or(|i| i == 0) {
        return None;
    }
    cursor.and_then(|i| postings.get(i)).map(|p| p.id)
}

pub fn arrival_anchor(
    postings: &[Posting],
    cursor: Option<usize>,
    cursor_touched: bool,
    thread_open: bool,
    has_selection: bool,
) -> Option<i64> {
    if !cursor_touched && !thread_open && !has_selection && cursor.is_none_or(|i| i == 0) {
        return None;
    }
    cursor.and_then(|i| postings.get(i)).map(|p| p.id)
}

/// Shows a posting the feed carried, if it belongs to the box on screen, and keeps
/// the reader where they were: the highlighted row stays highlighted even as rows
/// arrive above it. An `added` event inserts (or updates) the posting; an
/// `updated` event only touches a row the snapshot already holds, so an old
/// posting updated elsewhere cannot jump to the top.
pub fn show_posting(state: &mut State, mailbox: Mailbox, posting: Posting, arrived: bool) {
    if let Some(cache) = &state.cache {
        if arrived {
            cache.put_posting(mailbox, &posting);
        } else {
            cache.touch_posting(mailbox, &posting);
        }
    }
    refresh_open_thread(state, posting.topic_id);
    if mailbox != state.mailbox {
        return;
    }

    let anchored = if arrived {
        arrival_anchor(
            &state.postings,
            state.cursor,
            state.cursor_touched,
            state.thread_open,
            !state.selected_ids.is_empty(),
        )
    } else {
        cursor_posting(state)
    };
    let previous = cursor_posting(state);
    state.cursor = if arrived {
        place_posting(&mut state.postings, posting, anchored)
            .or_else(|| (!state.postings.is_empty()).then_some(0))
    } else {
        update_posting_in_place(&mut state.postings, posting, anchored)
    };
    if arrived && !state.thread_open && cursor_posting(state) != previous {
        preview_cursor(state, false);
    }
}

/// Puts a new posting into a box's list — in place when the box already holds it,
/// on top when mail has just arrived — and answers where the cursor must go to
/// stay on the posting it was on.
pub fn place_posting(
    postings: &mut Vec<Posting>,
    posting: Posting,
    anchored: Option<i64>,
) -> Option<usize> {
    match postings.iter().position(|here| here.id == posting.id) {
        Some(index) => postings[index] = posting,
        None => postings.insert(0, posting),
    }
    anchored.and_then(|posting_id| postings.iter().position(|posting| posting.id == posting_id))
}

/// Updates a posting the list already holds, never inserting it. Used for
/// `updated` events and catch-up replays of old mail.
pub fn update_posting_in_place(
    postings: &mut [Posting],
    posting: Posting,
    anchored: Option<i64>,
) -> Option<usize> {
    if let Some(index) = postings.iter().position(|here| here.id == posting.id) {
        postings[index] = posting;
    }
    anchored.and_then(|posting_id| postings.iter().position(|posting| posting.id == posting_id))
}

/// Drops a posting the feed says left this box, and moves the cursor on when it was
/// the row under it.
pub fn forget_posting(state: &mut State, tx: &mut Tx, posting_id: i64) {
    let Some(index) = state.postings.iter().position(|p| p.id == posting_id) else {
        return;
    };
    let anchored = cursor_posting(state);
    state.postings.remove(index);
    if anchored == Some(posting_id) {
        let next = index.min(state.postings.len().saturating_sub(1));
        state.cursor = (!state.postings.is_empty()).then_some(next);
        preview_cursor(state, false);
        tx.instant();
    } else {
        reanchor(state, anchored);
    }
}

pub fn cursor_posting(state: &State) -> Option<i64> {
    state
        .cursor
        .and_then(|index| state.postings.get(index))
        .map(|posting| posting.id)
}

/// Puts the cursor back on the row it was on, wherever that row moved to.
pub fn reanchor(state: &mut State, posting_id: Option<i64>) {
    let Some(posting_id) = posting_id else {
        return;
    };
    if let Some(index) = state.postings.iter().position(|p| p.id == posting_id) {
        state.cursor = Some(index);
    }
}

/// Reads the box on screen again, keeping the highlighted row if the box still
/// holds it.
pub fn refetch_open_box(state: &mut State) {
    load_mail(state, false);
}

/// Re-reads the open thread after a change in it, without taking the reader's place:
/// the thread is only redrawn when its entries actually changed, and the scroll
/// offset stays where it was.
pub fn refresh_open_thread(state: &mut State, topic_id: Option<i64>) {
    let Some(topic_id) = topic_id else {
        return;
    };
    if state.selected != Some(topic_id) || state.loading_thread {
        return;
    }
    let current = state.thread.clone();
    let seq = state.preview_seq.fetch_add(1, Ordering::SeqCst) + 1;
    let cli = state.cli.clone();
    let handle = state.handle.clone();
    let guard = state.preview_seq.clone();
    std::thread::spawn(move || {
        let result = cli.thread(topic_id).map(|entries| {
            let pictures = cli
                .thread_html(topic_id)
                .map(|html| images::proxy_images_in(&html))
                .unwrap_or_default();
            (entries, pictures)
        });
        handle.update(move |state, _| {
            if guard.load(Ordering::SeqCst) != seq || state.selected != Some(topic_id) {
                return;
            }
            let Ok((entries, pictures)) = result else {
                return;
            };
            if entries == current {
                return;
            }
            state.pictures = pictures;
            fetch_pictures(state, &entries);
            if let Some(cache) = &state.cache {
                cache.store_thread(topic_id, &entries, &state.pictures);
            }
            state.thread = entries;
            state.selected_subject = subject_of(state, topic_id);
            state.thread_error = None;
            if state.rich_view == Some(topic_id) {
                state.rich_stale = true;
            }
        });
    });
}

pub fn switch_mailbox(state: &mut State, mailbox: Mailbox) {
    state.library.open = false;
    state.library.drill = None;
    state.bundle = None;
    state.selected_ids.clear();
    state.drafts_open = false;
    dismiss_search(state);
    // Switching mailboxes always returns to the inbox list view.
    let was_screener = state.screener.open;
    let was_open = state.thread_open;
    state.screener.open = false;
    state.thread_open = false;
    if was_open {
        close_rich(state);
        state.read_seq = state.read_seq.wrapping_add(1);
    }
    if state.mailbox == mailbox && !state.postings.is_empty() {
        if was_screener {
            preview_cursor(state, false);
        }
        return;
    }
    state.mailbox = mailbox;
    state.postings.clear();
    state.next_page = None;
    state.cursor = None;
    state.cursor_touched = false;
    state.loading_more = false;
    clear_preview(state);
    load_mail(state, false);
}

/// Refetches whatever is on screen, ignoring what the cache holds.
pub(crate) fn refresh(state: &mut State) {
    if state.search.open {
        if state.thread_open
            && let Some(topic_id) = state.selected
        {
            preview_thread(state, topic_id, true);
        }
        run_search(state, false);
    } else if state.drafts_open {
        refresh_drafts(state);
    } else if state.screener.open {
        load_screener(state);
    } else {
        load_mail(state, true);
    }
}

const MIN_INITIAL_POSTINGS: usize = 30;
const MAX_INITIAL_PAGES: usize = 4;

pub fn should_fill_more_initial(
    postings_len: usize,
    has_next_page: bool,
    pages_fetched: usize,
) -> bool {
    postings_len < MIN_INITIAL_POSTINGS && has_next_page && pages_fetched < MAX_INITIAL_PAGES
}

pub fn collect_initial_pages<F>(mut fetch_page: F) -> Result<BoxPage, String>
where
    F: FnMut(Option<&str>) -> Result<BoxPage, String>,
{
    let first = fetch_page(None)?;
    let mut seen = std::collections::HashSet::new();
    let mut postings = Vec::new();
    for posting in first.postings {
        if seen.insert(posting.id) {
            postings.push(posting);
        }
    }
    let mut next_page = first.next_page;
    let mut pages_fetched = 1;

    while should_fill_more_initial(postings.len(), next_page.is_some(), pages_fetched) {
        let Some(cursor) = next_page.clone() else {
            break;
        };
        let Ok(page) = fetch_page(Some(&cursor)) else {
            break;
        };
        for posting in page.postings {
            if seen.insert(posting.id) {
                postings.push(posting);
            }
        }
        next_page = page.next_page;
        pages_fetched += 1;
    }

    Ok(BoxPage {
        postings,
        next_page,
    })
}

pub fn fetch_initial_box_page(cli: &HeyCli, mailbox: Mailbox) -> Result<BoxPage, String> {
    collect_initial_pages(|page| cli.box_page(mailbox, page))
}

pub fn load_mail(state: &mut State, reload_preview: bool) {
    state.mail_seq = state.mail_seq.wrapping_add(1);
    let seq = state.mail_seq;
    state.loading_mail = true;
    state.loading_more = false;
    state.error = None;

    let cli = state.cli.clone();
    let handle = state.handle.clone();
    let cache = state.cache.clone();
    let mailbox = state.mailbox;
    std::thread::spawn(move || {
        // Whatever was stored paints first, so the box shows up before the CLI
        // answers, and still shows up when it cannot.
        if let Some(stored) = cache.as_ref().and_then(|cache| cache.page(mailbox)) {
            let update = handle.clone();
            update.update(move |state, _| {
                if state.mail_seq != seq || state.mailbox != mailbox || !state.postings.is_empty() {
                    return;
                }
                let anchor = cursor_posting(state);
                apply_page(state, stored, false, anchor);
                if state.opening_mail {
                    state.opening_mail = false;
                    state.screen = Screen::Mail;
                }
            });
        }

        let result = fetch_initial_box_page(&cli, mailbox);
        handle.update(move |state, tx| {
            if state.mail_seq != seq || state.mailbox != mailbox {
                return;
            }
            finish_load(state, tx, mailbox, result, reload_preview);
        });
    });
}

/// Puts a freshly fetched first page on screen and into the cache, or says why
/// there is none.
pub fn finish_load(
    state: &mut State,
    tx: &mut Tx,
    mailbox: Mailbox,
    result: Result<BoxPage, String>,
    reload_preview: bool,
) {
    state.loading_mail = false;
    match result {
        Ok(fetched) => {
            // A fresh page is on screen: the one startup stored is out of date,
            // even when the fresh one is empty.
            state.stored_first = None;
            let anchor = refresh_anchor(
                &state.postings,
                state.cursor,
                state.cursor_touched,
                state.thread_open,
                !state.selected_ids.is_empty(),
            );
            // A successful refresh replaces the snapshot. Keeping old page
            // boundaries would mix them with a new first page and could
            // resurrect rows deleted while the app was away.
            if let Some(cache) = &state.cache {
                cache.store_snapshot(mailbox, &fetched.postings, fetched.next_page.as_deref());
            }
            apply_page(state, fetched, reload_preview, anchor);
            if anchor.is_none() && !state.thread_open && !state.postings.is_empty() {
                tx.scroll_to_instant("posting-scroll", 0.0, 0.0);
            }
        }
        Err(error) => state.error = Some(error),
    }
    if state.opening_mail {
        state.opening_mail = false;
        state.screen = Screen::Mail;
    }
}

pub fn apply_page(state: &mut State, page: BoxPage, reload_preview: bool, anchor: Option<i64>) {
    let fallback = if anchor.is_some() { state.cursor } else { None };
    state.cursor = cursor_for_page(&page.postings, anchor, fallback);
    state.postings = page.postings;
    state.next_page = page.next_page;
    preview_cursor(state, reload_preview);
    refresh_imbox_unread(state);
    sync_dock_badge(state);
}

/// Where the cursor belongs after a page replacement: on the same posting when
/// it survived, otherwise at the same clamped index.
pub fn cursor_for_page(
    postings: &[Posting],
    anchor: Option<i64>,
    current: Option<usize>,
) -> Option<usize> {
    if let Some(index) =
        anchor.and_then(|posting_id| postings.iter().position(|posting| posting.id == posting_id))
    {
        return Some(index);
    }
    if postings.is_empty() {
        return None;
    }
    Some(current.unwrap_or(0).min(postings.len() - 1))
}

pub fn load_more(state: &mut State) {
    if state.loading_more || state.loading_mail {
        return;
    }
    let Some(page) = state.next_page.clone() else {
        return;
    };
    let seq = state.mail_seq;
    state.loading_more = true;
    state.error = None;

    let cli = state.cli.clone();
    let handle = state.handle.clone();
    let cache = state.cache.clone();
    let mailbox = state.mailbox;
    std::thread::spawn(move || {
        let result = cli.box_page(mailbox, Some(&page));
        handle.update(move |state, _| {
            if state.mail_seq != seq || state.mailbox != mailbox {
                return;
            }
            state.loading_more = false;
            match result {
                Ok(next) => {
                    if let Some(cache) = cache.as_ref() {
                        cache.append_page(mailbox, &next);
                    }
                    let mut seen: std::collections::HashSet<i64> =
                        state.postings.iter().map(|posting| posting.id).collect();
                    for posting in next.postings {
                        if seen.insert(posting.id) {
                            state.postings.push(posting);
                        }
                    }
                    state.next_page = next.next_page;
                }
                Err(error) => state.error = Some(error),
            }
        });
    });
}

/// Loads the thread of the highlighted posting. When the focused reader is open,
/// this displays it immediately (and opens rich view if remembered for the
/// sender); while browsing the inbox list, it pre-fetches quietly so pressing
/// Enter opens instantaneously.
pub fn preview_cursor(state: &mut State, reload: bool) {
    if state.screener.open {
        return;
    }
    match previewable(&state.postings, state.cursor).and_then(|posting| posting.topic_id) {
        Some(topic_id) => {
            if state.rich_view.is_some_and(|shown| shown != topic_id) {
                close_rich(state);
            }
            preview_thread(state, topic_id, reload);
            // Only open the native webview while a thread is actually open on screen.
            if state.thread_open
                && state.rich_view != Some(topic_id)
                && let Some((_, email)) = thread_sender(state, topic_id)
                && state
                    .cache
                    .as_ref()
                    .and_then(|cache| cache.sender_render_mode(&email))
                    .as_deref()
                    == Some("rich")
            {
                let _ = open_rich(state, topic_id);
            }
        }
        None => clear_preview(state),
    }
}

/// Opens the focused full-canvas thread reader for the highlighted posting.
pub fn open_cursor_thread(state: &mut State) -> bool {
    if state.search.open {
        let Some(index) = state.search.cursor else {
            return false;
        };
        let Some(result) = state.search.results.get(index) else {
            return false;
        };
        let topic_id = result.topic_id();
        let sender_email = result.sender_email();
        open_search_topic(state, topic_id, sender_email);
        return true;
    }
    if state.screener.open {
        return false;
    }
    state.cursor_touched = true;
    if let Some(posting) = state.cursor.and_then(|index| state.postings.get(index))
        && posting.is_bundle()
    {
        let id = posting.id;
        let name = if posting.sender().trim().is_empty() {
            posting.name.clone()
        } else {
            posting.sender()
        };
        open_bundle(state, id, name);
        return true;
    }
    if previewable(&state.postings, state.cursor).is_none() {
        return false;
    }
    state.thread_open = true;
    state.selected_ids.clear();
    preview_cursor(state, false);
    true
}

/// Clicks a posting row to open its thread in the focused reader.
pub(crate) fn open_thread_at(state: &mut State, tx: &mut Tx, index: usize) {
    let Some(posting) = state.postings.get(index) else {
        return;
    };
    let actionable = posting.topic_id.is_some() && posting.is_actionable();
    let is_bundle = posting.is_bundle();
    let bundle_name = if posting.sender().trim().is_empty() {
        posting.name.clone()
    } else {
        posting.sender()
    };
    let posting_id = posting.id;
    state.cursor_touched = true;
    state.cursor = Some(index);
    tx.blur();
    tx.scroll_into_view_in("posting-scroll", format!("posting-{posting_id}"));
    tx.instant();
    if index + 5 >= state.postings.len() {
        load_more(state);
    }
    if is_bundle {
        open_bundle(state, posting_id, bundle_name);
        return;
    }
    if actionable {
        state.thread_open = true;
    }
    preview_cursor(state, false);
}

/// Closes the focused thread reader and returns to the inbox list on the exact row.
pub fn close_thread(state: &mut State) -> bool {
    if !state.thread_open {
        return false;
    }
    state.thread_open = false;
    close_rich(state);
    state.read_seq = state.read_seq.wrapping_add(1);
    true
}

/// Steps to the previous or next thread while staying inside the focused reader.
pub fn step_thread(state: &mut State, tx: &mut Tx, delta: i32) -> bool {
    if !state.thread_open {
        return false;
    }
    if state.search.open {
        let Some(next) = clamped_cursor(state.search.cursor, state.search.results.len(), delta)
        else {
            return false;
        };
        if state.search.cursor == Some(next) {
            return false;
        }
        open_search_thread_at(state, tx, next);
        return true;
    }
    let Some(next) = clamped_cursor(state.cursor, state.postings.len(), delta) else {
        return false;
    };
    if state.cursor == Some(next) {
        return false;
    }
    set_cursor(state, tx, next);
    if previewable(&state.postings, state.cursor).is_none() {
        close_thread(state);
    }
    true
}

/// The posting the cursor is on, when its thread can be shown.
pub fn previewable(postings: &[Posting], cursor: Option<usize>) -> Option<&Posting> {
    let posting = postings.get(cursor?)?;
    (posting.topic_id.is_some() && posting.is_actionable()).then_some(posting)
}

pub fn clear_preview(state: &mut State) {
    close_rich(state);
    state.thread_open = false;
    state.preview_seq.fetch_add(1, Ordering::SeqCst);
    state.read_seq = state.read_seq.wrapping_add(1);
    state.selected = None;
    state.selected_subject = None;
    state.expand_trimmed = false;
    state.thread.clear();
    state.thread_attachments.clear();
    state.thread_attachments_topic = None;
    state.saving_attachment = None;
    state.attachment_seq = state.attachment_seq.wrapping_add(1);
    state.thread_error = None;
    state.loading_thread = false;
    state.thread_scroll = 0.0;
}

pub fn fetch_attachments(state: &mut State, topic_id: i64, reload: bool) {
    if !state.thread_open || (!reload && state.thread_attachments_topic == Some(topic_id)) {
        return;
    }
    if state.thread_attachments_topic != Some(topic_id) {
        state.thread_attachments.clear();
    }
    state.thread_attachments_topic = Some(topic_id);
    state.attachment_seq = state.attachment_seq.wrapping_add(1);
    let seq = state.attachment_seq;
    let account_seq = state.account_seq;
    let cli = state.cli.clone();
    let handle = state.handle.clone();
    std::thread::spawn(move || {
        let result = cli.attachments(topic_id);
        handle.update(move |state, _| {
            if state.attachment_seq != seq
                || state.account_seq != account_seq
                || state.selected != Some(topic_id)
            {
                return;
            }
            if let Ok(list) = result {
                state.thread_attachments = list;
            }
        });
    });
}

pub fn attachments_dir() -> Option<PathBuf> {
    if let Ok(path) = std::env::var("HEY_DESKTOP_CACHE") {
        return PathBuf::from(path).parent().map(|p| p.join("attachments"));
    }
    let home = PathBuf::from(std::env::var("HOME").ok()?);
    #[cfg(target_os = "macos")]
    let path = home
        .join("Library")
        .join("Application Support")
        .join("HEY Desktop");
    #[cfg(not(target_os = "macos"))]
    let path = std::env::var("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| home.join(".local").join("share"))
        .join("hey-desktop");
    Some(path.join("attachments"))
}

pub fn attachment_preview_path(topic_id: i64, attachment: &Attachment) -> Option<PathBuf> {
    let id: String = attachment
        .id
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
                ch
            } else {
                '_'
            }
        })
        .collect();
    Some(
        attachments_dir()?
            .join(topic_id.to_string())
            .join(format!("{id}_{}", attachment.safe_filename())),
    )
}

pub fn create_private_dir(path: &std::path::Path) -> Result<(), String> {
    std::fs::create_dir_all(path)
        .map_err(|error| format!("Could not create attachment folder: {error}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700));
    }
    Ok(())
}

pub fn open_attachment(state: &mut State, attachment: Attachment) {
    if state.saving_attachment.is_some() {
        return;
    }
    let Some(dest) = attachment_preview_path(state.selected.unwrap_or(0), &attachment) else {
        return;
    };
    state.saving_attachment = Some(attachment.id.clone());
    let cli = state.cli.clone();
    let handle = state.handle.clone();
    let account_seq = state.account_seq;
    std::thread::spawn(move || {
        let result = create_private_dir(dest.parent().unwrap_or(std::path::Path::new(".")))
            .and_then(|_| cli.save_attachment(&attachment.id, &dest));
        handle.update(move |state, tx| {
            state.saving_attachment = None;
            if state.account_seq != account_seq {
                return;
            }
            if let Err(error) = result {
                state.error = Some(error);
            } else {
                let _ = tx.open_path(&dest);
            }
        });
    });
}

pub fn save_attachment_as(state: &mut State, tx: &mut Tx, attachment: Attachment) {
    if state.saving_attachment.is_some() {
        return;
    }
    let options = rune::FileDialogOptions {
        title: "Save Attachment".to_owned(),
        file_name: Some(attachment.safe_filename()),
        ..Default::default()
    };
    tx.save_file(options, move |state: &mut State, result, _| {
        let dest = match result {
            Ok(Some(dest)) => dest,
            Ok(None) => return,
            Err(error) => {
                state.error = Some(error.to_string());
                return;
            }
        };
        state.saving_attachment = Some(attachment.id.clone());
        let cli = state.cli.clone();
        let handle = state.handle.clone();
        let name = attachment.display_name().to_owned();
        std::thread::spawn(move || {
            let result = cli.save_attachment(&attachment.id, &dest);
            handle.update(move |state, _| {
                state.saving_attachment = None;
                match result {
                    Ok(()) => show_toast(
                        state,
                        format!("Saved {name}"),
                        Some(ToastAction::RevealPath(dest)),
                    ),
                    Err(error) => state.error = Some(error),
                }
            });
        });
    });
}

/// Loads a thread, replacing whatever the preview showed. `reload` fetches again
/// when the thread on screen is already the requested one. A cached thread paints
/// first and is then revalidated in the background.
pub fn preview_thread(state: &mut State, topic_id: i64, reload: bool) {
    fetch_attachments(state, topic_id, reload);
    let showing = state.selected == Some(topic_id)
        && state.thread_error.is_none()
        && (state.loading_thread || !state.thread.is_empty());
    if showing && !reload {
        schedule_mark_read(state, topic_id);
        return;
    }

    let changing = state.selected != Some(topic_id);
    state.read_seq = state.read_seq.wrapping_add(1);

    if !reload
        && let Some((entries, pictures)) = state
            .cache
            .as_ref()
            .and_then(|cache| cache.thread(topic_id))
    {
        let seq = state.preview_seq.fetch_add(1, Ordering::SeqCst) + 1;
        state.selected = Some(topic_id);
        state.selected_subject = subject_of(state, topic_id);
        state.pictures = pictures;
        fetch_pictures(state, &entries);
        state.thread = entries;
        state.thread_error = None;
        state.loading_thread = false;
        state.thread_scroll = 0.0;
        schedule_mark_read(state, topic_id);
        // Paint the cache, then check for replies that arrived while the app was
        // not watching. Failure keeps the cached copy on screen.
        spawn_thread_fetch(state, topic_id, seq);
        return;
    }

    let seq = state.preview_seq.fetch_add(1, Ordering::SeqCst) + 1;
    state.selected = Some(topic_id);
    state.selected_subject = subject_of(state, topic_id);
    if changing {
        state.thread.clear();
        state.thread_scroll = 0.0;
        state.expand_trimmed = false;
    }
    state.thread_error = None;
    state.loading_thread = true;
    spawn_thread_fetch(state, topic_id, seq);
}

/// Fetches a thread off the UI thread and applies it if it is still the selected
/// one. Used both for a cold load and for revalidating a cached thread.
pub fn spawn_thread_fetch(state: &mut State, topic_id: i64, seq: u64) {
    let cli = state.cli.clone();
    let handle = state.handle.clone();
    let guard = state.preview_seq.clone();
    let delay = if state.thread_open {
        Duration::ZERO
    } else {
        PREVIEW_DELAY
    };
    std::thread::spawn(move || {
        // A cursor passing through a row in the list debounces before fetching;
        // opening a thread fetches immediately.
        if !delay.is_zero() {
            std::thread::sleep(delay);
        }
        if guard.load(Ordering::SeqCst) != seq {
            return;
        }
        let result = cli.thread(topic_id).map(|entries| {
            // The HTML still holds the address of every picture the conversion
            // turned into a link, so it is read even when the body came from the CLI.
            let pictures = cli
                .thread_html(topic_id)
                .map(|html| images::proxy_images_in(&html))
                .unwrap_or_default();
            (entries, pictures)
        });
        let current = guard.clone();
        handle.update(move |state, _| {
            if current.load(Ordering::SeqCst) != seq || state.selected != Some(topic_id) {
                return;
            }
            state.loading_thread = false;
            match result {
                Ok((entries, pictures)) => {
                    let changed = entries != state.thread || pictures != state.pictures;
                    if !changed {
                        schedule_mark_read(state, topic_id);
                        return;
                    }
                    if let Some(cache) = state.cache.as_ref() {
                        cache.store_thread(topic_id, &entries, &pictures);
                    }
                    state.pictures = pictures;
                    fetch_pictures(state, &entries);
                    state.thread = entries;
                    state.thread_error = None;
                    schedule_mark_read(state, topic_id);
                    if state.rich_view == Some(topic_id) {
                        state.rich_stale = true;
                    }
                }
                Err(error) => state.thread_error = Some(error),
            }
        });
    });
}

pub fn subject_of(state: &State, topic_id: i64) -> Option<String> {
    if state.search.open
        && let Some(result) = state
            .search
            .results
            .iter()
            .find(|result| result.topic_id() == topic_id)
    {
        return Some(result.subject.clone());
    }
    state
        .postings
        .iter()
        .find(|posting| posting.topic_id == Some(topic_id))
        .map(|posting| posting.name.clone())
}

/// The web address of a thread, from its posting when HEY named one.
pub fn thread_url(state: &State, topic_id: i64) -> Option<String> {
    if state.search.open
        && let Some(result) = state
            .search
            .results
            .iter()
            .find(|result| result.topic_id() == topic_id)
        && let Some(url) = result.app_url()
    {
        return Some(url);
    }
    state
        .postings
        .iter()
        .find(|posting| posting.topic_id == Some(topic_id))
        .and_then(|posting| posting.app_url.clone())
        .or_else(|| Some(format!("https://app.hey.com/topics/{topic_id}")))
}

/// Who sent a thread — its display name and address — for the per-sender choice.
pub fn thread_sender(state: &State, topic_id: i64) -> Option<(String, String)> {
    if state.search.open
        && let Some(result) = state
            .search
            .results
            .iter()
            .find(|result| result.topic_id() == topic_id)
        && let Some(email) = result.sender_email()
    {
        return Some((result.sender(), email));
    }
    if let Some(posting) = state
        .postings
        .iter()
        .find(|posting| posting.topic_id == Some(topic_id))
        && let Some(email) = posting.sender_email()
    {
        return Some((posting.sender(), email));
    }
    state
        .thread
        .first()
        .and_then(|entry| entry.sender_email().map(|email| (entry.sender(), email)))
}

impl State {
    /// Who sent the open thread, if anyone.
    pub fn open_thread_sender(&self) -> Option<(String, String)> {
        thread_sender(self, self.selected?)
    }

    /// The remembered rendering choice for whoever sent the open thread.
    pub fn open_thread_render_mode(&self) -> Option<String> {
        let (_, email) = self.open_thread_sender()?;
        self.cache
            .as_ref()
            .and_then(|cache| cache.sender_render_mode(&email))
    }
}

/// `o`: this message does not look right — render it in the attached webview
/// instead. A sender already remembered as "rich" renders straight away; otherwise
/// the choice is asked once, unless asking is switched off in settings.
pub fn ask_render(state: &mut State, _tx: &mut Tx) -> bool {
    let Some(topic_id) = state.selected else {
        return false;
    };
    if state.thread_open && state.rich_view == Some(topic_id) {
        close_rich(state);
        return true;
    }
    state.thread_open = true;
    let Some(url) = thread_url(state, topic_id) else {
        return false;
    };
    let Some((sender_name, sender_email)) = thread_sender(state, topic_id) else {
        return false;
    };

    let remembered = state
        .cache
        .as_ref()
        .and_then(|cache| cache.sender_render_mode(&sender_email));
    let ask = state
        .cache
        .as_ref()
        .and_then(|cache| cache.setting("render_ask"))
        .as_deref()
        != Some("off");
    if remembered.as_deref() == Some("rich") || !ask {
        if !open_rich(state, topic_id) {
            let _ = _tx.open_url(&url);
        }
        return true;
    }
    state.render_ask = Some(RenderAsk {
        app_url: url,
        sender_name,
        sender_email,
    });
    true
}

pub fn close_render_ask(state: &mut State) {
    state.render_ask = None;
}

/// Answers the question: render the thread in the webview, remembering the sender
/// when the answer was "always". With no webview attached (not macOS, or headless)
/// the thread opens in HEY on the web instead.
pub fn open_render(state: &mut State, tx: &mut Tx, always: bool) -> bool {
    let Some(ask) = state.render_ask.take() else {
        return false;
    };
    if always && let Some(cache) = &state.cache {
        cache.set_sender_render_mode(&ask.sender_email, "rich");
    }
    let Some(topic_id) = state.selected else {
        return false;
    };
    state.thread_open = true;
    if !open_rich(state, topic_id) {
        let _ = tx.open_url(&ask.app_url);
    }
    true
}

/// Renders a thread in the attached webview, creating the webview on first use.
/// The HTML is fetched and sanitized beside the UI; the webview stays hidden until
/// the new document is ready, so a previous thread never appears under a new
/// subject.
pub fn open_rich(state: &mut State, topic_id: i64) -> bool {
    if state.rich_view == Some(topic_id) && !state.rich_loading {
        return true;
    }
    if state.rich.is_none() {
        let Some(window) = state.window.clone() else {
            state.rich_error = Some("no window handle".to_owned());
            return false;
        };
        let handle = state.handle.clone();
        let open_link = Arc::new(move |url: String| {
            let handle = handle.clone();
            handle.update(move |_, tx| {
                let _ = tx.open_url(&url);
            });
        });
        let on_focus = Arc::new(|| {});
        match rich::Rich::attach(&window, open_link, on_focus) {
            Ok(rich) => state.rich = Some(rich),
            Err(error) => {
                eprintln!("rich: could not attach the webview: {error}");
                state.rich_error = Some(error);
                return false;
            }
        }
    }

    state.rich_view = Some(topic_id);
    state.rich_error = None;
    load_rich_content(state, topic_id);
    true
}

/// Wraps sanitized message HTML in the quiet paper sheet the rich webview shows.
pub fn build_rich_html(body: &str) -> String {
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\">\
         <meta http-equiv=\"Content-Security-Policy\" content=\"\
         default-src 'none'; img-src https://gopher.hey.com; \
         style-src 'unsafe-inline'; script-src 'none'; \
         frame-src 'none'; child-src 'none'; form-action 'none'; \
         base-uri 'none'\">\
         <style>\
         html{{background:#fcfcfc;color:#18181b;}}\
         body{{margin:0;padding:28px 32px 44px;color:#18181b;background:#fcfcfc;\
         font:14.5px/1.6 -apple-system,BlinkMacSystemFont,'Inter',Helvetica,Arial,sans-serif;\
         -webkit-font-smoothing:antialiased;word-wrap:break-word;overflow-wrap:anywhere;}}\
         @media (prefers-color-scheme: dark){{html,body{{background:#f4f4f2;color:#18181b;}}}}\
         a{{color:#1d4ed8;text-decoration:underline;text-underline-offset:2px;}}\
         hr{{border:0;border-top:1px solid #e4e4e7;margin:20px 0;}}\
         blockquote{{margin:14px 0;padding-left:14px;border-left:2px solid #d4d4d8;color:#52525b;}}\
         pre,code{{font-family:'SF Mono',ui-monospace,Menlo,monospace;font-size:13px;}}\
         img{{max-width:100%;height:auto;}}\
         table{{max-width:100%;}}\
         </style></head><body>{body}</body></html>"
    )
}

/// Fetches, unwraps and sanitizes a thread's HTML, then loads it into the webview.
pub fn load_rich_content(state: &mut State, topic_id: i64) {
    state.rich_loading = true;
    state.rich_stale = false;
    state.rich_error = None;
    state.rich_seq = state.rich_seq.wrapping_add(1);
    let seq = state.rich_seq;
    if let Some(rich) = &state.rich {
        rich.hide();
    }

    let cli = state.cli.clone();
    let handle = state.handle.clone();
    std::thread::spawn(move || {
        let result = cli.thread_html(topic_id).map(|html| {
            // The CLI hands over the thread wrapped in Trix attachments and a
            // plain-text `Thread <id>` / `From:` / `To:` preamble. Strip the CLI
            // preamble (the native header already shows Subject, Sender, Date),
            // unwrap Trix attachments, sanitize, and style as a clean paper sheet.
            let cleaned = reading::strip_cli_thread_preamble(&reading::unwrap_trix(&html));
            let body = reading::sanitize_html(&cleaned);
            let page = build_rich_html(&body);
            (page, format!("https://app.hey.com/topics/{topic_id}"))
        });
        handle.update(move |state, _| {
            if state.rich_seq != seq || state.rich_view != Some(topic_id) {
                return;
            }
            match result {
                Ok((html, base)) => {
                    if let Some(rich) = &state.rich {
                        rich.load(&html, &base);
                        state.rich_loading = false;
                        state.rich_error = None;
                        state.sync_rich();
                    } else {
                        state.rich_loading = false;
                    }
                }
                Err(error) => {
                    state.rich_loading = false;
                    state.rich_error = Some(error);
                }
            }
        });
    });
}

/// Reloads the rich document after a live reply, keeping the reader in control
/// of when their scroll position changes.
pub fn reload_rich(state: &mut State) {
    let Some(topic_id) = state.rich_view else {
        return;
    };
    state.rich_stale = false;
    load_rich_content(state, topic_id);
}

pub fn close_rich(state: &mut State) {
    state.rich_seq = state.rich_seq.wrapping_add(1);
    state.rich_stale = false;
    state.rich_view = None;
    state.rich_loading = false;
    state.rich_error = None;
    if let Some(rich) = &state.rich {
        rich.hide();
    }
}

pub fn open_thread_in_hey(state: &mut State, tx: &mut Tx) {
    if let Some(topic_id) = state.selected
        && let Some(url) = thread_url(state, topic_id)
    {
        let _ = tx.open_url(&url);
    }
}

pub fn copy_thread_link(state: &mut State, tx: &mut Tx) {
    if let Some(topic_id) = state.selected
        && let Some(url) = thread_url(state, topic_id)
    {
        tx.copy(url);
        show_toast(state, "Link copied".to_owned(), None);
    }
}

/// Asks for the pictures a thread actually shows. The reading pass runs first,
/// so impression pixels, duplicates, collapsed quotes and footer images are not
/// fetched merely because they exist in the raw HTML.
pub fn fetch_pictures(state: &State, entries: &[Entry]) {
    let Some(images) = state.images.as_ref() else {
        return;
    };
    let sources = if state.expand_trimmed {
        let mut sources: Vec<String> = entries
            .iter()
            .flat_map(|entry| images::sources(&entry.body))
            .collect();
        sources.extend(state.pictures.iter().cloned());
        sources.sort();
        sources.dedup();
        sources
    } else {
        visible_picture_sources(entries, &state.pictures)
    };
    if sources.is_empty() {
        return;
    }
    images.fetcher().fetch_missing(sources);
}

/// Shows the original Markdown body instead of the cleaned reading pass.
pub fn toggle_trimmed(state: &mut State) {
    if state.selected.is_none() {
        return;
    }
    state.expand_trimmed = !state.expand_trimmed;
    let entries = state.thread.clone();
    fetch_pictures(state, &entries);
}

/// The picture sources that survive the reading pass, in the same order the
/// reading pane draws them.
pub fn visible_picture_sources(entries: &[Entry], pictures: &[String]) -> Vec<String> {
    let mut used = 0;
    let mut sources: Vec<String> = Vec::new();
    for entry in entries {
        let body = reading::normalize_from(&entry.body, pictures, &mut used);
        sources.extend(images::sources(&body));
    }
    sources.sort();
    sources.dedup();
    sources
}

/// Reading marks a posting seen once its opened thread has stayed on screen.
/// Browsing the inbox list never triggers this; the timer is cancelled by
/// closing the thread, moving to another thread, or opening the Screener.
pub fn schedule_mark_read(state: &mut State, topic_id: i64) {
    if !state.thread_open || state.screener.open || !state.read_on_preview {
        return;
    }
    let Some(posting) = state
        .postings
        .iter()
        .find(|posting| posting.topic_id == Some(topic_id))
        .filter(|posting| !posting.seen && posting.is_actionable())
        .map(|posting| posting.id)
    else {
        return;
    };

    state.read_seq = state.read_seq.wrapping_add(1);
    let seq = state.read_seq;
    let handle = state.handle.clone();
    std::thread::spawn(move || {
        std::thread::sleep(READ_DELAY);
        handle.update(move |state, _| {
            if state.read_seq != seq
                || !state.thread_open
                || state.screener.open
                || state.selected != Some(topic_id)
                || state.loading_thread
                || state.thread.is_empty()
            {
                return;
            }
            if state
                .postings
                .iter()
                .any(|candidate| candidate.id == posting && !candidate.seen)
            {
                // Automatic dwell is quiet; explicit triage offers undo.
                execute_posting_action(state, posting, PostingAction::Seen, false);
            }
        });
    });
}

/// Whether HEY stripped spy trackers from the posting now being read.
pub fn has_blocked_trackers(posting: Option<&Posting>) -> bool {
    posting.is_some_and(|posting| posting.blocked_trackers == Some(true))
}

pub fn current_posting(state: &State) -> Option<&Posting> {
    if state.search.open {
        return None;
    }
    state.cursor.and_then(|index| state.postings.get(index))
}
