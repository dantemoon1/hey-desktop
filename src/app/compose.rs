use super::*;

pub fn drop_draft_attachments(state: &mut State, paths: &[PathBuf]) {
    state.draft_drop_hover = false;
    if state
        .draft
        .as_ref()
        .is_none_or(|d| !d.kind.supports_attachments() || d.sending)
    {
        return;
    }
    let files: Vec<PathBuf> = paths.iter().filter(|p| p.is_file()).cloned().collect();
    if !files.is_empty() {
        add_draft_attachments(&mut state.draft_attachments, files);
        if let Some(d) = &mut state.draft
            && d.error.as_deref() == Some("Folders cannot be attached")
        {
            d.error = None;
        }
    } else if !paths.is_empty()
        && let Some(d) = &mut state.draft
    {
        d.error = Some("Folders cannot be attached".into());
    }
}

pub fn match_contacts(
    contacts: &[Contact],
    postings: &[Posting],
    field_text: &str,
) -> Vec<Contact> {
    let token = field_text.rsplit(',').next().unwrap_or("").trim();
    if token.is_empty() {
        return Vec::new();
    }
    let used: Vec<String> = field_text
        .rsplit_once(',')
        .map(|(p, _)| p)
        .unwrap_or("")
        .split(',')
        .map(|v| v.trim().to_lowercase())
        .collect();
    let mut pool: Vec<Contact> = Vec::new();
    for c in contacts
        .iter()
        .cloned()
        .chain(postings.iter().filter_map(|p| {
            p.sender_email().map(|e| Contact {
                name: Some(p.sender()),
                email_address: e,
            })
        }))
    {
        let key = c.email_address.to_lowercase();
        if used.contains(&key)
            || pool
                .iter()
                .any(|x: &Contact| x.email_address.eq_ignore_ascii_case(&c.email_address))
        {
            continue;
        }
        pool.push(c)
    }
    let t = token.to_lowercase();
    let mut ranked: Vec<(usize, Contact)> = pool
        .into_iter()
        .filter_map(|c| {
            let name = c.name.clone().unwrap_or_default().to_lowercase();
            let email = c.email_address.to_lowercase();
            if name.starts_with(&t) || email.starts_with(&t) {
                Some((0, c))
            } else if name.contains(&t) || email.contains(&t) {
                Some((1, c))
            } else {
                None
            }
        })
        .collect();
    ranked.sort_by_key(|(r, c)| (*r, c.email_address.clone()));
    ranked.into_iter().take(5).map(|(_, c)| c).collect()
}

pub fn apply_contact_suggestion(field_text: &str, email: &str) -> String {
    field_text
        .rsplit_once(',')
        .map(|(p, _)| format!("{}, {}", p.trim(), email))
        .unwrap_or_else(|| email.to_owned())
}

pub fn add_draft_attachments(list: &mut Vec<DraftAttachment>, paths: Vec<PathBuf>) {
    for path in paths {
        if list.iter().any(|item| item.path == path) {
            continue;
        }
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("attachment")
            .to_owned();
        let byte_size = std::fs::metadata(&path).ok().map(|meta| meta.len());
        list.push(DraftAttachment {
            path,
            name,
            byte_size,
        });
    }
}

pub fn pick_draft_attachments(state: &mut State, tx: &mut Tx) {
    if state
        .draft
        .as_ref()
        .is_none_or(|draft| !draft.kind.supports_attachments() || draft.sending)
    {
        return;
    }
    let options = rune::FileDialogOptions {
        title: "Attach Files".to_owned(),
        ..Default::default()
    };
    tx.open_files(options, |state: &mut State, result, _| {
        if let Ok(Some(paths)) = result {
            add_draft_attachments(&mut state.draft_attachments, paths);
        }
    });
}

pub fn remove_draft_attachment(state: &mut State, index: usize) {
    if state.draft.as_ref().is_some_and(|draft| draft.sending) {
        return;
    }
    if index < state.draft_attachments.len() {
        state.draft_attachments.remove(index);
    }
}

pub fn total_draft_count(state: &State) -> usize {
    state.local_drafts.len() + state.server_drafts.len()
}

pub fn draft_entries(state: &State) -> Vec<DraftEntry> {
    state
        .local_drafts
        .iter()
        .cloned()
        .map(DraftEntry::Local)
        .chain(state.server_drafts.iter().cloned().map(DraftEntry::Server))
        .collect()
}

pub fn refresh_drafts(state: &mut State) {
    state.drafts_loading = true;
    state.drafts_error = None;
    state.drafts_seq = state.drafts_seq.wrapping_add(1);
    let seq = state.drafts_seq;
    let account = state.account_seq;
    if let Some(cache) = &state.cache {
        state.local_drafts = cache.list_drafts()
    }
    let cli = state.cli.clone();
    let handle = state.handle.clone();
    std::thread::spawn(move || {
        let r = cli.draft_list();
        handle.update(move |state, _| {
            if state.drafts_seq == seq && state.account_seq == account {
                state.drafts_loading = false;
                match r {
                    Ok(v) => state.server_drafts = v,
                    Err(e) => state.drafts_error = Some(e),
                }
            }
        })
    });
}

pub fn open_drafts(state: &mut State) {
    state.library.open = false;
    state.library.drill = None;
    state.bundle = None;
    state.selected_ids.clear();
    state.screener.open = false;
    state.search.open = false;
    state.thread_open = false;
    state.show_help = false;
    state.show_settings = false;
    state.show_palette = false;
    state.drafts_open = true;
    state.drafts_cursor = Some(0);
    refresh_drafts(state)
}

pub fn close_drafts(state: &mut State) {
    state.drafts_open = false;
    state.drafts_cursor = None
}

pub fn open_draft_entry(state: &mut State, index: usize) -> bool {
    let entries = draft_entries(state);
    let Some(entry) = entries.get(index) else {
        return false;
    };
    match entry {
        DraftEntry::Local(d) => {
            let kind = if d.key == "new" {
                DraftKind::New
            } else if let Some(id) = d.key.strip_prefix("reply:").and_then(|v| v.parse().ok()) {
                DraftKind::Reply { topic_id: id }
            } else if let Some(id) = d.key.strip_prefix("forward:").and_then(|v| v.parse().ok()) {
                DraftKind::Forward { topic_id: id }
            } else {
                DraftKind::New
            };
            if !open_draft(state, kind) {
                return false;
            }
            state.draft_to.replace_text(d.recipient.clone());
            state.draft_subject.replace_text(d.subject.clone());
            state.draft_body.replace_text(d.body.clone());
            state.draft_key = Some(d.key.clone())
        }
        DraftEntry::Server(d) => {
            if !open_draft(state, DraftKind::New) {
                return false;
            }
            state.draft_to.replace_text(d.to.join(", "));
            state.draft_cc.replace_text(d.cc.join(", "));
            state.draft_bcc.replace_text(d.bcc.join(", "));
            state.draft_subject.replace_text(d.subject.clone());
            state.draft_body.replace_text(d.body.clone());
            state.draft_server_id = Some(d.id);
            state.draft_show_cc = !d.cc.is_empty() || !d.bcc.is_empty()
        }
    };
    sync_draft_snapshot(state);
    if let Some(DraftEntry::Server(d)) = entries.get(index).cloned()
        && d.body.is_empty()
    {
        let id = d.id;
        let account = state.account_seq;
        let cli = state.cli.clone();
        let handle = state.handle.clone();
        std::thread::spawn(move || {
            if let Ok(full) = cli.draft_show(id) {
                handle.update(move |state, _| {
                    if state.account_seq == account && state.draft_server_id == Some(id) {
                        state.draft_to.replace_text(full.to.join(", "));
                        state.draft_cc.replace_text(full.cc.join(", "));
                        state.draft_bcc.replace_text(full.bcc.join(", "));
                        state.draft_subject.replace_text(full.subject);
                        state.draft_body.replace_text(full.body);
                        state.draft_show_cc = !full.cc.is_empty() || !full.bcc.is_empty();
                        sync_draft_snapshot(state);
                    }
                })
            }
        });
    }
    state.drafts_open = false;
    true
}

pub fn delete_draft_entry(state: &mut State, index: usize) {
    let entries = draft_entries(state);
    match entries.get(index) {
        Some(DraftEntry::Local(d)) => {
            if let Some(c) = &state.cache {
                c.delete_draft(&d.key)
            }
            state.local_drafts.retain(|x| x.key != d.key);
            show_toast(state, "Draft deleted".into(), None)
        }
        Some(DraftEntry::Server(d)) => {
            let id = d.id;
            let cli = state.cli.clone();
            state.server_drafts.retain(|x| x.id != id);
            std::thread::spawn(move || {
                let _ = cli.draft_delete(id);
            });
            show_toast(state, "Draft deleted".into(), None)
        }
        None => {}
    }
    let len = total_draft_count(state);
    state.drafts_cursor = if len == 0 {
        None
    } else {
        Some(state.drafts_cursor.unwrap_or(0).min(len - 1))
    };
}

/// Opens the writer. A reply and a forward need a thread on screen; a new message
/// does not.
pub fn reset_compose_transient(state: &mut State) {
    state.draft_cc.clear();
    state.draft_bcc.clear();
    state.draft_show_cc = false;
    state.draft_from = None;
    state.draft_drop_hover = false;
    state.draft_ac_field = None;
    state.draft_ac_cursor = 0;
    state.draft_ac_dismissed = false;
    state.draft_server_id = None;
    state.draft_attachments.clear();
}

pub fn sync_draft_snapshot(state: &mut State) {
    state.draft_snapshot = (
        state.draft_to.text.clone(),
        state.draft_cc.text.clone(),
        state.draft_bcc.text.clone(),
        state.draft_subject.text.clone(),
        state.draft_body.text.clone(),
    )
}

#[derive(Debug, PartialEq, Eq)]
pub enum AutocompleteStep {
    Move(isize),
    Accept(String),
    Dismiss,
    Ignore,
}

pub fn autocomplete_key_step(
    text: &str,
    email: &str,
    _cursor: usize,
    len: usize,
    event: &KeyEvent,
) -> AutocompleteStep {
    if len == 0 {
        return AutocompleteStep::Ignore;
    }
    match event.key {
        Key::Down => AutocompleteStep::Move(1),
        Key::Up => AutocompleteStep::Move(-1),
        Key::Enter if !event.mods.cmd => {
            AutocompleteStep::Accept(apply_contact_suggestion(text, email))
        }
        Key::Tab => AutocompleteStep::Accept(apply_contact_suggestion(text, email)),
        Key::Escape => AutocompleteStep::Dismiss,
        _ => AutocompleteStep::Ignore,
    }
}

pub fn draft_recipient_key(state: &mut State, event: &KeyEvent, field: RecipientField) -> bool {
    if state.draft_ac_dismissed || state.draft_ac_field != Some(field) {
        return false;
    }
    let text = match field {
        RecipientField::To => state.draft_to.text.clone(),
        RecipientField::Cc => state.draft_cc.text.clone(),
        RecipientField::Bcc => state.draft_bcc.text.clone(),
    };
    let suggestions = match_contacts(&state.contacts, &state.postings, &text);
    if suggestions.is_empty() {
        return false;
    }
    let index = state.draft_ac_cursor.min(suggestions.len() - 1);
    match autocomplete_key_step(
        &text,
        &suggestions[index].email_address,
        state.draft_ac_cursor,
        suggestions.len(),
        event,
    ) {
        AutocompleteStep::Move(delta) => {
            state.draft_ac_cursor = (state.draft_ac_cursor as isize + delta)
                .rem_euclid(suggestions.len() as isize)
                as usize;
            true
        }
        AutocompleteStep::Accept(applied) => {
            match field {
                RecipientField::To => state.draft_to.replace_text(applied),
                RecipientField::Cc => state.draft_cc.replace_text(applied),
                RecipientField::Bcc => state.draft_bcc.replace_text(applied),
            };
            state.draft_ac_dismissed = true;
            true
        }
        AutocompleteStep::Dismiss => {
            state.draft_ac_dismissed = true;
            true
        }
        AutocompleteStep::Ignore => false,
    }
}

pub fn open_draft(state: &mut State, kind: DraftKind) -> bool {
    if state.draft.is_some() {
        return true;
    }
    if let DraftKind::Reply { topic_id } | DraftKind::Forward { topic_id } = kind
        && state.selected != Some(topic_id)
    {
        return false;
    }
    state.show_help = false;
    state.show_palette = false;
    state.draft_prompt = false;
    reset_compose_transient(state);
    if kind == DraftKind::New {
        state.draft_from = state
            .senders
            .iter()
            .find(|s| s.default)
            .or_else(|| state.senders.first())
            .map(|s| s.email.clone())
    }

    let key = kind.key();
    let saved = state.cache.as_ref().and_then(|cache| cache.draft(&key));
    state.draft_saved = saved.is_some();
    if let Some(saved) = &saved {
        state.draft_to.replace_text(saved.recipient.clone());
        state.draft_subject.replace_text(saved.subject.clone());
        state.draft_body.replace_text(saved.body.clone());
    } else {
        state.draft_to.clear();
        state.draft_cc.clear();
        state.draft_bcc.clear();
        state.draft_subject.clear();
        state.draft_body.clear();
    }
    sync_draft_snapshot(state);
    state.draft_key = Some(key);
    state.draft_recipient_hint = None;
    if let DraftKind::Reply { topic_id } = kind {
        let cli = state.cli.clone();
        let handle = state.handle.clone();
        std::thread::spawn(move || {
            let Ok(envelope) = cli.reply_envelope(topic_id) else {
                return;
            };
            let mut parts = Vec::new();
            if let Some(from) = envelope.from {
                parts.push(format!(
                    "From: {}",
                    if from.name.trim().is_empty() {
                        from.email_address
                    } else {
                        format!("{} <{}>", from.name, from.email_address)
                    }
                ));
            }
            if !envelope.to.is_empty() {
                parts.push(format!("To: {}", envelope.to.join(", ")));
            }
            if !envelope.cc.is_empty() {
                parts.push(format!("Cc: {}", envelope.cc.join(", ")));
            }
            let hint = parts.join("   ");
            handle.update(move |state, _| {
                if state.draft.as_ref().is_some_and(|draft| draft.kind == kind) {
                    state.draft_recipient_hint = Some(hint);
                }
            });
        });
    }
    state.draft = Some(Draft {
        kind,
        sending: false,
        error: None,
    });
    true
}

/// The draft for the thread on screen, or nothing when there is no thread to answer.
pub fn reply_to_selection(state: &mut State) -> bool {
    match state.selected {
        Some(topic_id) => open_draft(state, DraftKind::Reply { topic_id }),
        None => false,
    }
}

pub fn forward_selection(state: &mut State) -> bool {
    match state.selected {
        Some(topic_id) => open_draft(state, DraftKind::Forward { topic_id }),
        None => false,
    }
}

pub fn new_message(state: &mut State) -> bool {
    open_draft(state, DraftKind::New)
}

pub fn close_draft(state: &mut State) {
    // A send in flight owns the sheet until the CLI answers; closing it would
    // lose the result and could let a second draft race the first.
    if state.draft.as_ref().is_some_and(|draft| draft.sending) {
        return;
    }
    if draft_is_dirty(state) {
        state.draft_prompt = true;
        return;
    }
    state.draft = None;
    state.draft_key = None;
    state.draft_saved = false;
    state.draft_prompt = false;
    state.draft_recipient_hint = None;
    reset_compose_transient(state);
    if let Some(cache) = &state.cache {
        state.local_drafts = cache.list_drafts()
    }
}

pub fn draft_content_dirty(
    current: &(String, String, String, String, String),
    snapshot: &(String, String, String, String, String),
    has_attachments: bool,
) -> bool {
    current != snapshot || has_attachments
}

pub fn draft_is_dirty(state: &State) -> bool {
    let current = (
        state.draft_to.text.clone(),
        state.draft_cc.text.clone(),
        state.draft_bcc.text.clone(),
        state.draft_subject.text.clone(),
        state.draft_body.text.clone(),
    );
    draft_content_dirty(
        &current,
        &state.draft_snapshot,
        !state.draft_attachments.is_empty(),
    )
}

/// Saves the open sheet locally and puts it away.
pub fn save_draft_and_close(state: &mut State) {
    let kind = state.draft.as_ref().map(|draft| draft.kind);
    let to = state.draft_to.text.trim().to_owned();
    let subject = state.draft_subject.text.trim().to_owned();
    let cc = state.draft_cc.text.trim().to_owned();
    let bcc = state.draft_bcc.text.trim().to_owned();
    let from = state.draft_from.clone();
    let body = state.draft_body.text.clone();
    if let (Some(key), Some(cache)) = (state.draft_key.as_deref(), state.cache.as_ref()) {
        let _ = cache.save_draft(key, &to, &subject, &body);
    }
    state.draft = None;
    state.draft_key = None;
    state.draft_saved = false;
    state.draft_prompt = false;
    state.draft_recipient_hint = None;
    reset_compose_transient(state);
    if let Some(cache) = &state.cache {
        state.local_drafts = cache.list_drafts()
    }
    show_toast(state, "Draft saved".to_owned(), None);

    // Mirror new messages and replies into HEY's own drafts when the CLI can.
    // Forward drafts have no CLI path, so they stay local.
    if let Some(kind) = kind {
        let cli = state.cli.clone();
        let handle = state.handle.clone();
        std::thread::spawn(move || {
            let result = match kind {
                DraftKind::Reply { topic_id } => cli.save_reply_draft(topic_id, &cc, &bcc, &body),
                DraftKind::New => {
                    cli.save_compose_draft(&to, &cc, &bcc, from.as_deref(), &subject, &body)
                }
                DraftKind::Forward { .. } => return,
            };
            match result {
                Ok(()) => handle.update(|state, _| refresh_drafts(state)),
                Err(error) => handle.update(move |state, _| {
                    show_toast(
                        state,
                        format!("Saved locally; HEY draft failed: {error}"),
                        None,
                    );
                }),
            }
        });
    }
}

/// Throws away the open sheet and its saved copy.
pub fn discard_draft(state: &mut State) {
    if let (Some(key), Some(cache)) = (state.draft_key.as_deref(), state.cache.as_ref()) {
        cache.delete_draft(key);
    }
    state.draft = None;
    state.draft_key = None;
    state.draft_saved = false;
    state.draft_prompt = false;
    state.draft_recipient_hint = None;
    if let Some(id) = state.draft_server_id {
        let cli = state.cli.clone();
        std::thread::spawn(move || {
            let _ = cli.draft_delete(id);
        });
        state.server_drafts.retain(|d| d.id != id)
    }
    reset_compose_transient(state);
    if let Some(cache) = &state.cache {
        state.local_drafts = cache.list_drafts()
    }
}

pub fn cancel_discard(state: &mut State) {
    state.draft_prompt = false;
}

/// Hands the draft to the CLI. What the reader wrote is taken as it stands: the
/// fields are trimmed, and an empty message or address is refused before anything
/// leaves the machine.
pub(crate) fn send_draft(state: &mut State) -> bool {
    let Some(draft) = &mut state.draft else {
        return false;
    };
    if draft.sending {
        return true;
    }

    let kind = draft.kind;
    let to = state.draft_to.text.trim().to_owned();
    let subject = state.draft_subject.text.trim().to_owned();
    let cc = state.draft_cc.text.trim().to_owned();
    let bcc = state.draft_bcc.text.trim().to_owned();
    let from = state.draft_from.clone();
    let body = state.draft_body.text.trim().to_owned();

    let refusal = if body.is_empty() {
        Some("Write something first.")
    } else if draft.wants_recipient() && to.is_empty() {
        Some("Add a recipient.")
    } else if draft.wants_subject() && subject.is_empty() {
        Some("Add a subject.")
    } else {
        None
    };
    if let Some(refusal) = refusal {
        if let Some(draft) = &mut state.draft {
            draft.error = Some(refusal.to_owned());
        }
        return true;
    }

    let server_draft_id = state.draft_server_id;
    let attachments: Vec<PathBuf> = state
        .draft_attachments
        .iter()
        .map(|item| item.path.clone())
        .collect();
    let cli = state.cli.clone();
    let handle = state.handle.clone();
    let account_seq = state.account_seq;
    if let Some(draft) = &mut state.draft {
        draft.sending = true;
        draft.error = None;
    }
    std::thread::spawn(move || {
        let result = match kind {
            DraftKind::Reply { topic_id } => cli.reply(topic_id, &cc, &bcc, &body, &attachments),
            DraftKind::Forward { topic_id } => cli.forward(topic_id, &to, &cc, &bcc, &body),
            DraftKind::New => cli.compose(
                &to,
                &cc,
                &bcc,
                from.as_deref(),
                &subject,
                &body,
                &attachments,
            ),
        };
        if let (Ok(()), Some(id)) = (&result, server_draft_id) {
            let _ = cli.draft_delete(id);
        }

        handle.update(move |state, _| {
            if state.account_seq != account_seq {
                return;
            }
            match result {
                Ok(()) => {
                    if let (Some(key), Some(cache)) =
                        (state.draft_key.as_deref(), state.cache.as_ref())
                    {
                        cache.delete_draft(key);
                    }
                    state.draft = None;
                    reset_compose_transient(state);
                    state.draft_key = None;
                    state.draft_saved = false;
                    if let Some(id) = server_draft_id {
                        state.server_drafts.retain(|d| d.id != id)
                    }
                    if let Some(cache) = &state.cache {
                        state.local_drafts = cache.list_drafts()
                    }
                    state.draft_recipient_hint = None;
                    state.draft_to.clear();
                    state.draft_subject.clear();
                    state.draft_body.clear();
                    state.draft_attachments.clear();
                    // The sent message is part of the thread now.
                    if let Some(topic_id) = draft_topic(kind)
                        && state.selected == Some(topic_id)
                    {
                        preview_thread(state, topic_id, true);
                    }
                }
                Err(error) => {
                    if let Some(draft) = &mut state.draft {
                        draft.sending = false;
                        draft.error = Some(error);
                    }
                }
            }
        });
    });
    true
}

pub fn draft_topic(kind: DraftKind) -> Option<i64> {
    match kind {
        DraftKind::Reply { topic_id } | DraftKind::Forward { topic_id } => Some(topic_id),
        DraftKind::New => None,
    }
}
