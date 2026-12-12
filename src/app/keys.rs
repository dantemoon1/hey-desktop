use super::*;

pub fn toggle_palette(state: &mut State) {
    if state.screen != Screen::Mail {
        return;
    }
    if !state.show_palette
        && (state.draft.is_some()
            || state.draft_prompt
            || state.render_ask.is_some()
            || state.screener_confirm_clear)
    {
        return;
    }
    state.show_palette = !state.show_palette;
    if state.show_palette {
        state.show_help = false;
        state.show_settings = false;
        state.draft_prompt = false;
        state.screener_confirm_clear = false;
        state.palette_query.clear();
        state.palette_cursor = 0;
    }
}

pub fn close_palette(state: &mut State) {
    state.show_palette = false;
}

pub fn palette_context(state: &State) -> commands::Context {
    if state.screener.open {
        commands::Context::Screener
    } else {
        commands::Context::Mail
    }
}

/// Keys while the command palette is open. Text goes to the query field; arrows
/// walk the matches and Enter runs one.
pub fn palette_key(state: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    match event.key {
        Key::Escape => {
            close_palette(state);
            true
        }
        Key::Up => {
            state.palette_cursor = state.palette_cursor.saturating_sub(1);
            true
        }
        Key::Down => {
            let count = commands::filter(&state.palette_query.text, palette_context(state)).len();
            if count > 0 {
                state.palette_cursor = (state.palette_cursor + 1).min(count - 1);
            }
            true
        }
        Key::Enter => {
            let commands = commands::filter(&state.palette_query.text, palette_context(state));
            let cursor = state.palette_cursor.min(commands.len().saturating_sub(1));
            if let Some(command) = commands.get(cursor).cloned() {
                run_palette_action(state, command.action, tx);
            }
            true
        }
        _ => false,
    }
}

pub fn run_palette_action(state: &mut State, action: commands::Action, tx: &mut Tx) {
    close_palette(state);
    match action {
        commands::Action::SwitchMailbox(mailbox) => {
            switch_mailbox(state, mailbox);
        }
        commands::Action::OpenScreener => open_screener(state),
        commands::Action::Refresh => refresh(state),
        commands::Action::OpenSearch => open_search(state, tx),
        commands::Action::OpenDrafts => open_drafts(state),
        commands::Action::OpenSent => open_sent(state, tx),
        commands::Action::SwitchAccount => cycle_account(state),
        commands::Action::OpenLabels => open_library(state, LibraryTab::Labels),
        commands::Action::OpenCollections => open_library(state, LibraryTab::Collections),
        commands::Action::OpenWorkflows => open_library(state, LibraryTab::Workflows),
        commands::Action::OpenClips => open_library(state, LibraryTab::Clips),
        commands::Action::OpenSnippets => open_library(state, LibraryTab::Snippets),
        commands::Action::LabelThread => {
            open_label_prompt(state);
            tx.focus("label-query", false);
        }
        commands::Action::NewMessage => {
            let _ = new_message(state);
        }
        commands::Action::Reply => {
            let _ = reply_to_selection(state);
        }
        commands::Action::Forward => {
            let _ = forward_selection(state);
        }
        commands::Action::ToggleRich => {
            let _ = ask_render(state, tx);
        }
        commands::Action::MarkSeen => {
            let _ = run_posting_action(state, PostingAction::Seen);
        }
        commands::Action::MarkUnseen => {
            let _ = run_posting_action(state, PostingAction::Unseen);
        }
        commands::Action::Move(mailbox) => {
            let _ = run_posting_action(state, PostingAction::Move(mailbox));
        }
        commands::Action::Trash => {
            let _ = run_posting_action(state, PostingAction::Trash);
        }
        commands::Action::Spam => {
            let _ = run_posting_action(state, PostingAction::Spam);
        }
        commands::Action::Ignore => {
            let _ = run_posting_action(state, PostingAction::Ignore);
        }
        commands::Action::StopIgnoring => {
            let _ = run_posting_action(state, PostingAction::StopIgnoring);
        }
        commands::Action::BubbleUp => {
            if run_posting_action(state, PostingAction::BubbleUp) {
                tx.focus("bubble-date", false);
            }
        }
        commands::Action::MarkRead => {
            let _ = commit_cursor(state);
        }
        commands::Action::ScreenerApprove => {
            let _ = run_screener_action(state, ScreenerAction::Approve);
        }
        commands::Action::ScreenerDeny => {
            let _ = run_screener_action(state, ScreenerAction::Deny);
        }
        commands::Action::ScreenerSpam => {
            let _ = run_screener_action(state, ScreenerAction::DenySpam);
        }
        commands::Action::ScreenerClear => {
            let _ = run_screener_action(state, ScreenerAction::Clear);
        }
        commands::Action::ScreenerToggleTab => {
            let tab = match state.screener.tab {
                ScreenerTab::Waiting => ScreenerTab::History,
                ScreenerTab::History => ScreenerTab::Waiting,
            };
            set_screener_tab(state, tab);
        }
        commands::Action::OpenSettings => toggle_settings(state),
        commands::Action::ToggleHelp => state.show_help = !state.show_help,
        commands::Action::ScrollTop => {
            let _ = edge(state, tx, true);
        }
        commands::Action::ScrollBottom => {
            let _ = edge(state, tx, false);
        }
        commands::Action::ToggleReadOnPreview => toggle_read_on_preview(state),
        commands::Action::ToggleNotifications => toggle_notify_imbox(state),
        commands::Action::ToggleDockBadge => toggle_dock_badge(state),
        commands::Action::ToggleBackground => toggle_background_agent(state),
        commands::Action::CheckForUpdates => check_for_updates(state, tx),
    }
}

/// Highlights a row and pre-fetches its thread in the background.
pub(crate) fn set_cursor(state: &mut State, tx: &mut Tx, index: usize) {
    let Some(posting) = state.postings.get(index) else {
        return;
    };
    state.cursor_touched = true;
    state.cursor = Some(index);
    tx.blur();
    tx.scroll_into_view_in("posting-scroll", format!("posting-{}", posting.id));
    tx.instant();
    if index + 5 >= state.postings.len() {
        load_more(state);
    }
    preview_cursor(state, false);
}

pub fn clamped_cursor(current: Option<usize>, len: usize, delta: i32) -> Option<usize> {
    if len == 0 {
        return None;
    }
    let current = current.unwrap_or(0).min(len - 1) as i32;
    Some((current + delta).clamp(0, len as i32 - 1) as usize)
}

pub fn move_cursor(state: &mut State, tx: &mut Tx, delta: i32) -> bool {
    let Some(next) = clamped_cursor(state.cursor, state.postings.len(), delta) else {
        return false;
    };
    set_cursor(state, tx, next);
    true
}

pub fn selection_context(state: &State) -> bool {
    !state.thread_open && !state.screener.open && !state.search.open && !state.drafts_open
}

pub fn toggle_select_cursor(state: &mut State, tx: &mut Tx) -> bool {
    if !selection_context(state) {
        return false;
    }
    let Some(posting) = current_posting(state).filter(|posting| posting.is_actionable()) else {
        return false;
    };
    let id = posting.id;
    toggle_select_row(state, id);
    if state.cursor.unwrap_or(0) + 1 < state.postings.len() {
        move_cursor(state, tx, 1);
    }
    true
}

pub fn select_extend_vertical(state: &mut State, tx: &mut Tx, delta: i32) -> bool {
    if !selection_context(state) {
        return false;
    }
    if let Some(posting) = current_posting(state).filter(|posting| posting.is_actionable()) {
        state.selected_ids.insert(posting.id);
    }
    if !move_cursor(state, tx, delta) {
        return true;
    }
    if let Some(posting) = current_posting(state).filter(|posting| posting.is_actionable()) {
        state.selected_ids.insert(posting.id);
    }
    true
}

/// Enter: opens the highlighted thread in the focused reader (or marks it read
/// immediately if already open).
pub fn commit_cursor(state: &mut State) -> bool {
    if state.search.open {
        return open_cursor_thread(state);
    }
    let Some(posting) = previewable(&state.postings, state.cursor) else {
        return false;
    };
    if !state.thread_open {
        return open_cursor_thread(state);
    }
    let posting_id = posting.id;
    let unread = !posting.seen;
    if unread {
        posting_action(state, posting_id, PostingAction::Seen);
    }
    true
}

pub fn thread_scroll_key(state: &State) -> Option<String> {
    state
        .selected
        .map(|topic_id| format!("thread-scroll-{topic_id}"))
}

pub fn scroll_thread(state: &mut State, tx: &mut Tx, delta: f32) -> bool {
    if state.rich_view == state.selected
        && let Some(rich) = &state.rich
    {
        rich.scroll_by(delta);
        return true;
    }
    let Some(key) = thread_scroll_key(state) else {
        return false;
    };
    state.thread_scroll = (state.thread_scroll + delta).max(0.0);
    tx.scroll_to_with(&key, 0.0, state.thread_scroll, Spring::new(0.18, 0.0));
    tx.instant();
    true
}

/// Page Up and Page Down scroll an open thread or page through the active list.
pub fn page(state: &mut State, tx: &mut Tx, direction: i32) -> bool {
    if state.screener.open {
        return move_screener_cursor(state, tx, 8 * direction);
    }
    if state.thread_open {
        scroll_thread(state, tx, 400.0 * direction as f32)
    } else if state.search.open {
        move_search_cursor(state, tx, 8 * direction)
    } else {
        move_cursor(state, tx, 8 * direction)
    }
}

/// Up, Down, j and k scroll an open thread or step through the active list.
pub fn vertical(state: &mut State, tx: &mut Tx, direction: i32) -> bool {
    if state.screener.open {
        return move_screener_cursor(state, tx, direction);
    }
    if state.thread_open {
        scroll_thread(state, tx, 48.0 * direction as f32)
    } else if state.search.open {
        move_search_cursor(state, tx, direction)
    } else {
        move_cursor(state, tx, direction)
    }
}

/// Left closes an open thread back to the list; Right opens the highlighted row.
pub fn horizontal(state: &mut State, direction: i32) -> bool {
    if state.screener.open {
        return false;
    }
    match (state.thread_open, direction) {
        (false, 1) => open_cursor_thread(state),
        (true, -1) => close_thread(state),
        _ => false,
    }
}

/// Pure wrapping step across the 7 top-bar sections (6 mailboxes + Screener).
pub fn next_section_index(current: usize, delta: i32, len: usize) -> usize {
    if len == 0 {
        return 0;
    }
    ((current as i32 + delta).rem_euclid(len as i32)) as usize
}

/// `Tab` / `Shift+Tab` walks across the unified top bar: the 6 mailboxes, then
/// Screener, wrapping smoothly back to Imbox.
pub fn cycle_section(state: &mut State, tx: &mut Tx, delta: i32) -> bool {
    let total = Mailbox::ALL.len() + 1;
    let current = if state.screener.open {
        Mailbox::ALL.len()
    } else {
        Mailbox::ALL
            .iter()
            .position(|m| *m == state.mailbox)
            .unwrap_or(0)
    };
    let next = next_section_index(current, delta, total);
    tx.blur();
    if next == Mailbox::ALL.len() {
        open_screener(state);
    } else {
        switch_mailbox(state, Mailbox::ALL[next]);
    }
    true
}

pub(crate) fn preview_key(state: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    if event.key == Key::Command('q') {
        tx.quit();
        return true;
    }
    if state.screen == Screen::Onboarding {
        if event.key == Key::Escape {
            return onboarding_key(state, event, tx);
        }
        return false;
    }
    if state.screen != Screen::Mail {
        return false;
    }

    // A focused button keeps Enter for its own press, but never through an
    // overlay that is supposed to own the keyboard.
    let overlay = state.show_help
        || state.show_settings
        || state.show_palette
        || state.draft.is_some()
        || state.draft_prompt
        || state.render_ask.is_some()
        || state.screener_confirm_clear
        || state.bubble_prompt.is_some()
        || state.label_prompt.is_some()
        || state.clip_prompt.is_some();
    if !overlay && event.key == Key::Enter && tx.focused() == Some("refresh") {
        return false;
    }

    // While the query field owns the keyboard, ordinary letters — including the
    // app's triage letters — must type into it rather than act behind Search.
    if !overlay && state.search.open && tx.focused() == Some("search-query") {
        match event.key {
            Key::Command('k') => {
                toggle_palette(state);
                return true;
            }
            Key::Command('f') => {
                tx.focus("search-query", false);
                return true;
            }
            Key::Escape => {
                close_search(state, tx);
                return true;
            }
            _ => return false,
        }
    }

    on_key(state, event, tx)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnboardingEnter {
    Ignore,
    StartLogin,
    RetryAuth,
}

pub fn onboarding_enter_action(
    login_in_flight: bool,
    opening_mail: bool,
    startup_auth_failed: bool,
) -> OnboardingEnter {
    if login_in_flight || opening_mail {
        OnboardingEnter::Ignore
    } else if startup_auth_failed {
        OnboardingEnter::RetryAuth
    } else {
        OnboardingEnter::StartLogin
    }
}

pub fn onboarding_key(state: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    match event.key {
        Key::Escape => {
            if state.login_in_flight {
                cancel_login(state);
                true
            } else if state.error.is_some() && !state.opening_mail {
                dismiss_onboarding_error(state);
                true
            } else {
                false
            }
        }
        Key::Enter if event.mods == Mods::default() && tx.focused().is_none() => {
            match onboarding_enter_action(
                state.login_in_flight,
                state.opening_mail,
                state.startup_auth_failed,
            ) {
                OnboardingEnter::Ignore => {}
                OnboardingEnter::RetryAuth => retry_auth_status(state),
                OnboardingEnter::StartLogin => start_login(state),
            }
            true
        }
        _ => false,
    }
}

pub fn on_key(state: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    if event.key == Key::Command('q') {
        tx.quit();
        return true;
    }
    if state.screen == Screen::Onboarding {
        return onboarding_key(state, event, tx);
    }
    if state.screen != Screen::Mail {
        return false;
    }

    let plain = !state.show_help && !state.show_settings && event.mods == Mods::default();

    // Keys that act wherever the mail screen is: quit, refresh whatever is on
    // screen, put the help or the settings away.
    match event.key {
        Key::Command('r') => {
            refresh(state);
            return true;
        }
        Key::Command('f') => {
            open_search(state, tx);
            return true;
        }
        Key::Command('k') => {
            toggle_palette(state);
            return true;
        }
        Key::Escape if state.show_help || state.show_settings => {
            state.show_help = false;
            state.show_settings = false;
            return true;
        }
        _ => {}
    }

    if state.bubble_prompt.is_some() {
        return bubble_prompt_key(state, event, tx);
    }
    if state.label_prompt.is_some() {
        return label_prompt_key(state, event, tx);
    }
    if state.clip_prompt.is_some() {
        if event.key == Key::Escape {
            close_clip_prompt(state);
            return true;
        }
        return false;
    }

    // The palette's own key preview handles navigation; text belongs to its
    // query field.
    if state.show_palette || state.draft_prompt || state.screener_confirm_clear {
        return false;
    }

    // Overlays own the keyboard. Settings and help consume every key so a letter
    // cannot triage mail behind them; the compose/render modals handle their own
    // keys through their key previews, so those are only excluded here.
    if state.show_settings {
        if let Key::Text(ref text) = event.key
            && text == ","
        {
            toggle_settings(state);
        }
        return true;
    }
    if state.show_help {
        if let Key::Text(ref text) = event.key
            && text == "?"
        {
            state.show_help = false;
        }
        return true;
    }
    if state.draft.is_some() || state.render_ask.is_some() {
        return false;
    }

    if let Key::Text(ref text) = event.key
        && text == "L"
        && !event.mods.cmd
        && !event.mods.ctrl
        && !event.mods.alt
    {
        open_library(state, LibraryTab::Labels);
        return true;
    }

    if state.bundle.is_some() && !state.thread_open {
        return bundle_key(state, event, tx);
    }

    if state.library.open && !state.thread_open {
        return library_key(state, event, tx);
    }

    if state.drafts_open {
        match event.key {
            Key::Escape => {
                close_drafts(state);
                return true;
            }
            Key::Tab if !event.mods.cmd && !event.mods.ctrl && !event.mods.alt => {
                return cycle_section(state, tx, if event.mods.shift { -1 } else { 1 });
            }
            Key::Enter => return open_draft_entry(state, state.drafts_cursor.unwrap_or(0)),
            Key::Text(ref t) if t == " " => {
                return open_draft_entry(state, state.drafts_cursor.unwrap_or(0));
            }
            Key::Text(ref t) if t == "/" => {
                open_search(state, tx);
                return true;
            }
            Key::Text(ref t) if t == "s" || t == "7" => {
                open_screener(state);
                return true;
            }
            Key::Text(ref t)
                if t.len() == 1 && ('1'..='6').contains(&t.chars().next().unwrap()) =>
            {
                if let Some(m) = Mailbox::from_shortcut(t.chars().next().unwrap()) {
                    switch_mailbox(state, m)
                }
                return true;
            }
            Key::Down | Key::Up => {
                let len = total_draft_count(state);
                if len > 0 {
                    let cur = state.drafts_cursor.unwrap_or(0) as i32;
                    let d = if event.key == Key::Down { 1 } else { -1 };
                    state.drafts_cursor = Some((cur + d).rem_euclid(len as i32) as usize)
                }
                return true;
            }
            Key::Backspace => {
                delete_draft_entry(state, state.drafts_cursor.unwrap_or(0));
                return true;
            }
            Key::Text(ref t) if t == "j" => {
                let len = total_draft_count(state);
                if len > 0 {
                    state.drafts_cursor = Some((state.drafts_cursor.unwrap_or(0) + 1).min(len - 1))
                }
                return true;
            }
            Key::Text(ref t) if t == "k" => {
                state.drafts_cursor = Some(state.drafts_cursor.unwrap_or(0).saturating_sub(1));
                return true;
            }
            Key::Text(ref t) if t == "n" => {
                state.drafts_open = false;
                return new_message(state);
            }
            Key::Text(ref t) if t == "t" => {
                delete_draft_entry(state, state.drafts_cursor.unwrap_or(0));
                return true;
            }
            _ => return false,
        }
    }

    // While the Screener is on screen its keys are the only ones that act; the
    // mailbox behind it keeps its place but nothing in it is read or moved.
    if state.screener.open {
        return screener_key(state, event, tx, plain);
    }

    match event.key {
        Key::Escape if plain && !state.selected_ids.is_empty() => {
            clear_selection(state);
            true
        }
        Key::Escape if plain && state.search.open => {
            if state.thread_open {
                close_thread(state)
            } else {
                close_search(state, tx);
                true
            }
        }
        Key::Escape if plain && state.thread_open => close_thread(state),
        Key::Tab if !event.mods.cmd && !event.mods.ctrl && !event.mods.alt => {
            cycle_section(state, tx, if event.mods.shift { -1 } else { 1 })
        }
        Key::Command('a') if !state.thread_open => {
            select_all_postings(state);
            true
        }
        Key::Enter if !state.show_help => commit_cursor(state),
        Key::Down if event.mods.shift && !event.mods.cmd && !state.thread_open => {
            select_extend_vertical(state, tx, 1)
        }
        Key::Up if event.mods.shift && !event.mods.cmd && !state.thread_open => {
            select_extend_vertical(state, tx, -1)
        }
        Key::Down if plain => vertical(state, tx, 1),
        Key::Up if plain => vertical(state, tx, -1),
        Key::PageDown if plain => page(state, tx, 1),
        Key::PageUp if plain => page(state, tx, -1),
        Key::Home if plain => edge(state, tx, true),
        Key::End if plain => edge(state, tx, false),
        Key::Left if plain => horizontal(state, -1),
        Key::Right if plain => horizontal(state, 1),
        Key::Text(ref text) if !event.mods.cmd && !event.mods.ctrl && !event.mods.alt => match text
            .as_str()
        {
            " " if !state.show_help && !event.mods.shift => {
                if state.thread_open {
                    close_thread(state)
                } else {
                    open_cursor_thread(state)
                }
            }
            "/" => {
                open_search(state, tx);
                true
            }
            "?" => {
                state.show_help = !state.show_help;
                true
            }
            "x" if !state.show_help && !state.thread_open => toggle_select_cursor(state, tx),
            "J" if !state.show_help && !state.thread_open => select_extend_vertical(state, tx, 1),
            "K" if !state.show_help && !state.thread_open => select_extend_vertical(state, tx, -1),
            "j" if !state.show_help => vertical(state, tx, 1),
            "k" if !state.show_help => vertical(state, tx, -1),
            "[" if !state.show_help && state.thread_open => step_thread(state, tx, -1),
            "]" if !state.show_help && state.thread_open => step_thread(state, tx, 1),
            "e" if !state.show_help => run_posting_action(state, PostingAction::Seen),
            "u" if !state.show_help => run_posting_action(state, PostingAction::Unseen),
            "i" if !state.show_help => {
                run_posting_action(state, PostingAction::Move(Mailbox::Imbox))
            }
            "d" if !state.show_help => {
                run_posting_action(state, PostingAction::Move(Mailbox::Feed))
            }
            "D" if !state.show_help => {
                open_drafts(state);
                true
            }
            "p" if !state.show_help => {
                run_posting_action(state, PostingAction::Move(Mailbox::PaperTrail))
            }
            "l" if !state.show_help => {
                run_posting_action(state, PostingAction::Move(Mailbox::ReplyLater))
            }
            "a" if !state.show_help => {
                run_posting_action(state, PostingAction::Move(Mailbox::SetAside))
            }
            "t" if !state.show_help => run_posting_action(state, PostingAction::Trash),
            "!" if !state.show_help => run_posting_action(state, PostingAction::Spam),
            "-" if !state.show_help => run_posting_action(state, PostingAction::Ignore),
            "+" if !state.show_help => run_posting_action(state, PostingAction::StopIgnoring),
            "z" if !state.show_help => {
                if run_posting_action(state, PostingAction::BubbleUp) {
                    tx.focus("bubble-date", false);
                    true
                } else {
                    false
                }
            }
            "r" if !state.show_help => reply_to_selection(state),
            "f" if !state.show_help => forward_selection(state),
            "n" if !state.show_help => new_message(state),
            "s" | "7" if !state.show_help => {
                toggle_screener(state);
                true
            }
            "o" if !state.show_help => ask_render(state, tx),
            "," if !state.show_help => {
                toggle_settings(state);
                true
            }
            shortcut => {
                if let Some(first) = shortcut.chars().next()
                    && let Some(mailbox) = Mailbox::from_shortcut(first)
                {
                    switch_mailbox(state, mailbox);
                    true
                } else {
                    false
                }
            }
        },
        _ => false,
    }
}

/// Keys while the Screener is on screen: arrows walk senders, `Tab` walks the
/// top sections, and letters decide (`a` approve, `x` deny, `!` spam, `c` clear,
/// `h` toggle waiting/history).
pub fn screener_key(state: &mut State, event: &KeyEvent, tx: &mut Tx, plain: bool) -> bool {
    match event.key {
        Key::Escape if plain => {
            switch_mailbox(state, state.mailbox);
            true
        }
        Key::Tab if !event.mods.cmd && !event.mods.ctrl && !event.mods.alt => {
            cycle_section(state, tx, if event.mods.shift { -1 } else { 1 })
        }
        Key::Enter if plain && state.screener.cursor.is_some() => {
            let _ = tx.open_url("https://app.hey.com/screener");
            true
        }
        Key::Down if plain => vertical(state, tx, 1),
        Key::Up if plain => vertical(state, tx, -1),
        Key::PageDown if plain => page(state, tx, 1),
        Key::PageUp if plain => page(state, tx, -1),
        Key::Home if plain => edge(state, tx, true),
        Key::End if plain => edge(state, tx, false),
        Key::Text(ref text) if !event.mods.cmd && !event.mods.ctrl && !event.mods.alt => {
            match text.as_str() {
                " " if !state.show_help && !event.mods.shift && state.screener.cursor.is_some() => {
                    let _ = tx.open_url("https://app.hey.com/screener");
                    true
                }
                "/" => {
                    open_search(state, tx);
                    true
                }
                "?" => {
                    state.show_help = !state.show_help;
                    true
                }
                "j" if !state.show_help => vertical(state, tx, 1),
                "k" if !state.show_help => vertical(state, tx, -1),
                "a" if !state.show_help => run_screener_action(state, ScreenerAction::Approve),
                "x" if !state.show_help => run_screener_action(state, ScreenerAction::Deny),
                "!" if !state.show_help => run_screener_action(state, ScreenerAction::DenySpam),
                "c" if !state.show_help => run_screener_action(state, ScreenerAction::Clear),
                "h" if !state.show_help => {
                    let tab = match state.screener.tab {
                        ScreenerTab::Waiting => ScreenerTab::History,
                        ScreenerTab::History => ScreenerTab::Waiting,
                    };
                    set_screener_tab(state, tab);
                    true
                }
                "s" | "7" if !state.show_help => {
                    toggle_screener(state);
                    true
                }
                "n" if !state.show_help => new_message(state),
                "," if !state.show_help => {
                    toggle_settings(state);
                    true
                }
                shortcut => {
                    if let Some(first) = shortcut.chars().next()
                        && let Some(mailbox) = Mailbox::from_shortcut(first)
                    {
                        switch_mailbox(state, mailbox);
                        true
                    } else {
                        false
                    }
                }
            }
        }
        _ => false,
    }
}

/// Escape puts the question away; `o` opens the thread in the browser once, `a`
/// opens it and remembers the sender. Everything else is left to the buttons.
pub fn render_ask_key(state: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    match event.key {
        Key::Escape => {
            close_render_ask(state);
            true
        }
        Key::Enter => open_render(state, tx, false),
        Key::Text(ref text) => match text.as_str() {
            "o" => open_render(state, tx, false),
            "a" => open_render(state, tx, true),
            _ => false,
        },
        _ => false,
    }
}

pub fn scroll_thread_edge(state: &mut State, tx: &mut Tx, end: bool) -> bool {
    if state.rich_view == state.selected
        && let Some(rich) = &state.rich
    {
        rich.scroll_to_edge(end);
        return true;
    }
    let Some(key) = thread_scroll_key(state) else {
        return false;
    };
    state.thread_scroll = if end { 1_000_000.0 } else { 0.0 };
    tx.scroll_to_instant(&key, 0.0, state.thread_scroll);
    tx.instant();
    true
}

/// Home and End jump to the top/bottom of an open thread or active list.
pub fn edge(state: &mut State, tx: &mut Tx, start: bool) -> bool {
    if state.screener.open {
        return set_screener_first_last(state, tx, start);
    }
    if state.thread_open {
        scroll_thread_edge(state, tx, !start)
    } else {
        set_first_last(state, tx, start)
    }
}

pub fn set_screener_first_last(state: &mut State, tx: &mut Tx, first: bool) -> bool {
    let len = state.screener.entries().len();
    if len == 0 {
        return false;
    }
    let index = if first { 0 } else { len - 1 };
    set_screener_cursor(state, tx, index);
    true
}

pub fn set_first_last(state: &mut State, tx: &mut Tx, first: bool) -> bool {
    if state.search.open {
        if state.search.results.is_empty() {
            return false;
        }
        let index = if first {
            0
        } else {
            state.search.results.len() - 1
        };
        set_search_cursor(state, tx, index);
        return true;
    }
    if state.postings.is_empty() {
        return false;
    }
    let index = if first { 0 } else { state.postings.len() - 1 };
    set_cursor(state, tx, index);
    true
}
