use super::*;

pub fn bump_search_seq(state: &mut State) -> u64 {
    state.search_seq = state.search_seq.wrapping_add(1);
    state
        .search_seq_guard
        .store(state.search_seq, Ordering::SeqCst);
    state.search_seq
}

/// Puts Search on screen and hands typing to its query field.
pub fn open_search(state: &mut State, tx: &mut Tx) {
    state.library.open = false;
    state.library.drill = None;
    state.bundle = None;
    state.selected_ids.clear();
    state.drafts_open = false;
    state.screener.open = false;
    state.thread_open = false;
    close_rich(state);
    state.show_help = false;
    state.show_settings = false;
    state.show_palette = false;
    state.search.open = true;
    tx.focus("search-query", false);
}

/// Closes Search back to the mailbox beneath it, restoring that mailbox's preview.
pub fn close_search(state: &mut State, tx: &mut Tx) {
    if !state.search.open {
        return;
    }
    state.search.open = false;
    state.thread_open = false;
    close_rich(state);
    bump_search_seq(state);
    tx.blur();
    preview_cursor(state, false);
}

/// Drops in-flight search work without moving focus, for account and section switches.
pub fn dismiss_search(state: &mut State) {
    if state.search.open {
        state.search.open = false;
        state.thread_open = false;
        close_rich(state);
    }
    bump_search_seq(state);
}

/// Runs the current query from page one. Typing debounces; Enter and chip changes do not.
pub fn run_search(state: &mut State, debounce: bool) {
    let query = parse_search_query(
        &state.search.query.text,
        state.search.box_filter.as_deref(),
        state.search.date_filter.as_deref(),
        state.search.attachment_filter.as_deref(),
    );
    bump_search_seq(state);
    let seq = state.search_seq;
    if query.is_empty() {
        state.search.results.clear();
        state.search.cursor = None;
        state.search.error = None;
        state.search.loading = false;
        state.search.loading_more = false;
        state.search.searched = false;
        state.search.has_more = false;
        state.search.page = 1;
        return;
    }

    state.search.loading = true;
    state.search.loading_more = false;
    state.search.error = None;
    state.search.page = 1;
    let cli = state.cli.clone();
    let handle = state.handle.clone();
    let account_seq = state.account_seq;
    let seq_guard = state.search_seq_guard.clone();
    std::thread::spawn(move || {
        if debounce {
            std::thread::sleep(Duration::from_millis(350));
            if seq_guard.load(Ordering::SeqCst) != seq {
                return;
            }
        }
        let result = cli.search(&query, 1);
        handle.update(move |state, _| {
            if state.search_seq != seq || state.account_seq != account_seq || !state.search.open {
                return;
            }
            state.search.loading = false;
            match result {
                Ok(items) => {
                    state.search.has_more = search_has_more(items.len());
                    state.search.cursor = (!items.is_empty()).then_some(0);
                    state.search.searched = true;
                    state.search.results = items;
                    if let Some(topic_id) = state
                        .search
                        .cursor
                        .and_then(|index| state.search.results.get(index))
                        .map(SearchResult::topic_id)
                    {
                        preview_thread(state, topic_id, false);
                    }
                }
                Err(error) => {
                    state.search.results.clear();
                    state.search.cursor = None;
                    state.search.has_more = false;
                    state.search.searched = true;
                    state.search.error = Some(error);
                }
            }
        });
    });
}

/// Fetches the next search page and appends threads not already on screen.
pub fn load_more_search(state: &mut State) {
    if state.search.loading || state.search.loading_more || !state.search.has_more {
        return;
    }
    let query = parse_search_query(
        &state.search.query.text,
        state.search.box_filter.as_deref(),
        state.search.date_filter.as_deref(),
        state.search.attachment_filter.as_deref(),
    );
    if query.is_empty() {
        return;
    }
    let page = state.search.page + 1;
    let seq = state.search_seq;
    let account_seq = state.account_seq;
    state.search.loading_more = true;
    let cli = state.cli.clone();
    let handle = state.handle.clone();
    std::thread::spawn(move || {
        let result = cli.search(&query, page);
        handle.update(move |state, _| {
            if state.search_seq != seq || state.account_seq != account_seq || !state.search.open {
                return;
            }
            state.search.loading_more = false;
            match result {
                Ok(items) => {
                    state.search.has_more = search_has_more(items.len());
                    append_search_results(&mut state.search.results, items);
                    state.search.page = page;
                }
                Err(error) => state.search.error = Some(error),
            }
        });
    });
}

/// A full 10-result page is the CLI's signal that another page may exist.
pub fn search_has_more(fetched: usize) -> bool {
    fetched >= 10
}

/// Appends a page by stable topic id. HEY can overlap page edges while mail moves.
pub fn append_search_results(results: &mut Vec<SearchResult>, page: Vec<SearchResult>) -> usize {
    let mut seen: std::collections::HashSet<i64> =
        results.iter().map(SearchResult::topic_id).collect();
    let mut added = 0;
    for result in page {
        if seen.insert(result.topic_id()) {
            results.push(result);
            added += 1;
        }
    }
    added
}

/// Re-runs search after typing, except for a lone first character.
pub fn search_text_changed(state: &mut State) {
    let len = state.search.query.text.trim().chars().count();
    if len >= 2 || len == 0 {
        run_search(state, true);
    }
}

pub fn set_search_box(state: &mut State, value: Option<String>) {
    state.search.box_filter = value;
    run_search(state, false);
}

pub fn set_search_date(state: &mut State, value: Option<String>) {
    state.search.date_filter = value;
    run_search(state, false);
}

pub fn set_search_attachment(state: &mut State, value: Option<String>) {
    state.search.attachment_filter = value;
    run_search(state, false);
}

/// Clears the line and every refinement, then puts the caret back in Search.
pub fn clear_search(state: &mut State, tx: &mut Tx) {
    state.search.query.clear();
    state.search.box_filter = None;
    state.search.date_filter = None;
    state.search.attachment_filter = None;
    state.search.results.clear();
    state.search.cursor = None;
    state.search.page = 1;
    state.search.has_more = false;
    state.search.loading = false;
    state.search.loading_more = false;
    state.search.searched = false;
    state.search.error = None;
    bump_search_seq(state);
    tx.focus("search-query", false);
}

pub fn set_search_cursor(state: &mut State, tx: &mut Tx, index: usize) {
    let Some(topic_id) = state.search.results.get(index).map(SearchResult::topic_id) else {
        return;
    };
    state.search.cursor = Some(index);
    tx.blur();
    tx.scroll_into_view_in("search-scroll", format!("search-result-{topic_id}"));
    tx.instant();
    preview_thread(state, topic_id, false);
    if index + 5 >= state.search.results.len() {
        load_more_search(state);
    }
}

pub fn move_search_cursor(state: &mut State, tx: &mut Tx, delta: i32) -> bool {
    let Some(next) = clamped_cursor(state.search.cursor, state.search.results.len(), delta) else {
        return false;
    };
    set_search_cursor(state, tx, next);
    true
}

pub fn open_search_topic(state: &mut State, topic_id: i64, sender_email: Option<String>) {
    state.thread_open = true;
    if state.rich_view.is_some_and(|shown| shown != topic_id) {
        close_rich(state);
    }
    preview_thread(state, topic_id, false);
    if state.rich_view != Some(topic_id)
        && let Some(email) = sender_email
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

/// Opens one search result's thread in the focused reader.
pub fn open_search_thread_at(state: &mut State, tx: &mut Tx, index: usize) {
    let Some(result) = state.search.results.get(index) else {
        return;
    };
    let topic_id = result.topic_id();
    let sender_email = result.sender_email();
    state.search.cursor = Some(index);
    tx.blur();
    tx.scroll_into_view_in("search-scroll", format!("search-result-{topic_id}"));
    tx.instant();
    open_search_topic(state, topic_id, sender_email);
}

/// Keys owned by the search field itself: Down enters the result list and Escape leaves Search.
pub fn search_query_key(state: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    match event.key {
        Key::Down if !state.search.results.is_empty() => {
            set_search_cursor(state, tx, 0);
            true
        }
        Key::Escape => {
            close_search(state, tx);
            true
        }
        _ => false,
    }
}

pub fn open_sent(state: &mut State, tx: &mut Tx) {
    let Some(email) = state
        .senders
        .iter()
        .find(|s| s.default)
        .or_else(|| state.senders.first())
        .map(|s| s.email.clone())
    else {
        fetch_senders_and_contacts(state);
        show_toast(state, "Loading sender address…".into(), None);
        return;
    };
    open_search(state, tx);
    state.search.query.replace_text(format!("from:{email}"));
    tx.blur();
    run_search(state, false)
}
