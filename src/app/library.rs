use super::*;

pub fn open_posting_direct(state: &mut State, posting: &Posting) -> bool {
    let Some(topic_id) = posting.topic_id else {
        return false;
    };
    state.selected = Some(topic_id);
    state.selected_subject = Some(posting.name.clone());
    state.thread_open = true;
    let subject = posting.name.clone();
    preview_thread(state, topic_id, false);
    state.selected_subject = Some(subject);
    fetch_attachments(state, topic_id, false);
    true
}

pub fn open_bundle(state: &mut State, posting_id: i64, name: String) {
    state.bundle_seq = state.bundle_seq.wrapping_add(1);
    let seq = state.bundle_seq;
    state.bundle = Some(BundleView {
        posting_id,
        name,
        postings: Vec::new(),
        cursor: None,
        loading: true,
        error: None,
    });
    let cli = state.cli.clone();
    let handle = state.handle.clone();
    std::thread::spawn(move || {
        let result = cli.bundle_view(posting_id);
        handle.update(move |state, _| {
            if state.bundle_seq != seq {
                return;
            }
            if let Some(bundle) = &mut state.bundle {
                bundle.loading = false;
                match result {
                    Ok(postings) => {
                        bundle.cursor = (!postings.is_empty()).then_some(0);
                        bundle.postings = postings;
                        bundle.error = None;
                    }
                    Err(error) => bundle.error = Some(error),
                }
            }
        });
    });
}

pub fn close_bundle(state: &mut State) {
    state.bundle = None;
    state.bundle_seq = state.bundle_seq.wrapping_add(1);
}

pub fn open_bundle_thread_at(state: &mut State, index: usize) -> bool {
    let Some(bundle) = &state.bundle else {
        return false;
    };
    let Some(posting) = bundle.postings.get(index).cloned() else {
        return false;
    };
    if let Some(bundle) = &mut state.bundle {
        bundle.cursor = Some(index);
    }
    open_posting_direct(state, &posting)
}

pub fn bundle_key(state: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(snapshot) = state.bundle.as_ref().map(|bundle| {
        (
            bundle.cursor.unwrap_or(0),
            bundle.postings.len(),
            bundle.loading,
        )
    }) else {
        return false;
    };
    let (cursor, len, _) = snapshot;
    match event.key {
        Key::Escape => {
            if state.thread_open {
                close_thread(state);
            } else {
                close_bundle(state);
            }
            true
        }
        Key::Left if state.thread_open => close_thread(state),
        Key::Right if !state.thread_open => open_bundle_thread_at(state, cursor),
        Key::Enter if !state.thread_open => open_bundle_thread_at(state, cursor),
        Key::Text(ref text)
            if text == " "
                && !state.thread_open
                && !event.mods.cmd
                && !event.mods.ctrl
                && !event.mods.alt
                && !event.mods.shift =>
        {
            open_bundle_thread_at(state, cursor)
        }
        Key::Text(ref text) if (text == "j" || text == "k") && len > 0 => {
            let delta = if text == "j" { 1 } else { -1 };
            if let Some(bundle) = &mut state.bundle {
                bundle.cursor = Some((cursor as i32 + delta).rem_euclid(len as i32) as usize);
            }
            true
        }
        Key::Down | Key::Up if len > 0 => {
            let delta = if event.key == Key::Down { 1 } else { -1 };
            if let Some(bundle) = &mut state.bundle {
                bundle.cursor = Some((cursor as i32 + delta).rem_euclid(len as i32) as usize);
            }
            let _ = tx;
            true
        }
        _ => false,
    }
}

pub fn open_library(state: &mut State, tab: LibraryTab) {
    state.screener.open = false;
    state.search.open = false;
    state.drafts_open = false;
    state.bundle = None;
    state.thread_open = false;
    close_rich(state);
    state.show_help = false;
    state.show_settings = false;
    state.show_palette = false;
    state.library.open = true;
    state.library.tab = tab;
    state.library.drill = None;
    state.library.creating = false;
    load_library_tab(state);
}

pub fn close_library(state: &mut State) {
    state.library.open = false;
    state.library.drill = None;
    state.library.creating = false;
    state.library_seq = state.library_seq.wrapping_add(1);
}

pub fn set_library_tab(state: &mut State, tab: LibraryTab) {
    if state.library.tab == tab && state.library.drill.is_none() {
        return;
    }
    state.library.tab = tab;
    state.library.drill = None;
    state.library.creating = false;
    load_library_tab(state);
}

pub fn load_library_tab(state: &mut State) {
    state.library_seq = state.library_seq.wrapping_add(1);
    let seq = state.library_seq;
    let tab = state.library.tab;
    state.library.loading = true;
    state.library.error = None;
    let cli = state.cli.clone();
    let handle = state.handle.clone();
    std::thread::spawn(move || match tab {
        LibraryTab::Labels => {
            let result = cli.labels();
            handle.update(move |state, _| {
                if state.library_seq == seq {
                    state.library.loading = false;
                    match result {
                        Ok(items) => {
                            state.library.cursor = (!items.is_empty()).then_some(0);
                            state.library.labels = items;
                        }
                        Err(error) => state.library.error = Some(error),
                    }
                }
            });
        }
        LibraryTab::Collections => {
            let result = cli.collections();
            handle.update(move |state, _| {
                if state.library_seq == seq {
                    state.library.loading = false;
                    match result {
                        Ok(items) => {
                            state.library.cursor = (!items.is_empty()).then_some(0);
                            state.library.collections = items;
                        }
                        Err(error) => state.library.error = Some(error),
                    }
                }
            });
        }
        LibraryTab::Workflows => {
            let result = cli.workflows();
            handle.update(move |state, _| {
                if state.library_seq == seq {
                    state.library.loading = false;
                    match result {
                        Ok(items) => {
                            state.library.cursor = (!items.is_empty()).then_some(0);
                            state.library.workflows = items;
                        }
                        Err(error) => state.library.error = Some(error),
                    }
                }
            });
        }
        LibraryTab::Clips => {
            let result = cli.clips();
            handle.update(move |state, _| {
                if state.library_seq == seq {
                    state.library.loading = false;
                    match result {
                        Ok(items) => {
                            state.library.cursor = (!items.is_empty()).then_some(0);
                            state.library.clips = items;
                        }
                        Err(error) => state.library.error = Some(error),
                    }
                }
            });
        }
        LibraryTab::Snippets => {
            let result = cli.snippets();
            handle.update(move |state, _| {
                if state.library_seq == seq {
                    state.library.loading = false;
                    match result {
                        Ok(items) => {
                            state.library.cursor = (!items.is_empty()).then_some(0);
                            state.library.snippets = items;
                        }
                        Err(error) => state.library.error = Some(error),
                    }
                }
            });
        }
    });
}

pub fn preload_library_state(state: &mut State) {
    let cli = state.cli.clone();
    let handle = state.handle.clone();
    let account = state.account_seq;
    std::thread::spawn(move || {
        let labels = cli.labels().unwrap_or_default();
        let collections = cli.collections().unwrap_or_default();
        let snippets = cli.snippets().unwrap_or_default();
        handle.update(move |state, _| {
            if state.account_seq == account {
                state.library.labels = labels;
                state.library.collections = collections;
                state.library.snippets = snippets;
            }
        });
    });
}

pub fn open_library_drill(state: &mut State, index: usize) -> bool {
    match state.library.tab {
        LibraryTab::Labels => {
            let Some(label) = state.library.labels.get(index).cloned() else {
                return false;
            };
            state.library.cursor = Some(index);
            state.library_seq = state.library_seq.wrapping_add(1);
            let seq = state.library_seq;
            state.library.drill = Some(LibraryDrill::Label {
                id: label.id,
                name: label.name.clone(),
                postings: Vec::new(),
                cursor: None,
                loading: true,
            });
            let cli = state.cli.clone();
            let handle = state.handle.clone();
            std::thread::spawn(move || {
                let result = cli.label_view(label.id);
                handle.update(move |state, _| {
                    if state.library_seq != seq {
                        return;
                    }
                    if let Some(LibraryDrill::Label {
                        postings,
                        cursor,
                        loading,
                        ..
                    }) = &mut state.library.drill
                    {
                        *loading = false;
                        if let Ok(items) = result {
                            *cursor = (!items.is_empty()).then_some(0);
                            *postings = items;
                        }
                    }
                });
            });
            true
        }
        LibraryTab::Collections => {
            let Some(collection) = state.library.collections.get(index).cloned() else {
                return false;
            };
            state.library.cursor = Some(index);
            state.library_seq = state.library_seq.wrapping_add(1);
            let seq = state.library_seq;
            state.library.drill = Some(LibraryDrill::Collection {
                id: collection.id,
                name: collection.name.clone(),
                postings: Vec::new(),
                cursor: None,
                loading: true,
            });
            let cli = state.cli.clone();
            let handle = state.handle.clone();
            std::thread::spawn(move || {
                let result = cli.collection_view(collection.id);
                handle.update(move |state, _| {
                    if state.library_seq != seq {
                        return;
                    }
                    if let Some(LibraryDrill::Collection {
                        postings,
                        cursor,
                        loading,
                        ..
                    }) = &mut state.library.drill
                    {
                        *loading = false;
                        if let Ok(items) = result {
                            *cursor = (!items.is_empty()).then_some(0);
                            *postings = items;
                        }
                    }
                });
            });
            true
        }
        LibraryTab::Workflows => {
            let Some(workflow) = state.library.workflows.get(index).cloned() else {
                return false;
            };
            state.library.cursor = Some(index);
            state.library_seq = state.library_seq.wrapping_add(1);
            let seq = state.library_seq;
            state.library.drill = Some(LibraryDrill::Workflow {
                workflow: workflow.clone(),
                loading: true,
            });
            let cli = state.cli.clone();
            let handle = state.handle.clone();
            std::thread::spawn(move || {
                let result = cli.workflow_view(workflow.id);
                handle.update(move |state, _| {
                    if state.library_seq != seq {
                        return;
                    }
                    if let Some(LibraryDrill::Workflow { workflow, loading }) =
                        &mut state.library.drill
                    {
                        *loading = false;
                        if let Ok(item) = result {
                            *workflow = item;
                        }
                    }
                });
            });
            true
        }
        LibraryTab::Clips | LibraryTab::Snippets => false,
    }
}

pub fn close_library_drill(state: &mut State) {
    if state.library.drill.take().is_some() {
        state.library_seq = state.library_seq.wrapping_add(1);
    }
}

pub fn open_library_thread(state: &mut State, posting: Posting) -> bool {
    open_posting_direct(state, &posting)
}

pub fn library_key(state: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    if event.key == Key::Escape {
        if state.thread_open {
            close_thread(state);
        } else if state.library.drill.is_some() {
            close_library_drill(state);
        } else {
            close_library(state);
        }
        return true;
    }
    if state.thread_open {
        return false;
    }
    if let Some(drill) = &mut state.library.drill {
        match drill {
            LibraryDrill::Label {
                postings, cursor, ..
            }
            | LibraryDrill::Collection {
                postings, cursor, ..
            } => {
                let len = postings.len();
                match event.key {
                    Key::Down | Key::Up if len > 0 => {
                        let delta = if event.key == Key::Down { 1 } else { -1 };
                        *cursor = Some(
                            ((*cursor).unwrap_or(0) as i32 + delta).rem_euclid(len as i32) as usize,
                        );
                        return true;
                    }
                    Key::Text(ref text) if (text == "j" || text == "k") && len > 0 => {
                        let delta = if text == "j" { 1 } else { -1 };
                        *cursor = Some(
                            ((*cursor).unwrap_or(0) as i32 + delta).rem_euclid(len as i32) as usize,
                        );
                        return true;
                    }
                    Key::Enter | Key::Right if len > 0 => {
                        let posting = postings.get((*cursor).unwrap_or(0)).cloned();
                        if let Some(posting) = posting {
                            return open_library_thread(state, posting);
                        }
                        return true;
                    }
                    Key::Text(ref text)
                        if text == " "
                            && len > 0
                            && !event.mods.cmd
                            && !event.mods.ctrl
                            && !event.mods.alt
                            && !event.mods.shift =>
                    {
                        let posting = postings.get((*cursor).unwrap_or(0)).cloned();
                        if let Some(posting) = posting {
                            return open_library_thread(state, posting);
                        }
                        return true;
                    }
                    _ => return false,
                }
            }
            LibraryDrill::Workflow { .. } => {}
        }
    }
    let len = match state.library.tab {
        LibraryTab::Labels => state.library.labels.len(),
        LibraryTab::Collections => state.library.collections.len(),
        LibraryTab::Workflows => state.library.workflows.len(),
        LibraryTab::Clips => state.library.clips.len(),
        LibraryTab::Snippets => state.library.snippets.len(),
    };
    match event.key {
        Key::Down | Key::Up if state.library.drill.is_none() && len > 0 => {
            let delta = if event.key == Key::Down { 1 } else { -1 };
            let current = state.library.cursor.unwrap_or(0) as i32;
            state.library.cursor = Some((current + delta).rem_euclid(len as i32) as usize);
            true
        }
        Key::Enter | Key::Right if state.library.drill.is_none() => {
            open_library_drill(state, state.library.cursor.unwrap_or(0))
        }
        Key::Text(ref text) if text == "j" && state.library.drill.is_none() && len > 0 => {
            state.library.cursor = Some((state.library.cursor.unwrap_or(0) + 1).min(len - 1));
            true
        }
        Key::Text(ref text) if text == "k" && state.library.drill.is_none() => {
            state.library.cursor = Some(state.library.cursor.unwrap_or(0).saturating_sub(1));
            true
        }
        _ => {
            let _ = tx;
            false
        }
    }
}

pub fn copy_saved_text(state: &mut State, tx: &mut Tx, text: String) {
    tx.copy(text);
    show_toast(state, "Copied".to_owned(), None);
}

pub fn delete_clip(state: &mut State, clip_id: i64) {
    let cli = state.cli.clone();
    let handle = state.handle.clone();
    std::thread::spawn(move || {
        let result = cli.clip_delete(clip_id);
        handle.update(move |state, _| match result {
            Ok(()) => {
                state.library.clips.retain(|clip| clip.id != clip_id);
                show_toast(state, "Clip deleted".to_owned(), None);
            }
            Err(error) => state.library.error = Some(error),
        });
    });
}

pub fn delete_snippet(state: &mut State, snippet_id: i64) {
    let cli = state.cli.clone();
    let handle = state.handle.clone();
    std::thread::spawn(move || {
        let result = cli.snippet_delete(snippet_id);
        handle.update(move |state, _| match result {
            Ok(()) => {
                state
                    .library
                    .snippets
                    .retain(|snippet| snippet.id != snippet_id);
                show_toast(state, "Snippet deleted".to_owned(), None);
            }
            Err(error) => state.library.error = Some(error),
        });
    });
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LabelPickerItem {
    Existing(Label),
    Create(String),
    RemoveAll,
}

pub fn label_picker_items(labels: &[Label], query: &str) -> Vec<LabelPickerItem> {
    let q = query.trim();
    if q.is_empty() {
        let mut items: Vec<LabelPickerItem> = labels
            .iter()
            .cloned()
            .map(LabelPickerItem::Existing)
            .collect();
        items.push(LabelPickerItem::RemoveAll);
        return items;
    }
    let lower = q.to_lowercase();
    let mut matching: Vec<&Label> = labels
        .iter()
        .filter(|label| label.name.to_lowercase().contains(&lower))
        .collect();
    matching.sort_by_key(|label| usize::from(!label.name.to_lowercase().starts_with(&lower)));
    let mut items: Vec<LabelPickerItem> = matching
        .into_iter()
        .cloned()
        .map(LabelPickerItem::Existing)
        .collect();
    if !labels
        .iter()
        .any(|label| label.name.trim().eq_ignore_ascii_case(q))
    {
        items.push(LabelPickerItem::Create(q.to_owned()));
    }
    items
}

pub fn execute_label_picker_item(state: &mut State, item: LabelPickerItem) {
    match item {
        LabelPickerItem::Existing(label) => submit_label_add(state, label.id, label.name),
        LabelPickerItem::Create(_) => submit_label_create(state),
        LabelPickerItem::RemoveAll => submit_label_remove_all(state),
    }
}

pub fn label_prompt_key(state: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    if event.key == Key::Escape {
        close_label_prompt(state);
        return true;
    }
    let items = label_picker_items(&state.library.labels, &state.label_new_name.text);
    if items.is_empty() {
        return false;
    }
    match event.key {
        Key::Down => {
            state.label_cursor = (state.label_cursor + 1) % items.len();
            true
        }
        Key::Up => {
            state.label_cursor = (state.label_cursor + items.len() - 1) % items.len();
            true
        }
        Key::Enter => {
            let item = items[state.label_cursor.min(items.len() - 1)].clone();
            execute_label_picker_item(state, item);
            true
        }
        _ => {
            let _ = tx;
            false
        }
    }
}

pub fn open_label_prompt(state: &mut State) {
    let ids = if !state.thread_open && !state.selected_ids.is_empty() {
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
    state.label_prompt = Some(ids);
    state.label_cursor = 0;
    state.label_new_name.clear();
    state.label_error = None;
}

pub fn close_label_prompt(state: &mut State) {
    state.label_prompt = None;
    state.label_new_name.clear();
    state.label_error = None;
}

pub fn submit_label_add(state: &mut State, label_id: i64, label_name: String) {
    let Some(ids) = state.label_prompt.take() else {
        return;
    };
    state.label_new_name.clear();
    state.label_error = None;
    state.selected_ids.clear();
    let cli = state.cli.clone();
    let handle = state.handle.clone();
    std::thread::spawn(move || {
        let result = cli.label_add(&ids, label_id);
        handle.update(move |state, _| match result {
            Ok(()) => show_toast(state, format!("Added label {label_name}"), None),
            Err(error) => state.error = Some(error),
        });
    });
}

pub fn submit_label_create(state: &mut State) {
    let name = state.label_new_name.text.trim().to_owned();
    if name.is_empty() {
        state.label_error = Some("Name the label".to_owned());
        return;
    }
    let Some(ids) = state.label_prompt.take() else {
        return;
    };
    state.label_new_name.clear();
    state.label_error = None;
    state.selected_ids.clear();
    let cli = state.cli.clone();
    let handle = state.handle.clone();
    std::thread::spawn(move || {
        let result = cli.label_create(&name, &ids);
        let labels = cli.labels().unwrap_or_default();
        handle.update(move |state, _| match result {
            Ok(()) => {
                state.library.labels = labels;
                show_toast(state, "Label created".to_owned(), None);
            }
            Err(error) => state.error = Some(error),
        });
    });
}

pub fn submit_label_remove_all(state: &mut State) {
    let Some(ids) = state.label_prompt.take() else {
        return;
    };
    state.label_new_name.clear();
    state.label_error = None;
    state.selected_ids.clear();
    let cli = state.cli.clone();
    let handle = state.handle.clone();
    std::thread::spawn(move || {
        let result = cli.label_remove(&ids, "all");
        handle.update(move |state, _| match result {
            Ok(()) => show_toast(state, "Labels removed".to_owned(), None),
            Err(error) => state.error = Some(error),
        });
    });
}

pub fn open_clip_prompt(state: &mut State) {
    let Some(entry) = state.thread.last() else {
        return;
    };
    state.clip_prompt = Some(entry.id);
    state.clip_content.clear();
    state.clip_error = None;
}

pub fn close_clip_prompt(state: &mut State) {
    state.clip_prompt = None;
    state.clip_content.clear();
    state.clip_error = None;
}

pub fn submit_clip(state: &mut State) {
    let Some(entry_id) = state.clip_prompt.take() else {
        return;
    };
    let content = state.clip_content.text.trim().to_owned();
    if content.is_empty() {
        state.clip_error = Some("Write or paste the clipped passage".to_owned());
        state.clip_prompt = Some(entry_id);
        return;
    }
    state.clip_content.clear();
    state.clip_error = None;
    let cli = state.cli.clone();
    let handle = state.handle.clone();
    std::thread::spawn(move || {
        let result = cli.clip_create(entry_id, &content);
        handle.update(move |state, _| match result {
            Ok(()) => show_toast(state, "Clip saved".to_owned(), None),
            Err(error) => state.error = Some(error),
        });
    });
}

pub fn add_current_to_collection(state: &mut State, collection_id: i64, name: String) {
    let Some(topic_id) = state
        .selected
        .or_else(|| current_posting(state).and_then(|p| p.topic_id))
    else {
        return;
    };
    let cli = state.cli.clone();
    let handle = state.handle.clone();
    std::thread::spawn(move || {
        let result = cli.collection_add(&[topic_id], collection_id);
        handle.update(move |state, _| match result {
            Ok(()) => show_toast(state, format!("Added to {name}"), None),
            Err(error) => state.error = Some(error),
        });
    });
}

pub fn toggle_library_creating(state: &mut State) {
    state.library.creating = !state.library.creating;
    state.library.create_name.clear();
    state.library.create_body.clear();
}

pub fn submit_library_create(state: &mut State) {
    let name = state.library.create_name.text.trim().to_owned();
    let body = state.library.create_body.text.trim().to_owned();
    if name.is_empty() {
        state.library.error = Some("Name it first".to_owned());
        return;
    }
    let tab = state.library.tab;
    let cli = state.cli.clone();
    let handle = state.handle.clone();
    std::thread::spawn(move || {
        let result = match tab {
            LibraryTab::Collections => {
                cli.collection_create(&name, (!body.is_empty()).then_some(body.as_str()))
            }
            LibraryTab::Snippets => cli.snippet_create(&name, &body),
            _ => Ok(()),
        };
        handle.update(move |state, _| match result {
            Ok(()) => {
                state.library.creating = false;
                state.library.create_name.clear();
                state.library.create_body.clear();
                load_library_tab(state);
                show_toast(state, "Created".to_owned(), None);
            }
            Err(error) => state.library.error = Some(error),
        });
    });
}
