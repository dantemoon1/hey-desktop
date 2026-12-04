use super::*;

/// Asks HEY how many senders are waiting in the Screener, first at once and then on
/// a slow clock. The feed carries no clearance events, so this is how a new sender
/// is noticed; when the count moves and the Screener is on screen, it is re-read.
/// The thread lives as long as the app does.
pub fn start_screener_poll(state: &mut State) {
    if state.screener_poll_started {
        return;
    }
    state.screener_poll_started = true;
    let cli = state.cli.clone();
    let handle = state.handle.clone();
    std::thread::spawn(move || {
        loop {
            let result = cli.screener_count();
            handle.update(move |state, _| {
                if state.screener.open {
                    // The count alone cannot see a same-count membership change.
                    load_screener(state);
                } else if let Ok(count) = result {
                    state.screener.pending = count;
                    sync_dock_badge(state);
                }
            });
            std::thread::sleep(Duration::from_secs(60));
        }
    });
}

/// Reads the Screener: the list for the tab on screen, and the waiting count for
/// the badge whatever the tab.
pub fn load_screener(state: &mut State) {
    state.screener.loading = true;
    state.screener.error = None;
    state.screener_seq = state.screener_seq.wrapping_add(1);
    let seq = state.screener_seq;

    let cli = state.cli.clone();
    let handle = state.handle.clone();
    let tab = state.screener.tab;
    std::thread::spawn(move || {
        let list = match tab {
            ScreenerTab::Waiting => cli.screener_list(),
            ScreenerTab::History => cli.screener_history(),
        };
        let count = cli.screener_count();
        handle.update(move |state, _| {
            // The tab or the request may have changed while the CLI was answering.
            if state.screener_seq != seq || state.screener.tab != tab {
                return;
            }
            state.screener.loading = false;
            match list {
                Ok(rows) => {
                    match tab {
                        ScreenerTab::Waiting => state.screener.waiting = rows,
                        ScreenerTab::History => state.screener.history = rows,
                    }
                    let len = state.screener.entries().len();
                    state.screener.cursor = if len == 0 {
                        None
                    } else {
                        Some(state.screener.cursor.unwrap_or(0).min(len - 1))
                    };
                }
                Err(error) => state.screener.error = Some(error),
            }
            if let Ok(count) = count {
                state.screener.pending = count;
                sync_dock_badge(state);
            }
        });
    });
}

/// Puts the Screener on screen in place of the mailbox, and reads it.
pub fn open_screener(state: &mut State) {
    state.library.open = false;
    state.library.drill = None;
    state.bundle = None;
    state.selected_ids.clear();
    state.drafts_open = false;
    dismiss_search(state);
    state.screener.open = true;
    state.thread_open = false;
    state.show_palette = false;
    close_rich(state);
    // Nothing behind the Screener may be marked read while it is covered.
    state.read_seq = state.read_seq.wrapping_add(1);
    load_screener(state);
}

/// `s`: the Screener over the mailbox, or the mailbox back over the Screener.
pub fn toggle_screener(state: &mut State) {
    if state.screener.open {
        switch_mailbox(state, state.mailbox);
    } else {
        open_screener(state);
    }
}

/// Switches the Screener between waiting senders and decided ones.
pub fn set_screener_tab(state: &mut State, tab: ScreenerTab) {
    if state.screener.tab == tab {
        return;
    }
    state.screener.tab = tab;
    state.screener.cursor = None;
    load_screener(state);
}

/// What a decision on a highlighted sender does in the Screener.
#[derive(Clone, Copy, Debug)]
pub enum ScreenerAction {
    Approve,
    Deny,
    DenySpam,
    Clear,
}

/// Decides the highlighted sender, or empties the queue. The decision moves the
/// sender between the two lists, so both the list and the badge are read again.
pub fn run_screener_action(state: &mut State, action: ScreenerAction) -> bool {
    if !state.screener.open {
        return false;
    }
    if matches!(action, ScreenerAction::Clear) && !state.screener_confirm_clear {
        state.screener_confirm_clear = true;
        return true;
    }
    state.screener_confirm_clear = false;
    let clearance_id = match action {
        ScreenerAction::Clear => None,
        ScreenerAction::Approve | ScreenerAction::Deny | ScreenerAction::DenySpam => {
            match state
                .screener
                .cursor
                .and_then(|index| state.screener.entries().get(index))
            {
                Some(entry) => Some(entry.id),
                None => return false,
            }
        }
    };

    let cli = state.cli.clone();
    let handle = state.handle.clone();
    let account_seq = state.account_seq;
    std::thread::spawn(move || {
        let result = match action {
            ScreenerAction::Approve => cli.screener_approve(clearance_id.unwrap()),
            ScreenerAction::Deny => cli.screener_deny(clearance_id.unwrap(), false),
            ScreenerAction::DenySpam => cli.screener_deny(clearance_id.unwrap(), true),
            ScreenerAction::Clear => cli.screener_clear(),
        };
        handle.update(move |state, _| {
            if state.account_seq != account_seq {
                return;
            }
            match result {
                Ok(()) => {
                    load_screener(state);
                    let message = match action {
                        ScreenerAction::Approve => "Sender approved",
                        ScreenerAction::Deny => "Sender denied",
                        ScreenerAction::DenySpam => "Sender denied as spam",
                        ScreenerAction::Clear => "Screener cleared",
                    };
                    show_toast(state, message.to_owned(), None);
                }
                Err(error) => state.screener.error = Some(error),
            }
        });
    });
    true
}

pub fn confirm_screener_clear(state: &mut State) {
    state.screener_confirm_clear = true;
    let _ = run_screener_action(state, ScreenerAction::Clear);
}

pub fn cancel_screener_clear(state: &mut State) {
    state.screener_confirm_clear = false;
}

/// Highlights a Screener row. The highlight is the whole selection, as in the
/// message list.
pub(crate) fn set_screener_cursor(state: &mut State, tx: &mut Tx, index: usize) {
    let Some(entry_id) = state.screener.entries().get(index).map(|entry| entry.id) else {
        return;
    };
    state.screener.cursor = Some(index);
    tx.blur();
    tx.scroll_into_view_in("screener-scroll", format!("screener-{entry_id}"));
    tx.instant();
}

pub fn move_screener_cursor(state: &mut State, tx: &mut Tx, delta: i32) -> bool {
    let len = state.screener.entries().len();
    let Some(next) = clamped_cursor(state.screener.cursor, len, delta) else {
        return false;
    };
    set_screener_cursor(state, tx, next);
    true
}

pub fn toggle_select_posting(selected: &mut HashSet<i64>, posting_id: i64) {
    if !selected.remove(&posting_id) {
        selected.insert(posting_id);
    }
}

pub fn actionable_selected_ids(postings: &[Posting], selected: &HashSet<i64>) -> Vec<i64> {
    postings
        .iter()
        .filter(|posting| posting.is_actionable() && selected.contains(&posting.id))
        .map(|posting| posting.id)
        .collect()
}

pub fn toggle_select_row(state: &mut State, posting_id: i64) {
    state.cursor_touched = true;
    toggle_select_posting(&mut state.selected_ids, posting_id);
}

pub fn clear_selection(state: &mut State) {
    state.selected_ids.clear();
}

pub fn select_all_postings(state: &mut State) {
    state.cursor_touched = true;
    let ids: Vec<i64> = state
        .postings
        .iter()
        .filter(|posting| posting.is_actionable())
        .map(|posting| posting.id)
        .collect();
    if !ids.is_empty() && ids.iter().all(|id| state.selected_ids.contains(id)) {
        state.selected_ids.clear();
    } else {
        state.selected_ids.extend(ids);
    }
}

pub fn bubble_preset_tomorrow_meta(today: chrono::NaiveDate) -> String {
    (today + chrono::Duration::days(1))
        .format("%a, 9:00 AM")
        .to_string()
}

pub fn bubble_custom_date_preview(
    raw: &str,
    today: chrono::NaiveDate,
) -> Option<(String, String, String)> {
    let date = chrono::NaiveDate::parse_from_str(raw.trim(), "%Y-%m-%d").ok()?;
    let iso = date.format("%Y-%m-%d").to_string();
    let title = format!("Schedule for {}", date.format("%a, %b %-d, %Y"));
    let meta = if date == today { "6:00 PM" } else { "9:00 AM" }.to_owned();
    Some((iso, title, meta))
}

pub fn bubble_row_count(state: &State) -> usize {
    if !state.bubble_date.text.trim().is_empty() {
        return 1;
    }
    5 + usize::from(state.mailbox == Mailbox::BubbleUp)
}

pub fn submit_bubble_preset_index(state: &mut State, index: usize) {
    let today = chrono::Local::now().date_naive();
    match index {
        0 => submit_bubble_schedule(state, BubbleSchedule::Now),
        1 => submit_bubble_schedule(
            state,
            BubbleSchedule::LaterToday(today.format("%Y-%m-%d").to_string()),
        ),
        2 => submit_bubble_schedule(state, BubbleSchedule::Tomorrow),
        3 => submit_bubble_schedule(state, BubbleSchedule::Weekend),
        4 => submit_bubble_schedule(state, BubbleSchedule::NextWeek),
        5 if state.mailbox == Mailbox::BubbleUp => submit_bubble_pop(state),
        _ => {}
    }
}

pub fn open_bubble_prompt(state: &mut State) {
    let ids = if !state.selected_ids.is_empty() && !state.thread_open {
        actionable_selected_ids(&state.postings, &state.selected_ids)
    } else {
        current_posting(state)
            .filter(|posting| posting.is_actionable())
            .map(|posting| vec![posting.id])
            .unwrap_or_default()
    };
    if ids.is_empty() {
        return;
    }
    state.bubble_prompt = Some(ids);
    state.bubble_cursor = 0;
    state.bubble_date.clear();
    state.bubble_error = None;
}

pub fn close_bubble_prompt(state: &mut State) {
    state.bubble_prompt = None;
    state.bubble_date.clear();
    state.bubble_error = None;
}

pub fn validate_bubble_date(raw: &str) -> Result<String, String> {
    chrono::NaiveDate::parse_from_str(raw.trim(), "%Y-%m-%d")
        .map(|date| date.format("%Y-%m-%d").to_string())
        .map_err(|_| "Use YYYY-MM-DD".to_owned())
}

pub fn bubble_toast(schedule: &BubbleSchedule) -> String {
    match schedule {
        BubbleSchedule::Now => "Bubbled up".to_owned(),
        BubbleSchedule::LaterToday(_) => "Bubbled up for later today".to_owned(),
        BubbleSchedule::Tomorrow => "Bubbled up for tomorrow".to_owned(),
        BubbleSchedule::Weekend => "Bubbled up for the weekend".to_owned(),
        BubbleSchedule::NextWeek => "Bubbled up for next week".to_owned(),
        BubbleSchedule::OnDate(date) => format!("Bubbled up for {date}"),
    }
}

pub fn submit_bubble_schedule(state: &mut State, schedule: BubbleSchedule) {
    let Some(ids) = state.bubble_prompt.take() else {
        return;
    };
    state.bubble_date.clear();
    state.bubble_error = None;
    state.selected_ids.clear();
    let cli = state.cli.clone();
    let handle = state.handle.clone();
    let account_seq = state.account_seq;
    std::thread::spawn(move || {
        let result = cli.bubble_up_many(&ids, &schedule);
        handle.update(move |state, _| {
            if state.account_seq != account_seq {
                return;
            }
            match result {
                Ok(()) => {
                    for id in &ids {
                        if let Some(cache) = &state.cache {
                            cache.drop_posting(state.mailbox, *id);
                        }
                        state.postings.retain(|posting| posting.id != *id);
                        notify::clear_mail(*id);
                    }
                    clear_preview(state);
                    load_mail(state, false);
                    refresh_imbox_unread(state);
                    sync_dock_badge(state);
                    show_toast(state, bubble_toast(&schedule), None);
                }
                Err(error) => state.error = Some(error),
            }
        });
    });
}

pub fn submit_bubble_custom_date(state: &mut State) {
    match validate_bubble_date(&state.bubble_date.text) {
        Ok(date) => submit_bubble_schedule(state, BubbleSchedule::OnDate(date)),
        Err(error) => state.bubble_error = Some(error),
    }
}

pub fn submit_bubble_pop(state: &mut State) {
    let Some(ids) = state.bubble_prompt.take() else {
        return;
    };
    state.bubble_date.clear();
    state.bubble_error = None;
    state.selected_ids.clear();
    let cli = state.cli.clone();
    let handle = state.handle.clone();
    let account_seq = state.account_seq;
    std::thread::spawn(move || {
        let result = cli.bubble_pop_many(&ids);
        handle.update(move |state, _| {
            if state.account_seq != account_seq {
                return;
            }
            match result {
                Ok(()) => {
                    if state.mailbox == Mailbox::BubbleUp {
                        for id in &ids {
                            if let Some(cache) = &state.cache {
                                cache.drop_posting(Mailbox::BubbleUp, *id);
                            }
                            state.postings.retain(|posting| posting.id != *id);
                        }
                    }
                    clear_preview(state);
                    load_mail(state, false);
                    refresh_imbox_unread(state);
                    sync_dock_badge(state);
                    show_toast(state, "Bubble Up cancelled".to_owned(), None);
                }
                Err(error) => state.error = Some(error),
            }
        });
    });
}

pub fn bubble_prompt_key(state: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    if event.key == Key::Escape {
        close_bubble_prompt(state);
        return true;
    }
    let count = bubble_row_count(state).max(1);
    match event.key {
        Key::Down => {
            state.bubble_cursor = (state.bubble_cursor + 1) % count;
            true
        }
        Key::Up => {
            state.bubble_cursor = (state.bubble_cursor + count - 1) % count;
            true
        }
        Key::Enter => {
            if !state.bubble_date.text.trim().is_empty() {
                submit_bubble_custom_date(state);
            } else {
                submit_bubble_preset_index(state, state.bubble_cursor);
            }
            true
        }
        Key::Text(ref text)
            if state.bubble_date.text.is_empty()
                && !event.mods.cmd
                && !event.mods.ctrl
                && !event.mods.alt =>
        {
            match text.as_str() {
                "n" => submit_bubble_schedule(state, BubbleSchedule::Now),
                "t" => submit_bubble_schedule(
                    state,
                    BubbleSchedule::LaterToday(chrono::Local::now().format("%Y-%m-%d").to_string()),
                ),
                "m" => submit_bubble_schedule(state, BubbleSchedule::Tomorrow),
                "w" => submit_bubble_schedule(state, BubbleSchedule::Weekend),
                "k" => submit_bubble_schedule(state, BubbleSchedule::NextWeek),
                "c" if state.mailbox == Mailbox::BubbleUp => submit_bubble_pop(state),
                _ => return false,
            }
            true
        }
        _ => {
            let _ = tx;
            false
        }
    }
}

pub fn run_posting_action(state: &mut State, action: PostingAction) -> bool {
    if action == PostingAction::BubbleUp {
        open_bubble_prompt(state);
        return state.bubble_prompt.is_some();
    }
    let ids = if !state.thread_open && !state.selected_ids.is_empty() {
        let ids = actionable_selected_ids(&state.postings, &state.selected_ids);
        if !ids.is_empty() {
            state.selected_ids.clear();
        }
        ids
    } else {
        current_posting(state)
            .filter(|posting| posting.is_actionable())
            .map(|posting| vec![posting.id])
            .unwrap_or_default()
    };
    if ids.is_empty() {
        return false;
    }
    state.cursor_touched = true;
    execute_posting_actions(state, ids, action, true);
    true
}

pub fn posting_action(state: &mut State, posting_id: i64, action: PostingAction) -> bool {
    if !state
        .postings
        .iter()
        .any(|posting| posting.id == posting_id && posting.is_actionable())
    {
        return false;
    }
    execute_posting_actions(state, vec![posting_id], action, true);
    true
}

pub fn execute_posting_action(
    state: &mut State,
    posting_id: i64,
    action: PostingAction,
    offer_undo: bool,
) {
    execute_posting_actions(state, vec![posting_id], action, offer_undo);
}

/// Runs one posting mutation for one or more rows and, when asked, offers its inverse in a toast.
pub fn execute_posting_actions(
    state: &mut State,
    posting_ids: Vec<i64>,
    action: PostingAction,
    offer_undo: bool,
) {
    if posting_ids.is_empty() {
        return;
    }
    let source_mailbox = state.mailbox;
    let cli = state.cli.clone();
    let handle = state.handle.clone();
    let account_seq = state.account_seq;
    std::thread::spawn(move || {
        let result = match action {
            PostingAction::Seen => cli.posting_action_many("seen", &posting_ids),
            PostingAction::Unseen => cli.posting_action_many("unseen", &posting_ids),
            PostingAction::Move(mailbox) => cli.move_postings_many(&posting_ids, mailbox),
            PostingAction::Trash => cli.posting_action_many("trash", &posting_ids),
            PostingAction::Spam => cli.posting_action_many("spam", &posting_ids),
            PostingAction::Ignore => cli.posting_action_many("ignore", &posting_ids),
            PostingAction::StopIgnoring => cli.posting_action_many("stop-ignoring", &posting_ids),
            PostingAction::BubbleUp => cli.bubble_up_many(&posting_ids, &BubbleSchedule::Now),
        };

        handle.update(move |state, tx| {
            if state.account_seq != account_seq {
                return;
            }
            if result.is_ok()
                && matches!(
                    action,
                    PostingAction::Seen
                        | PostingAction::Move(_)
                        | PostingAction::Trash
                        | PostingAction::Spam
                        | PostingAction::Ignore
                )
            {
                for posting_id in &posting_ids {
                    notify::clear_mail(*posting_id);
                }
            }
            match result {
                Ok(()) => match action {
                    PostingAction::Seen | PostingAction::Unseen => {
                        for posting_id in &posting_ids {
                            if let Some(posting) = state
                                .postings
                                .iter_mut()
                                .find(|posting| posting.id == *posting_id)
                            {
                                posting.seen = matches!(action, PostingAction::Seen);
                                let posting = posting.clone();
                                if let Some(cache) = &state.cache {
                                    cache.touch_posting(state.mailbox, &posting);
                                }
                            }
                        }
                    }
                    PostingAction::StopIgnoring => {
                        for posting_id in &posting_ids {
                            if let Some(posting) = state
                                .postings
                                .iter_mut()
                                .find(|posting| posting.id == *posting_id)
                            {
                                posting.muted = false;
                                let posting = posting.clone();
                                if let Some(cache) = &state.cache {
                                    cache.touch_posting(state.mailbox, &posting);
                                }
                            }
                        }
                    }
                    PostingAction::Move(_)
                    | PostingAction::Trash
                    | PostingAction::Spam
                    | PostingAction::Ignore
                    | PostingAction::BubbleUp => {
                        for posting_id in &posting_ids {
                            if let Some(cache) = &state.cache {
                                cache.drop_posting(state.mailbox, *posting_id);
                            }
                            forget_posting(state, tx, *posting_id);
                        }
                        clear_preview(state);
                        load_mail(state, false);
                    }
                },
                Err(error) => {
                    state.error = Some(error);
                    return;
                }
            }
            refresh_imbox_unread(state);
            sync_dock_badge(state);
            if offer_undo {
                toast_for_posting_action(state, posting_ids, action, source_mailbox);
            }
        });
    });
}

pub fn toast_for_posting_action(
    state: &mut State,
    posting_ids: Vec<i64>,
    action: PostingAction,
    source: Mailbox,
) {
    let count = posting_ids.len();
    let plural = count != 1;
    let (message, undo) = match action {
        PostingAction::Seen => (
            if plural {
                format!("Marked {count} threads read")
            } else {
                "Marked read".to_owned()
            },
            Some(PostingAction::Unseen),
        ),
        PostingAction::Unseen => (
            if plural {
                format!("Marked {count} threads unread")
            } else {
                "Marked unread".to_owned()
            },
            Some(PostingAction::Seen),
        ),
        PostingAction::Move(target) => (
            if plural {
                format!("Moved {count} threads to {}", target.name())
            } else {
                format!("Moved to {}", target.name())
            },
            Some(PostingAction::Move(source)),
        ),
        PostingAction::Trash => (
            if plural {
                format!("Moved {count} threads to Trash")
            } else {
                "Moved to Trash".to_owned()
            },
            Some(PostingAction::Move(source)),
        ),
        PostingAction::Spam => (
            if plural {
                format!("Marked {count} threads as spam")
            } else {
                "Marked as spam".to_owned()
            },
            Some(PostingAction::Move(source)),
        ),
        PostingAction::Ignore => (
            if plural {
                format!("Ignored {count} threads")
            } else {
                "Ignored".to_owned()
            },
            Some(PostingAction::StopIgnoring),
        ),
        PostingAction::StopIgnoring => (
            if plural {
                format!("Stopped ignoring {count} threads")
            } else {
                "Stopped ignoring".to_owned()
            },
            Some(PostingAction::Ignore),
        ),
        PostingAction::BubbleUp => ("Bubbled up".to_owned(), None),
    };
    let action = undo.map(|action| ToastAction::UndoPosting {
        posting_ids,
        action,
        mailbox: source,
    });
    show_toast(state, message, action);
}
