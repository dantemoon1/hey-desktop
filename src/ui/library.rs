use super::*;

pub(crate) fn drafts_view(state: &State, k: &'static Kit, titlebar_inset: f32) -> El {
    let c = &k.c;
    let entries = crate::draft_entries(state);
    let rows: Vec<El> = entries
        .iter()
        .enumerate()
        .map(|(i, d)| {
            let sel = state.drafts_cursor == Some(i);
            let recipient = d.recipient_display();
            let subject = d.subject_display();
            let mut r = row()
                .key(format!("draft-row-{i}"))
                .w_full()
                .h(38.0)
                .pl(LIST_LEFT_GUTTER)
                .pr(20.0)
                .gap(12.0)
                .center_y()
                .child(
                    text(if recipient.is_empty() {
                        "No recipient".into()
                    } else {
                        recipient.clone()
                    })
                    .font(if sel { k.ty.ui_medium } else { k.ty.ui })
                    .color(if recipient.is_empty() {
                        c.text_faint
                    } else if sel {
                        c.text_strong
                    } else {
                        c.text_weak
                    })
                    .w(168.0)
                    .truncate(),
                )
                .child(
                    text(if subject.is_empty() {
                        "No subject".into()
                    } else {
                        subject.clone()
                    })
                    .font(k.ty.ui_medium)
                    .color(if subject.is_empty() {
                        c.text_faint
                    } else {
                        c.text_strong
                    })
                    .max_w(420.0)
                    .truncate(),
                )
                .child(
                    text(d.snippet())
                        .font(k.ty.ui)
                        .color(c.text_faint)
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate(),
                )
                .child(
                    text(d.source_label())
                        .font(k.ty.small)
                        .color(c.text_faint)
                        .shrink(),
                );
            if sel {
                r = r
                    .fill(c.layer_01)
                    .border_sides([0.0, 0.0, 0.0, 2.0], c.text_strong)
                    .child(
                        ghost_icon_button(
                            k,
                            format!("draft-delete-{i}"),
                            "Delete draft",
                            &icons::OUTLINE_TRASH,
                            13.0,
                            false,
                        )
                        .help("Delete draft")
                        .on_press(move |state: &mut State| delete_draft_entry(state, i)),
                    );
            }
            r = r.child(
                text(d.date().map(|v| format_date(Some(&v))).unwrap_or_default())
                    .font(k.ty.small)
                    .color(c.text_faint)
                    .w(68.0),
            );
            k.interactive(r.on_press(move |state: &mut State| {
                let _ = open_draft_entry(state, i);
            }))
        })
        .collect();
    let count = entries.len();
    let body = if entries.is_empty() {
        col()
            .w_full()
            .grow(1.0)
            .center()
            .gap(8.0)
            .child(
                el().role("image")
                    .label("HEY")
                    .size(40.0, 40.0)
                    .pixels_fit(brand::dithered_hand(), SurfaceFit::Fit)
                    .image_filter(ImageFilter::Nearest)
                    .pixels_tint(c.text_faint.alpha(0.6)),
            )
            .child(text("No drafts").font(k.ty.ui).color(c.text_faint))
    } else {
        col()
            .key("drafts-rows")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .children(rows)
    };
    let mut canvas = col()
        .key("drafts-canvas")
        .w_full()
        .h_full()
        .child(unified_top_bar(state, k, titlebar_inset))
        .child(
            row()
                .key("drafts-header")
                .h(34.0)
                .pl(LIST_LEFT_GUTTER)
                .pr(20.0)
                .center_y()
                .border_sides([0.0, 0.0, 1.0, 0.0], c.border_muted)
                .child(
                    text(if count == 1 {
                        "1 draft".into()
                    } else {
                        format!("{count} drafts")
                    })
                    .font(k.ty.small)
                    .color(c.text_faint),
                ),
        );
    if let Some(error) = &state.drafts_error {
        canvas = canvas.child(error_banner(error, k))
    }
    canvas.child(body)
}

pub(crate) fn library_empty(label: &str, k: &'static Kit) -> El {
    let c = &k.c;
    let hand_ratio = brand::HAND_W as f32 / brand::HAND_H as f32;
    col()
        .w_full()
        .grow(1.0)
        .center()
        .gap(12.0)
        .child(
            el().role("none")
                .w(40.0)
                .aspect_ratio(hand_ratio)
                .pixels_fit(brand::dithered_hand(), SurfaceFit::Fit)
                .image_filter(ImageFilter::Nearest)
                .pixels_tint(c.text_faint.alpha(0.6)),
        )
        .child(text(label).font(k.ty.ui).color(c.text_faint))
}

pub(crate) fn library_shell(
    state: &State,
    k: &'static Kit,
    titlebar_inset: f32,
    subbar: El,
    body: El,
) -> El {
    let c = &k.c;
    let mut page = col()
        .key("library-canvas")
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .fill(c.page)
        .child(unified_top_bar(state, k, titlebar_inset))
        .child(subbar);
    if let Some(error) = &state.library.error {
        page = page.child(error_banner(error, k));
    }
    page.child(body)
}

pub(crate) fn library_tab_button(tab: LibraryTab, active: bool, k: &'static Kit) -> El {
    let c = &k.c;
    k.interactive(
        el().key(format!("library-tab-{}", tab.name().to_lowercase()))
            .role("button")
            .label(tab.name())
            .h_full()
            .px(2.0)
            .center()
            .border_sides(
                [0.0, 0.0, if active { 1.5 } else { 0.0 }, 0.0],
                c.text_strong,
            )
            .child(
                text(tab.name())
                    .font(if active {
                        k.ty.small_medium
                    } else {
                        k.ty.small
                    })
                    .color(if active { c.text_strong } else { c.text_faint }),
            )
            .on_press(move |state: &mut State| set_library_tab(state, tab)),
    )
}

pub(crate) fn library_posting_row(
    posting: &crate::hey::Posting,
    index: usize,
    selected: bool,
    k: &'static Kit,
) -> El {
    let c = &k.c;
    let posting = posting.clone();
    let subject = if posting.name.trim().is_empty() {
        "No subject"
    } else {
        posting.name.trim()
    };
    k.interactive(
        row()
            .key(format!("library-posting-{}-{index}", posting.id))
            .role("listitem")
            .label(subject)
            .w_full()
            .h(LIST_ROW_HEIGHT)
            .shrink()
            .pl(LIST_LEFT_GUTTER)
            .pr(20.0)
            .center_y()
            .gap(12.0)
            .fill(if selected { c.layer_01 } else { c.page })
            .border_sides(
                [0.0, 0.0, 0.0, if selected { 2.0 } else { 0.0 }],
                c.text_strong,
            )
            .child(
                text(posting.sender())
                    .font(k.ty.ui_medium)
                    .color(c.text_strong)
                    .w(168.0)
                    .shrink()
                    .truncate(),
            )
            .child(
                text(subject)
                    .font(k.ty.ui)
                    .color(c.text_base)
                    .grow(1.0)
                    .min_w(0.0)
                    .truncate(),
            )
            .child(
                text(format_date(posting.created_at.as_deref()))
                    .font(k.ty.small)
                    .color(c.text_faint)
                    .w(68.0)
                    .shrink(),
            )
            .on_press(move |state: &mut State| {
                let _ = open_library_thread(state, posting.clone());
            }),
    )
}

pub(crate) fn bundle_view(state: &State, k: &'static Kit, titlebar_inset: f32) -> El {
    let c = &k.c;
    let Some(bundle) = &state.bundle else {
        return col().key("bundle-empty").grow(1.0).fill(c.page);
    };
    let subbar = row()
        .key("bundle-subbar")
        .w_full()
        .h(36.0)
        .shrink()
        .pl(LIST_LEFT_GUTTER)
        .pr(20.0)
        .center_y()
        .gap(10.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], c.border_muted)
        .child(
            k.interactive(
                row()
                    .key("bundle-back")
                    .role("button")
                    .label("Back")
                    .h(24.0)
                    .px(6.0)
                    .center_y()
                    .gap(5.0)
                    .radius(k.radius.sm)
                    .child(icon(&icons::ARROW_LEFT, 12.0).color(c.text_muted))
                    .child(
                        text(state.mailbox.name())
                            .font(k.ty.small)
                            .color(c.text_muted),
                    )
                    .on_press(close_bundle),
            ),
        )
        .child(
            text(bundle.name.clone())
                .font(k.ty.small_medium)
                .color(c.text_strong),
        );

    let body = if bundle.loading {
        col()
            .w_full()
            .grow(1.0)
            .center()
            .child(text("Loading…").font(k.ty.ui).color(c.text_faint))
    } else if bundle.postings.is_empty() {
        library_empty("Bundle is empty", k)
    } else {
        let mut rows = col().w_full();
        for (index, posting) in bundle.postings.iter().enumerate() {
            rows = rows.child(library_posting_row(
                posting,
                index,
                bundle.cursor == Some(index),
                k,
            ));
        }
        col()
            .key("bundle-scroll")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .child(rows)
    };
    library_shell(state, k, titlebar_inset, subbar, body)
}

pub(crate) fn library_view(state: &State, k: &'static Kit, titlebar_inset: f32) -> El {
    let c = &k.c;
    let drill_name = match &state.library.drill {
        Some(LibraryDrill::Label { name, .. }) | Some(LibraryDrill::Collection { name, .. }) => {
            Some(name.clone())
        }
        Some(LibraryDrill::Workflow { workflow, .. }) => Some(workflow.name.clone()),
        None => None,
    };

    let mut subbar = row()
        .key("library-subbar")
        .w_full()
        .h(36.0)
        .shrink()
        .pl(LIST_LEFT_GUTTER)
        .pr(20.0)
        .center_y()
        .gap(16.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], c.border_muted);

    if let Some(name) = drill_name {
        subbar = subbar
            .child(
                k.interactive(
                    row()
                        .key("library-back")
                        .role("button")
                        .label("Back")
                        .h(24.0)
                        .px(6.0)
                        .center_y()
                        .gap(5.0)
                        .radius(k.radius.sm)
                        .child(icon(&icons::ARROW_LEFT, 12.0).color(c.text_muted))
                        .child(text("Back").font(k.ty.small).color(c.text_muted))
                        .on_press(close_library_drill),
                ),
            )
            .child(text(name).font(k.ty.small_medium).color(c.text_strong));
    } else {
        for tab in [
            LibraryTab::Labels,
            LibraryTab::Collections,
            LibraryTab::Workflows,
            LibraryTab::Clips,
            LibraryTab::Snippets,
        ] {
            subbar = subbar.child(library_tab_button(tab, state.library.tab == tab, k));
        }
    }
    subbar = subbar.child(el().grow(1.0));
    if matches!(
        state.library.tab,
        LibraryTab::Collections | LibraryTab::Snippets
    ) && state.library.drill.is_none()
    {
        subbar = subbar.child(
            k.interactive(
                el().key("library-new")
                    .role("button")
                    .label("New")
                    .h(24.0)
                    .px(8.0)
                    .center()
                    .radius(k.radius.sm)
                    .child(text("+ New").font(k.ty.small).color(c.text_muted))
                    .on_press(toggle_library_creating),
            ),
        );
    }

    let mut content = col().w_full().grow(1.0).min_h(0.0);
    if state.library.creating {
        let name_input = text_input(&state.library.create_name, k.ty.ui)
            .key("library-create-name")
            .color(c.text_strong)
            .caret(c.text_strong, c.text_strong.alpha(0.18))
            .label("Name")
            .w_full()
            .single_line()
            .placeholder("Name", c.text_faint)
            .placeholder_font(k.ty.ui)
            .on_edit(|state: &mut State| &mut state.library.create_name)
            .on_submit(|state: &mut State, _| submit_library_create(state));
        let body_input = text_input(&state.library.create_body, k.ty.ui)
            .key("library-create-body")
            .color(c.text_strong)
            .caret(c.text_strong, c.text_strong.alpha(0.18))
            .label("Content")
            .w_full()
            .placeholder("Summary or snippet text", c.text_faint)
            .placeholder_font(k.ty.ui)
            .on_edit(|state: &mut State| &mut state.library.create_body);
        content = content.child(
            row()
                .key("library-create")
                .w_full()
                .shrink()
                .pl(LIST_LEFT_GUTTER)
                .pr(20.0)
                .py(8.0)
                .gap(8.0)
                .center_y()
                .border_sides([0.0, 0.0, 1.0, 0.0], c.border_muted)
                .child(el().w(180.0).shrink().child(name_input))
                .child(el().grow(1.0).min_w(0.0).child(body_input))
                .child(
                    k.interactive(
                        el().key("library-create-submit")
                            .role("button")
                            .label("Create")
                            .h(26.0)
                            .px(10.0)
                            .center()
                            .radius(k.radius.sm)
                            .fill(c.bg_inverse)
                            .child(text("Create").font(k.ty.small_medium).color(c.text_inverse))
                            .on_press(submit_library_create),
                    ),
                ),
        );
    }

    let rows = if state.library.loading && state.library.drill.is_none() {
        col()
            .w_full()
            .grow(1.0)
            .center()
            .child(text("Loading…").font(k.ty.ui).color(c.text_faint))
    } else if let Some(drill) = &state.library.drill {
        match drill {
            LibraryDrill::Label {
                postings,
                cursor,
                loading,
                ..
            }
            | LibraryDrill::Collection {
                postings,
                cursor,
                loading,
                ..
            } => {
                if *loading {
                    col()
                        .w_full()
                        .grow(1.0)
                        .center()
                        .child(text("Loading…").font(k.ty.ui).color(c.text_faint))
                } else if postings.is_empty() {
                    library_empty("Nothing here yet", k)
                } else {
                    let mut rows = col().w_full();
                    for (index, posting) in postings.iter().enumerate() {
                        rows = rows.child(library_posting_row(
                            posting,
                            index,
                            *cursor == Some(index),
                            k,
                        ));
                    }
                    rows
                }
            }
            LibraryDrill::Workflow { workflow, loading } => {
                if *loading {
                    col()
                        .w_full()
                        .grow(1.0)
                        .center()
                        .child(text("Loading…").font(k.ty.ui).color(c.text_faint))
                } else if workflow.stages.is_empty() {
                    library_empty("No workflow stages", k)
                } else {
                    let mut rows = col().w_full();
                    for stage in &workflow.stages {
                        rows = rows.child(group_header_row(&stage.name, k));
                        for (index, posting) in stage.postings.iter().enumerate() {
                            rows = rows.child(library_posting_row(posting, index, false, k));
                        }
                    }
                    rows
                }
            }
        }
    } else {
        match state.library.tab {
            LibraryTab::Labels => {
                if state.library.labels.is_empty() {
                    library_empty("No labels yet", k)
                } else {
                    let mut rows = col().w_full();
                    for (index, label) in state.library.labels.iter().enumerate() {
                        let selected = state.library.cursor == Some(index);
                        let count = label
                            .postings_count
                            .map(|count| format!("{count} threads"))
                            .unwrap_or_default();
                        rows = rows.child(
                            k.interactive(
                                row()
                                    .key(format!("label-row-{}", label.id))
                                    .role("listitem")
                                    .label(&label.name)
                                    .w_full()
                                    .h(LIST_ROW_HEIGHT)
                                    .shrink()
                                    .pl(LIST_LEFT_GUTTER)
                                    .pr(20.0)
                                    .center_y()
                                    .gap(10.0)
                                    .fill(if selected { c.layer_01 } else { c.page })
                                    .border_sides(
                                        [0.0, 0.0, 0.0, if selected { 2.0 } else { 0.0 }],
                                        c.text_strong,
                                    )
                                    .child(
                                        text(label.name.clone())
                                            .font(k.ty.ui_medium)
                                            .color(c.text_strong)
                                            .grow(1.0)
                                            .truncate(),
                                    )
                                    .child(text(count).font(k.ty.small).color(c.text_faint))
                                    .child(icon(&icons::CHEVRON_RIGHT, 12.0).color(c.text_faint))
                                    .on_press(move |state: &mut State| {
                                        let _ = open_library_drill(state, index);
                                    }),
                            ),
                        );
                    }
                    rows
                }
            }
            LibraryTab::Collections => {
                if state.library.collections.is_empty() {
                    library_empty("No collections yet", k)
                } else {
                    let mut rows = col().w_full();
                    for (index, collection) in state.library.collections.iter().enumerate() {
                        let selected = state.library.cursor == Some(index);
                        let detail = collection
                            .summary
                            .clone()
                            .or_else(|| {
                                collection
                                    .topics_count
                                    .map(|count| format!("{count} threads"))
                            })
                            .unwrap_or_default();
                        rows = rows.child(
                            k.interactive(
                                row()
                                    .key(format!("collection-row-{}", collection.id))
                                    .role("listitem")
                                    .label(&collection.name)
                                    .w_full()
                                    .h(LIST_ROW_HEIGHT)
                                    .shrink()
                                    .pl(LIST_LEFT_GUTTER)
                                    .pr(20.0)
                                    .center_y()
                                    .gap(10.0)
                                    .fill(if selected { c.layer_01 } else { c.page })
                                    .border_sides(
                                        [0.0, 0.0, 0.0, if selected { 2.0 } else { 0.0 }],
                                        c.text_strong,
                                    )
                                    .child(
                                        text(collection.name.clone())
                                            .font(k.ty.ui_medium)
                                            .color(c.text_strong)
                                            .w(220.0)
                                            .shrink()
                                            .truncate(),
                                    )
                                    .child(
                                        text(detail)
                                            .font(k.ty.ui)
                                            .color(c.text_faint)
                                            .grow(1.0)
                                            .min_w(0.0)
                                            .truncate(),
                                    )
                                    .child(icon(&icons::CHEVRON_RIGHT, 12.0).color(c.text_faint))
                                    .on_press(move |state: &mut State| {
                                        let _ = open_library_drill(state, index);
                                    }),
                            ),
                        );
                    }
                    rows
                }
            }
            LibraryTab::Workflows => {
                if state.library.workflows.is_empty() {
                    library_empty("No workflows yet", k)
                } else {
                    let mut rows = col().w_full();
                    for (index, workflow) in state.library.workflows.iter().enumerate() {
                        let selected = state.library.cursor == Some(index);
                        rows = rows.child(
                            k.interactive(
                                row()
                                    .key(format!("workflow-row-{}", workflow.id))
                                    .role("listitem")
                                    .label(&workflow.name)
                                    .w_full()
                                    .h(LIST_ROW_HEIGHT)
                                    .shrink()
                                    .pl(LIST_LEFT_GUTTER)
                                    .pr(20.0)
                                    .center_y()
                                    .gap(10.0)
                                    .fill(if selected { c.layer_01 } else { c.page })
                                    .border_sides(
                                        [0.0, 0.0, 0.0, if selected { 2.0 } else { 0.0 }],
                                        c.text_strong,
                                    )
                                    .child(
                                        text(workflow.name.clone())
                                            .font(k.ty.ui_medium)
                                            .color(c.text_strong)
                                            .grow(1.0)
                                            .truncate(),
                                    )
                                    .child(
                                        text(format!("{} stages", workflow.stages.len()))
                                            .font(k.ty.small)
                                            .color(c.text_faint),
                                    )
                                    .child(icon(&icons::CHEVRON_RIGHT, 12.0).color(c.text_faint))
                                    .on_press(move |state: &mut State| {
                                        let _ = open_library_drill(state, index);
                                    }),
                            ),
                        );
                    }
                    rows
                }
            }
            LibraryTab::Clips => {
                if state.library.clips.is_empty() {
                    library_empty("No clips yet", k)
                } else {
                    let mut rows = col().w_full().gap(1.0);
                    for (index, clip) in state.library.clips.iter().enumerate() {
                        let selected = state.library.cursor == Some(index);
                        let content = clip.content.clone();
                        let id = clip.id;
                        let mut trailing = row().shrink().center_y().gap(4.0);
                        if selected {
                            trailing = trailing
                                .child(
                                    k.interactive(
                                        el().key(format!("clip-copy-{id}"))
                                            .role("button")
                                            .label("Copy clip")
                                            .size(24.0, 24.0)
                                            .center()
                                            .radius(k.radius.sm)
                                            .child(
                                                icon(&icons::OUTLINE_COPY, 13.0)
                                                    .color(c.text_muted),
                                            )
                                            .on_press_tx(move |state, tx| {
                                                copy_saved_text(state, tx, content.clone())
                                            }),
                                    ),
                                )
                                .child(
                                    k.interactive(
                                        el().key(format!("clip-delete-{id}"))
                                            .role("button")
                                            .label("Delete clip")
                                            .size(24.0, 24.0)
                                            .center()
                                            .radius(k.radius.sm)
                                            .child(
                                                icon(&icons::OUTLINE_TRASH, 13.0)
                                                    .color(c.text_muted),
                                            )
                                            .on_press(move |state: &mut State| {
                                                delete_clip(state, id)
                                            }),
                                    ),
                                );
                        }
                        rows = rows.child(
                            k.interactive(
                                row()
                                    .key(format!("clip-row-{id}"))
                                    .role("listitem")
                                    .label("Clip")
                                    .w_full()
                                    .min_h(42.0)
                                    .shrink()
                                    .pl(LIST_LEFT_GUTTER)
                                    .pr(20.0)
                                    .py(7.0)
                                    .center_y()
                                    .gap(10.0)
                                    .fill(if selected { c.layer_01 } else { c.page })
                                    .border_sides(
                                        [0.0, 0.0, 0.0, if selected { 2.0 } else { 0.0 }],
                                        c.text_strong,
                                    )
                                    .child(
                                        text(clip.content.clone())
                                            .font(k.ty.ui)
                                            .color(c.text_base)
                                            .grow(1.0)
                                            .min_w(0.0)
                                            .truncate(),
                                    )
                                    .child(
                                        text(format_date(clip.created_at.as_deref()))
                                            .font(k.ty.small)
                                            .color(c.text_faint)
                                            .w(68.0)
                                            .shrink(),
                                    )
                                    .child(trailing)
                                    .on_press(move |state: &mut State| {
                                        state.library.cursor = Some(index)
                                    }),
                            ),
                        );
                    }
                    rows
                }
            }
            LibraryTab::Snippets => {
                if state.library.snippets.is_empty() {
                    library_empty("No snippets yet", k)
                } else {
                    let mut rows = col().w_full().gap(1.0);
                    for (index, snippet) in state.library.snippets.iter().enumerate() {
                        let selected = state.library.cursor == Some(index);
                        let content = snippet.content.clone();
                        let id = snippet.id;
                        let mut trailing = row().shrink().center_y().gap(4.0);
                        if selected {
                            trailing = trailing
                                .child(
                                    k.interactive(
                                        el().key(format!("snippet-copy-{id}"))
                                            .role("button")
                                            .label("Copy snippet")
                                            .size(24.0, 24.0)
                                            .center()
                                            .radius(k.radius.sm)
                                            .child(
                                                icon(&icons::OUTLINE_COPY, 13.0)
                                                    .color(c.text_muted),
                                            )
                                            .on_press_tx(move |state, tx| {
                                                copy_saved_text(state, tx, content.clone())
                                            }),
                                    ),
                                )
                                .child(
                                    k.interactive(
                                        el().key(format!("snippet-delete-{id}"))
                                            .role("button")
                                            .label("Delete snippet")
                                            .size(24.0, 24.0)
                                            .center()
                                            .radius(k.radius.sm)
                                            .child(
                                                icon(&icons::OUTLINE_TRASH, 13.0)
                                                    .color(c.text_muted),
                                            )
                                            .on_press(move |state: &mut State| {
                                                delete_snippet(state, id)
                                            }),
                                    ),
                                );
                        }
                        rows = rows.child(
                            k.interactive(
                                row()
                                    .key(format!("snippet-row-{id}"))
                                    .role("listitem")
                                    .label(&snippet.name)
                                    .w_full()
                                    .h(LIST_ROW_HEIGHT)
                                    .shrink()
                                    .pl(LIST_LEFT_GUTTER)
                                    .pr(20.0)
                                    .center_y()
                                    .gap(10.0)
                                    .fill(if selected { c.layer_01 } else { c.page })
                                    .border_sides(
                                        [0.0, 0.0, 0.0, if selected { 2.0 } else { 0.0 }],
                                        c.text_strong,
                                    )
                                    .child(
                                        text(snippet.name.clone())
                                            .font(k.ty.ui_medium)
                                            .color(c.text_strong)
                                            .w(180.0)
                                            .shrink()
                                            .truncate(),
                                    )
                                    .child(
                                        text(snippet.content.clone())
                                            .font(k.ty.ui)
                                            .color(c.text_faint)
                                            .grow(1.0)
                                            .min_w(0.0)
                                            .truncate(),
                                    )
                                    .child(trailing)
                                    .on_press(move |state: &mut State| {
                                        state.library.cursor = Some(index)
                                    }),
                            ),
                        );
                    }
                    rows
                }
            }
        }
    };

    let body = col()
        .key("library-scroll")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(rows);
    content = content.child(body);
    library_shell(state, k, titlebar_inset, subbar, content)
}
