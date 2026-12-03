use super::*;

pub(crate) fn cc_toggle(k: &'static Kit) -> El {
    let c = &k.c;
    k.interactive(
        el().key("draft-cc-toggle")
            .role("button")
            .label("Show Cc and Bcc")
            .h(20.0)
            .px(6.0)
            .center()
            .radius(k.radius.sm)
            .child(text("Cc / Bcc").font(k.ty.small).color(c.text_faint))
            .on_press_tx(|state: &mut State, tx| {
                state.draft_show_cc = true;
                tx.focus("draft-cc", false)
            }),
    )
}
pub(crate) fn autocomplete_menu(state: &State, k: &'static Kit, field: RecipientField) -> El {
    let c = &k.c;
    if state.draft_ac_dismissed || state.draft_ac_field != Some(field) {
        return el();
    }
    let base = match field {
        RecipientField::To => state.draft_to.text.clone(),
        RecipientField::Cc => state.draft_cc.text.clone(),
        RecipientField::Bcc => state.draft_bcc.text.clone(),
    };
    let suggestions = match_contacts(&state.contacts, &state.postings, &base);
    if suggestions.is_empty() {
        return el();
    }
    let items: Vec<El> = suggestions
        .iter()
        .enumerate()
        .map(|(i, contact)| {
            let email = contact.email_address.clone();
            let text0 = base.clone();
            k.interactive(
                row()
                    .key(format!("draft-ac-{i}"))
                    .h(28.0)
                    .px(8.0)
                    .center_y()
                    .gap(8.0)
                    .radius(k.radius.sm)
                    .fill(if i == state.draft_ac_cursor {
                        c.layer_01
                    } else {
                        c.layer_02
                    })
                    .child(
                        text(contact.name.clone().unwrap_or_else(|| email.clone()))
                            .font(k.ty.small_medium)
                            .color(c.text_strong),
                    )
                    .child(
                        text(email.clone())
                            .font(k.ty.small)
                            .color(c.text_faint)
                            .truncate(),
                    )
                    .on_press(move |state: &mut State| {
                        let applied = apply_contact_suggestion(&text0, &email);
                        match field {
                            RecipientField::To => state.draft_to.replace_text(applied),
                            RecipientField::Cc => state.draft_cc.replace_text(applied),
                            RecipientField::Bcc => state.draft_bcc.replace_text(applied),
                        };
                        state.draft_ac_dismissed = true
                    }),
            )
        })
        .collect();
    col().key("draft-autocomplete").w_full().pl(70.0).child(
        col()
            .fill(c.layer_02)
            .border(1.0, c.border_weak)
            .radius(k.radius.sm)
            .padding(4.0)
            .gap(1.0)
            .children(items),
    )
}

pub(crate) fn autocomplete_visible(state: &State, _k: &'static Kit, field: RecipientField) -> bool {
    if state.draft_ac_dismissed || state.draft_ac_field != Some(field) {
        return false;
    }
    let text = match field {
        RecipientField::To => &state.draft_to.text,
        RecipientField::Cc => &state.draft_cc.text,
        RecipientField::Bcc => &state.draft_bcc.text,
    };
    !match_contacts(&state.contacts, &state.postings, text).is_empty()
}
pub(crate) fn recipient_field_with_toggle(
    label: &str,
    k: &'static Kit,
    input: El,
    toggle: El,
) -> El {
    row()
        .key(format!("draft-field-{label}"))
        .w_full()
        .pb(8.0)
        .gap(12.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_muted)
        .child(
            text(label)
                .font(k.ty.small)
                .color(k.c.text_faint)
                .w(58.0)
                .shrink(),
        )
        .child(
            el().key(format!("draft-slot-{label}"))
                .grow(1.0)
                .min_w(0.0)
                .h(20.0)
                .clip_rounded(0.0)
                .child(input.w_full()),
        )
        .child(toggle)
}

/// The compose/reply/forward sheet.
pub(crate) fn draft_overlay(state: &State, k: &'static Kit) -> El {
    let c = &k.c;
    let Some(draft) = &state.draft else {
        return el();
    };

    let send_label = if draft.sending { "Sending…" } else { "Send" };
    let mut header = row()
        .w_full()
        .pb(12.0)
        .center_y()
        .gap(8.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], c.border_muted)
        .child(
            text(draft.title())
                .font(k.ty.ui_medium)
                .color(c.text_strong)
                .shrink(),
        )
        .child(el().grow(1.0));

    if state.draft_saved {
        header = header.child(
            k.interactive(
                el().key("draft-delete")
                    .role("button")
                    .label("Delete saved draft")
                    .h(28.0)
                    .px(10.0)
                    .center()
                    .radius(k.radius.sm)
                    .child(text("Delete draft").font(k.ty.small).color(c.danger.fg))
                    .on_press(discard_draft),
            ),
        );
    }

    header = header.child(
        k.interactive(
            row()
                .key("draft-snippets")
                .role("button")
                .label("Insert snippet")
                .help("Insert snippet")
                .h(28.0)
                .px(8.0)
                .center_y()
                .gap(5.0)
                .radius(k.radius.sm)
                .child(icon(&icons::OUTLINE_QUOTE, 13.0).color(c.text_muted))
                .child(text("Snippets").font(k.ty.small).color(c.text_muted))
                .on_press_tx(|state: &mut State, tx| {
                    let mut menu = PopupMenu::new();
                    if state.library.snippets.is_empty() {
                        menu = menu.item(PopupItem::new("manage", "Manage snippets…"));
                    } else {
                        for snippet in &state.library.snippets {
                            menu = menu.item(PopupItem::new(
                                format!("snippet-{}", snippet.id),
                                snippet.name.clone(),
                            ));
                        }
                        menu = menu
                            .separator()
                            .item(PopupItem::new("manage", "Manage snippets…"));
                    }
                    tx.popup_menu(menu, "draft-snippets", |state, picked, _| {
                        if picked == Some("manage") {
                            close_draft(state);
                            open_library(state, LibraryTab::Snippets);
                            return;
                        }
                        if let Some(picked) = picked
                            && let Some(id) = picked
                                .strip_prefix("snippet-")
                                .and_then(|id| id.parse::<i64>().ok())
                            && let Some(snippet) = state
                                .library
                                .snippets
                                .iter()
                                .find(|snippet| snippet.id == id)
                        {
                            let content = snippet.content.clone();
                            state.draft_body.insert(&content);
                        }
                    })
                }),
        ),
    );

    if draft.kind.supports_attachments() {
        header = header.child(
            k.interactive(
                row()
                    .key("draft-attach")
                    .role("button")
                    .label("Attach files")
                    .help("Attach files")
                    .h(28.0)
                    .px(8.0)
                    .center_y()
                    .gap(5.0)
                    .radius(k.radius.sm)
                    .child(icon(&PAPERCLIP, 14.0).color(c.text_muted))
                    .child(text("Attach").font(k.ty.small).color(c.text_muted))
                    .on_press_tx(pick_draft_attachments),
            ),
        );
    }

    header = header
        .child(
            k.interactive(
                el().key("draft-close")
                    .role("button")
                    .label("Close")
                    .h(28.0)
                    .px(10.0)
                    .center()
                    .radius(k.radius.sm)
                    .child(text("Close").font(k.ty.small).color(c.text_muted))
                    .on_press(close_draft),
            ),
        )
        .child(
            k.interactive(
                row()
                    .key("draft-send")
                    .role("button")
                    .label(send_label)
                    .h(28.0)
                    .px(12.0)
                    .center()
                    .gap(6.0)
                    .radius(k.radius.sm)
                    .fill(c.bg_inverse)
                    .child(
                        text(send_label)
                            .font(k.ty.small_medium)
                            .color(c.text_inverse),
                    )
                    .child(
                        text("⌘↩")
                            .font(k.ty.small)
                            .color(c.text_inverse.alpha(0.65)),
                    )
                    .on_press(|state: &mut State| {
                        let _ = send_draft(state);
                    }),
            ),
        );

    let mut sheet = col()
        .key("draft-sheet")
        .role("none")
        .w_full()
        .max_w(580.0)
        .max_h(620.0)
        .gap(12.0)
        .padding(20.0)
        .radius(k.radius.lg)
        .fill(c.layer_01)
        .border(
            if state.draft_drop_hover { 1.5 } else { 1.0 },
            if state.draft_drop_hover {
                c.text_strong
            } else {
                c.border_weak
            },
        )
        .on_press(|_: &mut State| {})
        .child(header);
    if draft.kind.supports_attachments() && !draft.sending {
        sheet = sheet
            .on_drop_hover(|state: &mut State, over, _| state.draft_drop_hover = over)
            .on_drop_files(|state: &mut State, paths, _| drop_draft_attachments(state, paths))
    }

    if state.draft_drop_hover {
        sheet = sheet.child(
            row()
                .key("draft-drop-cue")
                .h(30.0)
                .w_full()
                .center()
                .gap(6.0)
                .radius(k.radius.sm)
                .fill(c.layer_02)
                .border(1.0, c.border_weak)
                .child(icon(&PAPERCLIP, 13.0).color(c.text_strong))
                .child(
                    text("Drop files to attach")
                        .font(k.ty.small_medium)
                        .color(c.text_strong),
                ),
        );
    }

    if let Some(subject) = state.selected_subject.as_deref()
        && draft.kind != DraftKind::New
    {
        sheet = sheet.child(text(subject).font(k.ty.small).color(c.text_faint).w_full());
    }
    if let Some(hint) = state.draft_recipient_hint.as_deref() {
        sheet = sheet.child(text(hint).font(k.ty.small).color(c.text_muted).w_full());
    } else if matches!(draft.kind, DraftKind::Forward { .. }) {
        sheet = sheet.child(
            text("Includes the latest message in this thread")
                .font(k.ty.small)
                .color(c.text_muted)
                .w_full(),
        );
    }

    let after_to = if state.draft_show_cc {
        "draft-cc"
    } else if draft.wants_subject() {
        "draft-subject"
    } else {
        "draft-body"
    };
    if draft.kind == DraftKind::New && state.senders.len() > 1 {
        let active = state
            .draft_from
            .clone()
            .or_else(|| {
                state
                    .senders
                    .iter()
                    .find(|s| s.default)
                    .or_else(|| state.senders.first())
                    .map(|s| s.email.clone())
            })
            .unwrap_or_default();
        sheet = sheet.child(
            row()
                .key("draft-field-From")
                .w_full()
                .pb(8.0)
                .gap(12.0)
                .center_y()
                .border_sides([0.0, 0.0, 1.0, 0.0], c.border_muted)
                .child(
                    text("From")
                        .font(k.ty.small)
                        .color(c.text_faint)
                        .w(58.0)
                        .shrink(),
                )
                .child(
                    k.interactive(
                        row()
                            .key("draft-from")
                            .role("button")
                            .label("Choose sender")
                            .help("Choose sender")
                            .h(24.0)
                            .center_y()
                            .gap(5.0)
                            .child(text(active).font(k.ty.ui).color(c.text_base))
                            .child(icon(&icons::CHEVRON_DOWN, 10.0).color(c.text_faint))
                            .on_press_tx(move |state: &mut State, tx| {
                                let menu = state.senders.iter().enumerate().fold(
                                    PopupMenu::new(),
                                    |m, (i, s)| {
                                        m.item(PopupItem::new(i.to_string(), s.email.clone()))
                                    },
                                );
                                tx.popup_menu(
                                    menu,
                                    "draft-from",
                                    |state: &mut State, picked: Option<&str>, _| {
                                        if let Some(i) =
                                            picked.and_then(|v| v.parse::<usize>().ok())
                                        {
                                            state.draft_from =
                                                state.senders.get(i).map(|s| s.email.clone())
                                        }
                                    },
                                )
                            }),
                    ),
                ),
        );
    }
    if draft.wants_recipient() {
        let input = text_input(&state.draft_to, k.ty.ui)
            .key("draft-to")
            .color(c.text_strong)
            .caret(c.text_strong, c.text_strong.alpha(0.18))
            .label("To")
            .w_full()
            .single_line()
            .placeholder("name@example.com", c.text_faint)
            .placeholder_font(k.ty.ui)
            .on_edit(|state: &mut State| &mut state.draft_to)
            .on_input_change(|state: &mut State, _| {
                state.draft_ac_field = Some(RecipientField::To);
                state.draft_ac_cursor = 0;
                state.draft_ac_dismissed = false
            })
            .on_submit(move |_: &mut State, tx: &mut Tx| tx.focus(after_to, false))
            .on_key_preview(|state: &mut State, event, _| {
                draft_recipient_key(state, event, RecipientField::To)
            });
        let field_el = if state.draft_show_cc {
            field("To", k, input)
        } else {
            recipient_field_with_toggle("To", k, input, cc_toggle(k))
        };
        sheet = sheet.child(field_el);
        if autocomplete_visible(state, k, RecipientField::To) {
            sheet = sheet.child(autocomplete_menu(state, k, RecipientField::To))
        }
    }
    if !state.draft_show_cc {
    } else {
        sheet = sheet.child(field(
            "Cc",
            k,
            text_input(&state.draft_cc, k.ty.ui)
                .key("draft-cc")
                .color(c.text_strong)
                .caret(c.text_strong, c.text_strong.alpha(0.18))
                .label("Cc")
                .w_full()
                .single_line()
                .placeholder("name@example.com, …", c.text_faint)
                .placeholder_font(k.ty.ui)
                .on_edit(|state: &mut State| &mut state.draft_cc)
                .on_input_change(|state: &mut State, _| {
                    state.draft_ac_field = Some(RecipientField::Cc);
                    state.draft_ac_cursor = 0;
                    state.draft_ac_dismissed = false
                })
                .on_submit(|_: &mut State, tx: &mut Tx| tx.focus("draft-bcc", false))
                .on_key_preview(|state: &mut State, event, _| {
                    draft_recipient_key(state, event, RecipientField::Cc)
                }),
        ));
        if autocomplete_visible(state, k, RecipientField::Cc) {
            sheet = sheet.child(autocomplete_menu(state, k, RecipientField::Cc))
        }
        sheet = sheet.child(field(
            "Bcc",
            k,
            text_input(&state.draft_bcc, k.ty.ui)
                .key("draft-bcc")
                .color(c.text_strong)
                .caret(c.text_strong, c.text_strong.alpha(0.18))
                .label("Bcc")
                .w_full()
                .single_line()
                .placeholder("name@example.com, …", c.text_faint)
                .placeholder_font(k.ty.ui)
                .on_edit(|state: &mut State| &mut state.draft_bcc)
                .on_input_change(|state: &mut State, _| {
                    state.draft_ac_field = Some(RecipientField::Bcc);
                    state.draft_ac_cursor = 0;
                    state.draft_ac_dismissed = false
                })
                .on_submit(move |_: &mut State, tx: &mut Tx| tx.focus(after_to, false))
                .on_key_preview(|state: &mut State, event, _| {
                    draft_recipient_key(state, event, RecipientField::Bcc)
                }),
        ));
        if autocomplete_visible(state, k, RecipientField::Bcc) {
            sheet = sheet.child(autocomplete_menu(state, k, RecipientField::Bcc))
        }
    }
    if draft.wants_subject() {
        sheet = sheet.child(field(
            "Subject",
            k,
            text_input(&state.draft_subject, k.ty.ui)
                .key("draft-subject")
                .color(c.text_strong)
                .caret(c.text_strong, c.text_strong.alpha(0.18))
                .label("Subject")
                .w_full()
                .single_line()
                .placeholder("Subject", c.text_faint)
                .placeholder_font(k.ty.ui)
                .on_edit(|state: &mut State| &mut state.draft_subject)
                .on_submit(|_: &mut State, tx: &mut Tx| tx.focus("draft-body", false)),
        ));
    }

    let body_inset = if draft.wants_recipient() || draft.wants_subject() {
        70.0
    } else {
        0.0
    };
    sheet = sheet.child(
        col()
            .key("draft-body-frame")
            .w_full()
            .py(4.0)
            .pl(body_inset)
            .child(auto_grow(
                text_input(&state.draft_body, k.ty.body)
                    .key("draft-body")
                    .color(c.text_strong)
                    .caret(c.text_strong, c.text_strong.alpha(0.18))
                    .label("Message body")
                    .w_full()
                    .spellcheck(true)
                    .placeholder("Write the message", c.text_faint)
                    .placeholder_font(k.ty.body)
                    .on_edit(|state: &mut State| &mut state.draft_body)
                    .on_submit(|state: &mut State, _: &mut Tx| state.draft_body.insert("\n")),
                6,
                14,
            )),
    );

    if !state.draft_attachments.is_empty() {
        let rows: Vec<El> = state
            .draft_attachments
            .iter()
            .enumerate()
            .map(|(idx, item)| {
                row()
                    .key(format!("draft-attachment-{idx}"))
                    .h(28.0)
                    .px(9.0)
                    .radius(k.radius.sm)
                    .fill(c.layer_02)
                    .border(1.0, c.border_muted)
                    .gap(8.0)
                    .center_y()
                    .child(icon(&icons::FILE_DOCUMENT, 12.0).color(c.text_muted))
                    .child(
                        text(item.name.clone())
                            .font(k.ty.small)
                            .color(c.text_base)
                            .grow(1.0)
                            .min_w(0.0)
                            .truncate(),
                    )
                    .child(
                        text(item.byte_size.map(format_byte_size).unwrap_or_default())
                            .font(k.ty.small)
                            .color(c.text_faint)
                            .shrink(),
                    )
                    .child(
                        k.interactive(
                            el().key(format!("draft-attachment-remove-{idx}"))
                                .role("button")
                                .label(format!("Remove {}", item.name))
                                .size(20.0, 20.0)
                                .center()
                                .radius(k.radius.sm)
                                .child(icon(&icons::CLOSE_SMALL, 11.0).color(c.text_faint))
                                .on_press(move |state: &mut State| {
                                    remove_draft_attachment(state, idx)
                                }),
                        ),
                    )
            })
            .collect();
        sheet = sheet.child(
            col()
                .key("draft-attachments")
                .w_full()
                .pl(body_inset)
                .max_h(112.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .gap(5.0)
                .children(rows),
        );
    }

    if let Some(error) = &draft.error {
        sheet = sheet.child(text(error).font(k.ty.small).color(c.danger.fg).w_full());
    }

    el().key("draft-scrim")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .fill(c.scrim)
        .center()
        .padding(24.0)
        .role("dialog")
        .label(draft.title())
        .modal(true, close_draft)
        .on_key_preview(draft_key)
        .on_press(close_draft)
        .child(sheet)
}

pub(crate) fn draft_key(state: &mut State, event: &KeyEvent, _: &mut Tx) -> bool {
    match event.key {
        Key::Escape => {
            close_draft(state);
            true
        }
        Key::Enter if event.mods.cmd => send_draft(state),
        _ => false,
    }
}

pub(crate) fn field(label: &str, k: &'static Kit, input: El) -> El {
    row()
        .key(format!("draft-field-{label}"))
        .w_full()
        .pb(8.0)
        .gap(12.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_muted)
        .child(
            text(label)
                .font(k.ty.small)
                .color(k.c.text_faint)
                .w(58.0)
                .shrink(),
        )
        .child(
            el().key(format!("draft-slot-{label}"))
                .grow(1.0)
                .min_w(0.0)
                .h(20.0)
                .clip_rounded(0.0)
                .child(input.w_full()),
        )
}
