use super::*;

pub(crate) fn attachment_icon(attachment: &Attachment) -> &'static Icon {
    if attachment.content_type.starts_with("image/") {
        &icons::PHOTO
    } else if attachment.content_type.starts_with("audio/") {
        &icons::OUTLINE_AUDIO
    } else if attachment.content_type.starts_with("video/") {
        &icons::OUTLINE_VIDEO
    } else {
        &icons::FILE_DOCUMENT
    }
}

pub(crate) fn attachment_card(state: &State, k: &'static Kit, attachment: &Attachment) -> El {
    let c = &k.c;
    let a = attachment.clone();
    let open = a.clone();
    let save = a.clone();
    let key = format!("attachment-{}", attachment.id);
    let status = if state.saving_attachment.as_deref() == Some(attachment.id.as_str()) {
        "Saving…".to_owned()
    } else {
        attachment.formatted_size()
    };
    k.interactive(
        row()
            .key(key)
            .w_full()
            .h(40.0)
            .px(12.0)
            .center_y()
            .gap(10.0)
            .radius(k.radius.md)
            .fill(c.layer_01)
            .border(1.0, c.border_muted)
            .child(icon(attachment_icon(attachment), 15.0).color(c.text_muted))
            .child(
                text(attachment.display_name().to_owned())
                    .font(k.ty.ui_medium)
                    .color(c.text_strong)
                    .grow(1.0)
                    .min_w(0.0)
                    .truncate(),
            )
            .child(text(status).font(k.ty.small).color(c.text_faint).shrink())
            .child(
                ghost_icon_button(
                    k,
                    format!("attachment-save-{}", attachment.id),
                    format!("Save {}", attachment.display_name()),
                    &icons::DOWNLOAD,
                    13.0,
                    false,
                )
                .help("Save As…")
                .on_press_tx(move |state: &mut State, tx| {
                    save_attachment_as(state, tx, save.clone())
                }),
            )
            .on_press(move |state: &mut State| open_attachment(state, open.clone()))
            .on_secondary_press(move |_state: &mut State, press, tx| {
                let a = a.clone();
                let menu = PopupMenu::new()
                    .item(PopupItem::new("open", "Open"))
                    .item(PopupItem::new("save", "Save As…"));
                tx.popup_menu(menu, press, move |state, picked, tx| match picked {
                    Some("open") => open_attachment(state, a.clone()),
                    Some("save") => save_attachment_as(state, tx, a.clone()),
                    _ => {}
                });
            }),
    )
}

pub(crate) fn attachment_chip(state: &State, k: &'static Kit, attachment: &Attachment) -> El {
    let c = &k.c;
    let a = attachment.clone();
    let open = a.clone();
    k.interactive(
        row()
            .key(format!("rich-attachment-{}", attachment.id))
            .h(26.0)
            .px(8.0)
            .center_y()
            .gap(6.0)
            .radius(k.radius.sm)
            .fill(c.layer_01)
            .border(1.0, c.border_muted)
            .child(icon(attachment_icon(attachment), 12.0).color(c.text_muted))
            .child(
                text(attachment.display_name().to_owned())
                    .font(k.ty.small)
                    .color(c.text_base)
                    .max_w(180.0)
                    .truncate(),
            )
            .child(
                text(
                    if state.saving_attachment.as_deref() == Some(attachment.id.as_str()) {
                        "Saving…".to_owned()
                    } else {
                        attachment.formatted_size()
                    },
                )
                .font(k.ty.small)
                .color(c.text_faint)
                .shrink(),
            )
            .on_press(move |state: &mut State| open_attachment(state, open.clone()))
            .on_secondary_press(move |_state: &mut State, press, tx| {
                let a = a.clone();
                tx.popup_menu(
                    PopupMenu::new()
                        .item(PopupItem::new("open", "Open"))
                        .item(PopupItem::new("save", "Save As…")),
                    press,
                    move |state, picked, tx| match picked {
                        Some("open") => open_attachment(state, a.clone()),
                        Some("save") => save_attachment_as(state, tx, a.clone()),
                        _ => {}
                    },
                );
            }),
    )
}

pub(crate) fn thread_view(state: &State, k: &'static Kit, titlebar_inset: f32) -> El {
    let c = &k.c;
    let Some(topic_id) = state.selected else {
        return col().key("thread-empty").grow(1.0).min_w(0.0).fill(c.page);
    };

    let subject = state
        .selected_subject
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("No subject");

    let top_wash = el()
        .key("thread-dither-wash")
        .role("none")
        .absolute(0.0, 0.0)
        .w_full()
        .h(brand::WASH_H as f32)
        .pixels_tile(
            brand::top_dither_wash(),
            [brand::WASH_W as f32, brand::WASH_H as f32],
        )
        .image_filter(ImageFilter::Nearest)
        .pixels_tint(c.text_strong.alpha(0.14));

    let back_name = if let Some(bundle) = &state.bundle {
        bundle.name.clone()
    } else if state.library.open {
        match &state.library.drill {
            Some(LibraryDrill::Label { name, .. })
            | Some(LibraryDrill::Collection { name, .. }) => name.clone(),
            Some(LibraryDrill::Workflow { workflow, .. }) => workflow.name.clone(),
            None => state.library.tab.name().to_owned(),
        }
    } else if state.search.open {
        "Search".to_owned()
    } else {
        state.mailbox.name().to_owned()
    };
    let back_label = format!("Back to {back_name}");
    let back_button = k.interactive(
        row()
            .key("thread-back")
            .role("button")
            .label(&back_label)
            .help(back_label.clone())
            .help_keys(["Esc"])
            .h(28.0)
            .px(8.0)
            .center_y()
            .gap(6.0)
            .radius(k.radius.sm)
            .child(icon(&icons::ARROW_LEFT, 14.0).color(c.text_muted))
            .child(text(back_name).font(k.ty.small_medium).color(c.text_muted))
            .on_key_preview(crate::preview_key)
            .on_press(|state: &mut State| {
                let _ = close_thread(state);
            }),
    );

    let seen = current_posting(state).is_some_and(|posting| posting.seen);
    let seen_action = if seen {
        PostingAction::Unseen
    } else {
        PostingAction::Seen
    };
    let seen_label = if seen {
        "Mark as unseen"
    } else {
        "Mark as seen"
    };
    let seen_key = if seen { "U" } else { "E" };

    let rich_active = state.rich_view == state.selected;
    let rich_label = if rich_active {
        "Back to clean view"
    } else {
        "Render as sent"
    };
    let rich_button = if state.rich_stale && rich_active {
        k.interactive(
            el().key("not-looking-right")
                .role("button")
                .label("New reply — Reload")
                .help("Reload updated thread")
                .h(26.0)
                .px(10.0)
                .center()
                .radius(k.radius.sm)
                .fill(c.layer_02)
                .border(1.0, c.border_weak)
                .child(text("Reload").font(k.ty.small_medium).color(c.text_strong))
                .on_press(reload_rich),
        )
    } else {
        ghost_icon_button(
            k,
            "not-looking-right",
            rich_label,
            &icons::EYE,
            15.0,
            rich_active,
        )
        .help(rich_label)
        .help_keys(["O"])
        .on_press_tx(|state: &mut State, tx| {
            let _ = ask_render(state, tx);
        })
    };

    let more_button = ghost_icon_button(
        k,
        "thread-actions-menu",
        "More actions",
        &icons::OUTLINE_DOTS,
        15.0,
        false,
    )
    .help("More actions")
    .on_press_tx(|state: &mut State, tx| {
        let trimmed = if state.expand_trimmed {
            "Show cleaned view"
        } else {
            "Show original"
        };
        let mut menu = PopupMenu::new()
            .item(PopupItem::new("forward", "Forward"))
            .item(PopupItem::new("labels", "Labels…"))
            .item(PopupItem::new("save-clip", "Save Clip…"));
        if !state.library.collections.is_empty() {
            let mut collections = PopupMenu::new();
            for collection in &state.library.collections {
                collections = collections.item(PopupItem::new(
                    format!("collection-{}", collection.id),
                    collection.name.clone(),
                ));
            }
            menu = menu.submenu("Add to Collection", collections);
        }
        if current_posting(state).is_some() {
            menu = menu
                .separator()
                .submenu(
                    "Move to",
                    PopupMenu::new()
                        .item(PopupItem::new("move-imbox", "Imbox"))
                        .item(PopupItem::new("move-feed", "Feed"))
                        .item(PopupItem::new("move-paper-trail", "Paper Trail"))
                        .item(PopupItem::new("move-reply-later", "Reply Later"))
                        .item(PopupItem::new("move-set-aside", "Set Aside")),
                )
                .item(PopupItem::new("bubble", "Bubble Up"))
                .item(PopupItem::new("spam", "Mark as Spam"));
        }
        let menu = menu
            .separator()
            .item(PopupItem::new("toggle-trimmed", trimmed))
            .item(PopupItem::new("open-hey", "Open in HEY"))
            .item(PopupItem::new("copy-link", "Copy Link"));
        tx.popup_menu(
            menu,
            "thread-actions-menu",
            move |state, picked, tx| match picked {
                Some("forward") => run_palette_action(state, Action::Forward, tx),
                Some("labels") => {
                    open_label_prompt(state);
                    tx.focus("label-query", false);
                }
                Some("save-clip") => open_clip_prompt(state),
                Some("move-imbox") => {
                    run_palette_action(state, Action::Move(Mailbox::Imbox), tx);
                }
                Some("move-feed") => {
                    run_palette_action(state, Action::Move(Mailbox::Feed), tx);
                }
                Some("move-paper-trail") => {
                    run_palette_action(state, Action::Move(Mailbox::PaperTrail), tx);
                }
                Some("move-reply-later") => {
                    run_palette_action(state, Action::Move(Mailbox::ReplyLater), tx);
                }
                Some("move-set-aside") => {
                    run_palette_action(state, Action::Move(Mailbox::SetAside), tx);
                }
                Some("bubble") => run_palette_action(state, Action::BubbleUp, tx),
                Some("spam") => run_palette_action(state, Action::Spam, tx),
                Some("toggle-trimmed") => toggle_trimmed(state),
                Some("open-hey") => open_thread_in_hey(state, tx),
                Some("copy-link") => copy_thread_link(state, tx),
                Some(picked) if picked.starts_with("collection-") => {
                    if let Some(id) = picked
                        .strip_prefix("collection-")
                        .and_then(|id| id.parse::<i64>().ok())
                        && let Some(collection) = state
                            .library
                            .collections
                            .iter()
                            .find(|collection| collection.id == id)
                    {
                        let name = collection.name.clone();
                        add_current_to_collection(state, id, name);
                    }
                }
                _ => {}
            },
        );
    });

    let mut top_bar = row()
        .key("thread-header")
        .w_full()
        .h(TOP_BAR_HEIGHT)
        .shrink()
        .pl(bar_left_inset(titlebar_inset) - 8.0)
        .pr(16.0)
        .center_y()
        .gap(4.0)
        .child(back_button)
        .child(el().grow(1.0));

    if has_blocked_trackers(current_posting(state)) {
        top_bar = top_bar
            .child(
                el().key("thread-tracker-shield")
                    .role("image")
                    .label("HEY blocked spy trackers")
                    .help("HEY blocked spy trackers")
                    .size(24.0, 24.0)
                    .shrink()
                    .center()
                    .child(icon(&icons::SHIELD, 13.0).color(c.text_faint)),
            )
            .child(
                el().role("none")
                    .w(1.0)
                    .h(14.0)
                    .shrink()
                    .mx(4.0)
                    .fill(c.border_muted),
            );
    }

    top_bar = top_bar.child(
        ghost_icon_button(
            k,
            "thread-reply",
            "Reply",
            &icons::ARROW_UNDO_DOWN,
            15.0,
            false,
        )
        .help("Reply")
        .help_keys(["R"])
        .on_press(|state: &mut State| {
            let _ = reply_to_selection(state);
        }),
    );

    if current_posting(state).is_some() {
        top_bar = top_bar.child(
            ghost_icon_button(k, "thread-seen", seen_label, &icons::CHECK, 15.0, false)
                .help(seen_label)
                .help_keys([seen_key])
                .on_press(move |state: &mut State| {
                    let _ = run_posting_action(state, seen_action);
                }),
        );
    }

    top_bar = top_bar.child(rich_button);

    if current_posting(state).is_some() {
        top_bar = top_bar.child(
            ghost_icon_button(
                k,
                "thread-trash",
                "Move to Trash",
                &icons::OUTLINE_TRASH,
                15.0,
                false,
            )
            .help("Move to Trash")
            .help_keys(["T"])
            .on_press(|state: &mut State| {
                let _ = run_posting_action(state, PostingAction::Trash);
            }),
        );
    }

    top_bar = top_bar.child(more_button);

    let body = if rich_active {
        let subject_font = TextStyle::new(20.0, 600.0).lh(26.0).tracking(-0.35);
        let sender_meta = state.open_thread_sender().map(|(name, email)| {
            if name == email {
                name
            } else {
                format!("{name}  {email}")
            }
        });
        let date_meta = current_posting(state)
            .and_then(|p| p.created_at.as_deref())
            .map(|d| format_date(Some(d)))
            .unwrap_or_default();

        let inner_frame = el()
            .key("rich-frame")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .fill(c.layer_01)
            .on_layout_tx(|state: &mut State, rect, _tx| {
                state.rich_rect = Some(rect);
                state.sync_rich();
            });
        let inner_frame = if let Some(error) = &state.rich_error {
            inner_frame.child(
                col().w_full().h_full().center().padding(24.0).child(
                    text(format!("Could not show the rendered view: {error}"))
                        .font(k.ty.small)
                        .color(c.danger.fg)
                        .w_full(),
                ),
            )
        } else if state.rich_loading {
            inner_frame.child(
                col()
                    .w_full()
                    .h_full()
                    .center()
                    .child(text("Loading…").font(k.ty.ui).color(c.text_faint)),
            )
        } else {
            inner_frame
        };

        let mut meta_row = row().w_full().center_y().gap(8.0);
        if let Some(sender) = sender_meta {
            meta_row = meta_row.child(
                text(sender)
                    .font(k.ty.small)
                    .color(c.text_muted)
                    .grow(1.0)
                    .min_w(0.0)
                    .truncate(),
            );
        } else {
            meta_row = meta_row.child(el().grow(1.0));
        }
        if !date_meta.is_empty() {
            meta_row = meta_row.child(
                text(date_meta)
                    .font(k.ty.small)
                    .color(c.text_faint)
                    .shrink(),
            );
        }

        col()
            .key("rich-stage")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .center_y()
            .px(28.0)
            .pt(18.0)
            .pb(22.0)
            .child({
                let mut content = col()
                    .w_full()
                    .max_w(760.0)
                    .grow(1.0)
                    .min_h(0.0)
                    .gap(12.0)
                    .child(
                        col()
                            .w_full()
                            .shrink()
                            .gap(4.0)
                            .child(
                                text(subject.to_owned())
                                    .font(subject_font)
                                    .color(c.text_strong)
                                    .w_full(),
                            )
                            .child(meta_row),
                    );
                if !state.thread_attachments.is_empty() {
                    content = content.child(
                        row()
                            .key("rich-attachments")
                            .w_full()
                            .shrink()
                            .gap(6.0)
                            .children(
                                state
                                    .thread_attachments
                                    .iter()
                                    .map(|a| attachment_chip(state, k, a))
                                    .collect::<Vec<_>>(),
                            ),
                    );
                }
                content.child(
                    col()
                        .key("rich-sheet")
                        .w_full()
                        .grow(1.0)
                        .min_h(0.0)
                        .padding(1.0)
                        .radius(k.radius.sm)
                        .border(1.0, c.border_weak)
                        .child(inner_frame),
                )
            })
    } else if let Some(error) = &state.thread_error
        && state.thread.is_empty()
    {
        col()
            .key("thread-error")
            .w_full()
            .grow(1.0)
            .center()
            .padding(24.0)
            .child(text(error).font(k.ty.small).color(c.danger.fg).w_full())
    } else if state.loading_thread && state.thread.is_empty() {
        col()
            .key("thread-loading")
            .w_full()
            .grow(1.0)
            .center()
            .child(text("Loading…").font(k.ty.ui).color(c.text_faint))
    } else if state.thread.is_empty() {
        col()
            .key("thread-no-entries")
            .w_full()
            .grow(1.0)
            .center()
            .child(text("No messages").font(k.ty.ui).color(c.text_faint))
    } else {
        let subject_font = TextStyle::new(20.0, 600.0).lh(26.0).tracking(-0.35);
        let entry_count = state.thread.len();
        let mut used = 0;

        let entries: Vec<El> = state
            .thread
            .iter()
            .enumerate()
            .map(|(entry_idx, entry)| {
                let date = format_date(entry.created_at.as_deref());
                let sender = entry.sender();
                let email = entry.sender_email().filter(|addr| addr != &sender);
                let is_latest_multi = entry_count > 1 && entry_idx + 1 == entry_count;

                let mut meta = row().w_full().center_y().gap(8.0).child(
                    text(sender)
                        .font(k.ty.ui_medium)
                        .color(c.text_strong)
                        .truncate(),
                );
                if let Some(addr) = email {
                    meta = meta.child(
                        text(addr)
                            .font(k.ty.small)
                            .color(c.text_faint)
                            .min_w(0.0)
                            .truncate(),
                    );
                }
                meta = meta
                    .child(el().grow(1.0))
                    .child(text(date).font(k.ty.small).color(c.text_faint).shrink());

                let body = if state.expand_trimmed {
                    entry.body.clone()
                } else {
                    crate::reading::normalize_from(&entry.body, &state.pictures, &mut used)
                };
                let pictures: HashMap<String, Image> = state
                    .images
                    .as_ref()
                    .map(|images| {
                        crate::images::sources(&body)
                            .into_iter()
                            .filter_map(|src| images.image(&src).map(|image| (src, image)))
                            .collect()
                    })
                    .unwrap_or_default();

                let markdown = Markdown::new(&body)
                    .selectable(true)
                    .images(move |src| pictures.get(src).cloned())
                    .on_link_tx(|_: &mut State, url, tx| {
                        let _ = tx.open_url(url);
                    })
                    .build(k);

                let mut content = col()
                    .w_full()
                    .gap(14.0)
                    .pl(if is_latest_multi { 16.0 } else { 0.0 })
                    .border_sides(
                        [0.0, 0.0, 0.0, if is_latest_multi { 2.0 } else { 0.0 }],
                        c.text_strong,
                    )
                    .child(meta)
                    .child(markdown);
                let entry_attachments: Vec<El> = state
                    .thread_attachments
                    .iter()
                    .filter(|a| a.message_id == entry.id)
                    .map(|a| attachment_card(state, k, a))
                    .collect();
                if !entry_attachments.is_empty() {
                    content = content.child(
                        col()
                            .key(format!("entry-attachments-{}", entry.id))
                            .w_full()
                            .pt(6.0)
                            .gap(6.0)
                            .children(entry_attachments),
                    );
                }

                col()
                    .key(format!("entry-{}", entry.id))
                    .w_full()
                    .pt(20.0)
                    .pb(if entry_idx + 1 == entry_count {
                        0.0
                    } else {
                        20.0
                    })
                    .border_sides([1.0, 0.0, 0.0, 0.0], c.border_muted)
                    .child(content)
            })
            .collect();

        col()
            .key(format!("thread-scroll-{topic_id}"))
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .child(thread_error_banner(state, topic_id, k))
            .child(
                col().key("thread-frame").w_full().center().child(
                    col()
                        .key("thread-entries")
                        .w_full()
                        .max_w(READING_WIDTH)
                        .pt(28.0)
                        .pb(64.0)
                        .px(28.0)
                        .gap(18.0)
                        .child(
                            text(subject.to_owned())
                                .font(subject_font)
                                .color(c.text_strong)
                                .w_full(),
                        )
                        .children(entries)
                        .children({
                            let ids: Vec<i64> = state.thread.iter().map(|entry| entry.id).collect();
                            state
                                .thread_attachments
                                .iter()
                                .filter(|a| !ids.contains(&a.message_id))
                                .map(|a| attachment_card(state, k, a))
                                .collect::<Vec<_>>()
                        }),
                ),
            )
    };

    col()
        .key("thread-pane")
        .role("none")
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .fill(c.page)
        .child(top_wash)
        .child(top_bar)
        .child(body)
}

pub(crate) fn thread_error_banner(state: &State, topic_id: i64, k: &'static Kit) -> El {
    let c = &k.c;
    if state.thread_error.is_none() {
        return el().key("thread-error-banner-empty").h(0.0);
    }
    row()
        .key("thread-error-banner")
        .w_full()
        .px(22.0)
        .py(8.0)
        .center_y()
        .gap(10.0)
        .fill(c.danger.bg)
        .child(
            text("Couldn't refresh — showing the cached copy")
                .font(k.ty.small)
                .color(c.danger.fg)
                .grow(1.0),
        )
        .child(
            k.interactive(
                el().key("thread-retry")
                    .role("button")
                    .label("Retry")
                    .h(24.0)
                    .px(10.0)
                    .center()
                    .radius(k.radius.sm)
                    .child(text("Retry").font(k.ty.small_medium).color(c.danger.fg))
                    .on_press(move |state: &mut State| {
                        preview_thread(state, topic_id, true);
                    }),
            ),
        )
}
