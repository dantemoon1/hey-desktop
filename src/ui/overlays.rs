use super::*;

pub(crate) fn render_ask_overlay(state: &State, k: &'static Kit) -> El {
    let c = &k.c;
    let Some(ask) = &state.render_ask else {
        return el();
    };

    let once = k.interactive(
        row()
            .key("render-ask-once")
            .role("button")
            .label("Render here")
            .h(34.0)
            .px(14.0)
            .center()
            .gap(8.0)
            .radius(k.radius.sm)
            .fill(c.bg_inverse)
            .child(
                text("Render here")
                    .font(k.ty.ui_medium)
                    .color(c.text_inverse),
            )
            .child(text("o").font(k.ty.mono).color(c.text_inverse.alpha(0.65)))
            .on_press_tx(|state: &mut State, tx| {
                open_render(state, tx, false);
            }),
    );

    let always = k.interactive(
        row()
            .key("render-ask-always")
            .role("button")
            .label("Always for this sender")
            .h(34.0)
            .px(14.0)
            .center()
            .gap(8.0)
            .radius(k.radius.sm)
            .fill(c.layer_02)
            .border(1.0, c.border_weak)
            .child(
                text("Always for this sender")
                    .font(k.ty.ui)
                    .color(c.text_base),
            )
            .child(text("a").font(k.ty.mono).color(c.text_faint))
            .on_press_tx(|state: &mut State, tx| {
                open_render(state, tx, true);
            }),
    );

    let card = col()
        .key("render-ask-card")
        .role("none")
        .w_full()
        .max_w(400.0)
        .gap(14.0)
        .padding(22.0)
        .radius(k.radius.lg)
        .fill(c.layer_01)
        .border(1.0, c.border_weak)
        .on_press(|_: &mut State| {})
        .child(
            text("Render original email?")
                .font(k.ty.ui_medium)
                .color(c.text_strong),
        )
        .child(
            text(format!(
                "Display HTML as sent, or remember this for {}.",
                ask.sender_name
            ))
            .font(k.ty.ui)
            .color(c.text_muted)
            .w_full(),
        )
        .child(row().w_full().gap(8.0).child(once).child(always))
        .child(
            text("Esc to stay in clean view")
                .font(k.ty.small)
                .color(c.text_faint),
        );

    el().key("render-ask-scrim")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .fill(c.scrim)
        .center()
        .padding(24.0)
        .role("dialog")
        .label("Render original email?")
        .modal(true, close_render_ask)
        .on_key_preview(render_ask_key)
        .on_press(close_render_ask)
        .child(card)
}

pub(crate) fn toggle_switch(k: &'static Kit, on: bool) -> El {
    let c = &k.c;
    let thumb = el().role("none").size(12.0, 12.0).radius(6.0).fill(if on {
        c.text_inverse
    } else {
        c.text_muted
    });

    let mut track = row()
        .role("none")
        .size(28.0, 16.0)
        .px(2.0)
        .center_y()
        .radius(8.0)
        .fill(if on { c.bg_inverse } else { c.layer_02 })
        .border(1.0, if on { c.bg_inverse } else { c.border_weak });

    if on {
        track = track.child(el().grow(1.0)).child(thumb);
    } else {
        track = track.child(thumb).child(el().grow(1.0));
    }
    track
}

pub(crate) fn settings_overlay(state: &State, k: &'static Kit) -> El {
    let c = &k.c;
    let asking = state
        .cache
        .as_ref()
        .and_then(|cache| cache.setting("render_ask"))
        .as_deref()
        != Some("off");
    let senders = state
        .cache
        .as_ref()
        .map(|cache| cache.sender_render_modes())
        .unwrap_or_default();

    let toggle_row = |key: &'static str, label: &'static str, on: bool, action: fn(&mut State)| {
        k.interactive(
            row()
                .key(key)
                .role("button")
                .label(label)
                .w_full()
                .h(38.0)
                .px(2.0)
                .center_y()
                .gap(12.0)
                .border_sides([0.0, 0.0, 1.0, 0.0], c.border_muted)
                .child(
                    text(label)
                        .font(k.ty.ui)
                        .color(c.text_base)
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate(),
                )
                .child(toggle_switch(k, on))
                .on_press(move |state: &mut State| action(state)),
        )
    };

    let mut sender_list = col().w_full().gap(4.0);
    if senders.is_empty() {
        sender_list = sender_list.child(text("None yet").font(k.ty.small).color(c.text_faint));
    } else {
        for (email, _) in senders {
            let forget_email = email.clone();
            let forget = k.interactive(
                el().key(format!("forget-{email}"))
                    .role("button")
                    .label(format!("Forget {email}"))
                    .h(24.0)
                    .px(8.0)
                    .center()
                    .radius(k.radius.sm)
                    .child(text("Forget").font(k.ty.small).color(c.text_muted))
                    .on_press(move |state: &mut State| forget_sender(state, &forget_email)),
            );
            sender_list = sender_list.child(
                row()
                    .key(format!("sender-{email}"))
                    .w_full()
                    .h(28.0)
                    .center_y()
                    .gap(10.0)
                    .child(
                        text(email)
                            .font(k.ty.small)
                            .color(c.text_base)
                            .grow(1.0)
                            .min_w(0.0)
                            .truncate(),
                    )
                    .child(forget),
            );
        }
    }

    let account = match state.account_label.as_deref() {
        Some("all") => "All accounts".to_owned(),
        Some(other) => other.to_owned(),
        None => "Signed in".to_owned(),
    };

    let card = col()
        .key("settings-card")
        .role("none")
        .w_full()
        .max_w(460.0)
        .max_h(580.0)
        .gap(16.0)
        .padding(22.0)
        .radius(k.radius.lg)
        .fill(c.layer_01)
        .border(1.0, c.border_weak)
        .on_press(|_: &mut State| {})
        .child(
            row()
                .w_full()
                .center_y()
                .child(text("Settings").font(k.ty.ui_medium).color(c.text_strong))
                .child(el().grow(1.0))
                .child(if state.accounts.len() > 1 {
                    k.interactive(
                        row()
                            .key("settings-account")
                            .role("button")
                            .label("Switch account")
                            .help("Switch account")
                            .h(22.0)
                            .px(6.0)
                            .center_y()
                            .gap(4.0)
                            .radius(k.radius.sm)
                            .child(text(account).font(k.ty.small).color(c.text_faint))
                            .child(icon(&icons::CHEVRON_DOWN, 9.0).color(c.text_faint))
                            .on_press_tx(|state: &mut State, tx| {
                                show_account_menu("settings-account", state, tx)
                            }),
                    )
                } else {
                    row().child(text(account).font(k.ty.small).color(c.text_faint))
                }),
        )
        .child({
            let mut rows = col()
                .w_full()
                .child(toggle_row(
                    "setting-render-ask",
                    "Ask before rendering mail in-app",
                    asking,
                    toggle_render_ask_setting,
                ))
                .child(toggle_row(
                    "setting-read-on-preview",
                    "Mark read when opened",
                    state.read_on_preview,
                    toggle_read_on_preview,
                ))
                .child(toggle_row(
                    "setting-notify-imbox",
                    "Imbox notifications",
                    state.notify_imbox,
                    toggle_notify_imbox,
                ));
            if state.notify_imbox
                && state.notify_permission == Some(rune_notify::Permission::Denied)
            {
                rows = rows.child(
                    text("Notifications are blocked in macOS System Settings.")
                        .font(k.ty.small)
                        .color(c.text_faint)
                        .pt(4.0)
                        .pb(6.0),
                );
            }
            rows = rows.child(toggle_row(
                "setting-dock-badge",
                "Dock badge",
                state.dock_badge,
                toggle_dock_badge,
            ));
            if state.background_supported {
                rows = rows.child(toggle_row(
                    "setting-background",
                    "Run in background",
                    state.background_agent,
                    toggle_background_agent,
                ));
                if state.background_agent && state.background_blocked {
                    rows = rows.child(
                        text("Switched off in macOS System Settings › Login Items.")
                            .font(k.ty.small)
                            .color(c.text_faint)
                            .pt(4.0)
                            .pb(6.0),
                    );
                }
            }
            if state.updater.is_some() {
                rows = rows.child(toggle_row(
                    "setting-auto-updates",
                    "Check for updates automatically",
                    state.auto_check_updates,
                    toggle_auto_check_updates,
                ));
            }
            rows.child(
                row()
                    .w_full()
                    .h(34.0)
                    .center_y()
                    .child(
                        text(format!("Version {}", env!("CARGO_PKG_VERSION")))
                            .font(k.ty.ui)
                            .color(c.text_base),
                    )
                    .child(el().grow(1.0))
                    .child(
                        k.interactive(
                            el().key("setting-check-updates")
                                .role("button")
                                .label("Check for updates")
                                .h(26.0)
                                .px(10.0)
                                .center()
                                .radius(k.radius.sm)
                                .fill(c.layer_02)
                                .border(1.0, c.border_weak)
                                .child(
                                    text("Check for updates")
                                        .font(k.ty.small)
                                        .color(c.text_base),
                                )
                                .on_press_tx(check_for_updates),
                        ),
                    ),
            )
        })
        .child(
            col()
                .w_full()
                .gap(8.0)
                .child(
                    text("Always rendered as sent")
                        .font(k.ty.small)
                        .color(c.text_faint),
                )
                .child(
                    col()
                        .w_full()
                        .max_h(150.0)
                        .scroll(ScrollSpec {
                            stick_bottom: false,
                        })
                        .child(sender_list),
                ),
        )
        .child(
            row()
                .w_full()
                .pt(8.0)
                .gap(8.0)
                .center_y()
                .border_sides([1.0, 0.0, 0.0, 0.0], c.border_muted)
                .child(
                    k.interactive(
                        el().key("clear-cache")
                            .role("button")
                            .label("Clear mail cache")
                            .h(30.0)
                            .px(12.0)
                            .center()
                            .radius(k.radius.sm)
                            .fill(c.layer_02)
                            .border(1.0, c.border_weak)
                            .child(text("Clear cache").font(k.ty.small).color(c.text_base))
                            .on_press(clear_cache),
                    ),
                )
                .child(
                    k.interactive(
                        el().key("sign-out")
                            .role("button")
                            .label("Sign out")
                            .h(30.0)
                            .px(12.0)
                            .center()
                            .radius(k.radius.sm)
                            .fill(c.layer_02)
                            .border(1.0, c.border_weak)
                            .child(text("Sign out").font(k.ty.small).color(c.text_base))
                            .on_press(sign_out),
                    ),
                )
                .child(el().grow(1.0))
                .child(
                    text("Unofficial HEY client")
                        .font(k.ty.small)
                        .color(c.text_faint),
                ),
        );

    el().key("settings-scrim")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .fill(c.scrim)
        .center()
        .padding(24.0)
        .on_press(|state: &mut State| state.show_settings = false)
        .role("dialog")
        .label("Settings")
        .modal(true, |state: &mut State| state.show_settings = false)
        .child(card)
}

pub(crate) fn help_overlay(k: &'static Kit) -> El {
    let c = &k.c;
    let groups: [(&str, &[(&str, &str)]); 5] = [
        (
            "Navigate",
            &[
                ("1–6 / s", "Switch box or Screener"),
                ("Tab / ⇧Tab", "Cycle top sections"),
                ("↑ / ↓   j / k", "Move in list or scroll thread"),
                ("Space / Enter / →", "Open thread"),
                ("Esc / Space / ←", "Back to list"),
                ("[ / ]", "Previous / next thread"),
                ("PgUp / PgDn", "Page list or scroll thread"),
                ("Home / End", "Jump to top or bottom"),
            ],
        ),
        (
            "Triage",
            &[
                ("e / u", "Mark seen / unseen"),
                ("i / d / p", "Move to Imbox / Feed / Paper Trail"),
                ("l / a", "Move to Reply Later / Set Aside"),
                ("t", "Trash"),
                ("!", "Spam"),
                ("- / +", "Ignore / stop ignoring"),
                ("x / ⌘A", "Select rows for bulk triage"),
                ("z", "Bubble Up (schedule or now)"),
            ],
        ),
        (
            "Compose",
            &[
                ("n", "New message"),
                ("D", "Open drafts"),
                ("r / f", "Reply / forward"),
                ("⌘↩", "Send"),
            ],
        ),
        (
            "Screener & View",
            &[
                ("o", "Render email as sent"),
                ("s", "Open Screener"),
                ("a / x / !", "Approve / deny / spam (Screener)"),
                ("c / h", "Clear queue / waiting–history (Screener)"),
            ],
        ),
        (
            "App",
            &[
                ("L", "Labels, collections & saved content"),
                ("/  or  ⌘F", "Search mail"),
                ("⌘K", "Command palette"),
                (",", "Settings"),
                ("⌘R", "Refresh"),
                ("?", "Keyboard shortcuts"),
                ("⌘Q", "Quit"),
            ],
        ),
    ];

    let mut body = col().w_full().gap(16.0);
    for (title, shortcuts) in groups {
        let mut group = col().w_full().gap(6.0).child(
            text(title)
                .font(k.ty.small_medium)
                .color(c.text_faint)
                .w_full(),
        );
        for (keys, action) in shortcuts {
            group = group.child(
                row()
                    .key(format!("help-{keys}"))
                    .w_full()
                    .h(22.0)
                    .center_y()
                    .gap(12.0)
                    .child(
                        text(*keys)
                            .font(k.ty.mono)
                            .color(c.text_strong)
                            .w(116.0)
                            .shrink()
                            .truncate(),
                    )
                    .child(text(*action).font(k.ty.ui).color(c.text_muted).grow(1.0)),
            );
        }
        body = body.child(group);
    }

    let card = col()
        .key("help-card")
        .role("none")
        .w_full()
        .max_w(540.0)
        .max_h(600.0)
        .gap(14.0)
        .padding(22.0)
        .radius(k.radius.lg)
        .fill(c.layer_01)
        .border(1.0, c.border_weak)
        .on_press(|_: &mut State| {})
        .child(text("Keyboard").font(k.ty.ui_medium).color(c.text_strong))
        .child(
            col()
                .w_full()
                .h(420.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(body),
        );

    el().key("help-scrim")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .fill(c.scrim)
        .center()
        .padding(24.0)
        .on_press(|state: &mut State| state.show_help = false)
        .role("dialog")
        .label("Keyboard shortcuts")
        .modal(true, |state: &mut State| state.show_help = false)
        .child(card)
}

pub(crate) fn draft_prompt_overlay(k: &'static Kit) -> El {
    let c = &k.c;
    let button = |key: &'static str, label: &'static str, primary: bool| {
        k.interactive(
            el().key(key)
                .role("button")
                .label(label)
                .h(32.0)
                .px(14.0)
                .center()
                .radius(k.radius.sm)
                .fill(if primary { c.bg_inverse } else { c.layer_02 })
                .border(1.0, if primary { c.bg_inverse } else { c.border_weak })
                .child(text(label).font(k.ty.ui_medium).color(if primary {
                    c.text_inverse
                } else {
                    c.text_base
                })),
        )
    };

    let card = col()
        .key("draft-prompt-card")
        .role("none")
        .w_full()
        .max_w(400.0)
        .gap(14.0)
        .padding(22.0)
        .radius(k.radius.lg)
        .fill(c.layer_01)
        .border(1.0, c.border_weak)
        .on_press(|_: &mut State| {})
        .child(
            text("Save this draft?")
                .font(k.ty.ui_medium)
                .color(c.text_strong),
        )
        .child(
            text("Keep it for later, or discard it.")
                .font(k.ty.ui)
                .color(c.text_muted)
                .w_full(),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .child(
                    button("draft-save", "Save draft", true)
                        .on_press(|state: &mut State| save_draft_and_close(state)),
                )
                .child(
                    button("draft-discard", "Discard", false)
                        .on_press(|state: &mut State| discard_draft(state)),
                )
                .child(el().grow(1.0))
                .child(
                    k.interactive(
                        el().key("draft-cancel")
                            .role("button")
                            .label("Cancel")
                            .h(32.0)
                            .px(10.0)
                            .center()
                            .radius(k.radius.sm)
                            .child(text("Cancel").font(k.ty.ui).color(c.text_muted))
                            .on_press(cancel_discard),
                    ),
                ),
        );

    el().key("draft-prompt-scrim")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .fill(c.scrim)
        .center()
        .padding(24.0)
        .role("dialog")
        .label("Save this draft?")
        .modal(true, cancel_discard)
        .on_press(cancel_discard)
        .child(card)
}

pub(crate) fn screener_clear_overlay(k: &'static Kit) -> El {
    let c = &k.c;
    let card = col()
        .key("screener-clear-card")
        .role("none")
        .w_full()
        .max_w(400.0)
        .gap(14.0)
        .padding(22.0)
        .radius(k.radius.lg)
        .fill(c.layer_01)
        .border(1.0, c.border_weak)
        .on_press(|_: &mut State| {})
        .child(
            text("Clear everyone waiting?")
                .font(k.ty.ui_medium)
                .color(c.text_strong),
        )
        .child(
            text("They will be screened again the next time they email you.")
                .font(k.ty.ui)
                .color(c.text_muted)
                .w_full(),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .child(
                    k.interactive(
                        el().key("screener-clear-confirm")
                            .role("button")
                            .label("Clear queue")
                            .h(32.0)
                            .px(14.0)
                            .center()
                            .radius(k.radius.sm)
                            .fill(c.bg_inverse)
                            .child(
                                text("Clear queue")
                                    .font(k.ty.ui_medium)
                                    .color(c.text_inverse),
                            )
                            .on_press(confirm_screener_clear),
                    ),
                )
                .child(
                    k.interactive(
                        el().key("screener-clear-cancel")
                            .role("button")
                            .label("Cancel")
                            .h(32.0)
                            .px(12.0)
                            .center()
                            .radius(k.radius.sm)
                            .child(text("Cancel").font(k.ty.ui).color(c.text_muted))
                            .on_press(cancel_screener_clear),
                    ),
                ),
        );

    el().key("screener-clear-scrim")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .fill(c.scrim)
        .center()
        .padding(24.0)
        .role("dialog")
        .label("Clear everyone waiting?")
        .modal(true, cancel_screener_clear)
        .on_press(cancel_screener_clear)
        .child(card)
}

pub(crate) fn bulk_bar_overlay(state: &State, k: &'static Kit) -> El {
    let c = &k.c;
    let count = state.selected_ids.len();
    let hairline = || {
        el().role("none")
            .w(1.0)
            .h(14.0)
            .shrink()
            .fill(c.border_muted)
    };
    let button =
        |key: &'static str, label: &'static str, shortcut: &'static str, action: PostingAction| {
            k.interactive(
                el().key(key)
                    .role("button")
                    .label(label)
                    .help(label)
                    .help_keys([shortcut])
                    .h(24.0)
                    .px(8.0)
                    .center()
                    .radius(k.radius.sm)
                    .child(text(label).font(k.ty.small).color(c.text_base))
                    .on_press(move |state: &mut State| {
                        let _ = run_posting_action(state, action);
                    }),
            )
        };

    let move_menu = k.interactive(
        el().key("bulk-move")
            .role("button")
            .label("Move")
            .help("Move")
            .h(24.0)
            .px(8.0)
            .center()
            .radius(k.radius.sm)
            .child(text("Move ▾").font(k.ty.small).color(c.text_base))
            .on_press_tx(|_state: &mut State, tx| {
                let menu = PopupMenu::new()
                    .item(PopupItem::new("imbox", "Imbox"))
                    .item(PopupItem::new("feed", "Feed"))
                    .item(PopupItem::new("paper-trail", "Paper Trail"))
                    .item(PopupItem::new("reply-later", "Reply Later"))
                    .item(PopupItem::new("set-aside", "Set Aside"));
                tx.popup_menu(menu, "bulk-move", |state, picked, _| {
                    let mailbox = match picked {
                        Some("imbox") => Some(Mailbox::Imbox),
                        Some("feed") => Some(Mailbox::Feed),
                        Some("paper-trail") => Some(Mailbox::PaperTrail),
                        Some("reply-later") => Some(Mailbox::ReplyLater),
                        Some("set-aside") => Some(Mailbox::SetAside),
                        _ => None,
                    };
                    if let Some(mailbox) = mailbox {
                        let _ = run_posting_action(state, PostingAction::Move(mailbox));
                    }
                })
            }),
    );

    let card = row()
        .key("bulk-bar")
        .role("group")
        .gap(6.0)
        .px(12.0)
        .py(6.0)
        .center_y()
        .radius(k.radius.md)
        .fill(c.layer_01)
        .border(1.0, c.border_weak)
        .child(
            text(if count == 1 {
                "1 selected".to_owned()
            } else {
                format!("{count} selected")
            })
            .font(k.ty.small_medium)
            .color(c.text_strong),
        )
        .child(hairline())
        .child(button("bulk-seen", "Seen", "E", PostingAction::Seen))
        .child(move_menu)
        .child(
            k.interactive(
                el().key("bulk-bubble")
                    .role("button")
                    .label("Bubble Up")
                    .help("Bubble Up")
                    .help_keys(["Z"])
                    .h(24.0)
                    .px(8.0)
                    .center()
                    .radius(k.radius.sm)
                    .child(text("Bubble Up").font(k.ty.small).color(c.text_base))
                    .on_press_tx(|state: &mut State, tx| {
                        if run_posting_action(state, PostingAction::BubbleUp) {
                            tx.focus("bubble-date", false);
                        }
                    }),
            ),
        )
        .child(button("bulk-trash", "Trash", "T", PostingAction::Trash))
        .child(button("bulk-spam", "Spam", "!", PostingAction::Spam))
        .child(hairline())
        .child(
            k.interactive(
                el().key("bulk-close")
                    .role("button")
                    .label("Clear selection")
                    .help("Clear selection")
                    .help_keys(["Esc"])
                    .size(22.0, 22.0)
                    .center()
                    .radius(k.radius.sm)
                    .child(icon(&icons::CLOSE_SMALL, 12.0).color(c.text_faint))
                    .on_press(clear_selection),
            ),
        );

    el().key("bulk-layer")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .child(
            col()
                .w_full()
                .h_full()
                .child(el().grow(1.0))
                .child(row().w_full().center().pb(24.0).child(card)),
        )
}

pub(crate) fn label_prompt_overlay(state: &State, k: &'static Kit) -> El {
    let c = &k.c;
    let ids = state.label_prompt.clone().unwrap_or_default();
    let input = text_input(&state.label_new_name, k.ty.ui)
        .key("label-query")
        .color(c.text_strong)
        .caret(c.text_strong, c.text_strong.alpha(0.18))
        .label("Add or create label")
        .grow(1.0)
        .min_w(0.0)
        .single_line()
        .placeholder("Add or create label…", c.text_faint)
        .placeholder_font(k.ty.ui)
        .on_edit(|state: &mut State| &mut state.label_new_name)
        .on_input_change(|state: &mut State, _| {
            state.label_cursor = 0;
            state.label_error = None;
        })
        .on_submit(|state: &mut State, tx: &mut Tx| {
            let event = KeyEvent {
                key: Key::Enter,
                mods: Default::default(),
            };
            label_prompt_key(state, &event, tx);
        })
        .on_key_preview(|state: &mut State, event, tx| label_prompt_key(state, event, tx));

    let mut header = row()
        .key("label-picker-header")
        .w_full()
        .px(14.0)
        .py(12.0)
        .center_y()
        .gap(10.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], c.border_muted)
        .child(icon(&TAG, 15.0).color(c.text_muted))
        .child(input);
    if ids.len() > 1 {
        header = header.child(
            el().h(20.0)
                .px(7.0)
                .center()
                .radius(5.0)
                .fill(c.layer_02)
                .child(
                    text(format!("{} threads", ids.len()))
                        .font(k.ty.small)
                        .color(c.text_muted),
                ),
        );
    }

    let items = crate::label_picker_items(&state.library.labels, &state.label_new_name.text);
    let cursor = state.label_cursor.min(items.len().saturating_sub(1));
    let mut list = col()
        .key("label-picker-list")
        .w_full()
        .padding(6.0)
        .gap(2.0);
    for (index, item) in items.iter().enumerate() {
        let active = index == cursor;
        match item {
            crate::LabelPickerItem::Existing(label) => {
                let id = label.id;
                let name = label.name.clone();
                let mut row_el = row()
                    .key(format!("label-picker-{id}"))
                    .role("button")
                    .label(&name)
                    .w_full()
                    .h(34.0)
                    .px(10.0)
                    .center_y()
                    .gap(9.0)
                    .radius(k.radius.sm)
                    .fill(if active { c.layer_02 } else { c.layer_01 })
                    .child(
                        text(name.clone())
                            .font(if active { k.ty.ui_medium } else { k.ty.ui })
                            .color(if active { c.text_strong } else { c.text_base })
                            .grow(1.0)
                            .min_w(0.0)
                            .truncate(),
                    );
                if let Some(count) = label.postings_count {
                    row_el =
                        row_el.child(text(count.to_string()).font(k.ty.small).color(c.text_muted));
                }
                if active {
                    row_el = row_el.child(picker_kbd(k, "↵", true));
                }
                list =
                    list.child(k.interactive(row_el.on_press(move |state: &mut State| {
                        submit_label_add(state, id, name.clone())
                    })));
            }
            crate::LabelPickerItem::Create(name) => {
                let mut row_el = row()
                    .key("label-picker-create")
                    .role("button")
                    .label(format!("Create {name}"))
                    .w_full()
                    .h(34.0)
                    .px(10.0)
                    .center_y()
                    .gap(9.0)
                    .radius(k.radius.sm)
                    .fill(if active { c.layer_02 } else { c.layer_01 })
                    .child(icon(&icons::PLUS_SMALL, 14.0).color(c.text_muted))
                    .child(
                        text(format!("Create “{name}”"))
                            .font(if active { k.ty.ui_medium } else { k.ty.ui })
                            .color(if active { c.text_strong } else { c.text_base })
                            .grow(1.0)
                            .min_w(0.0)
                            .truncate(),
                    );
                if active {
                    row_el = row_el.child(picker_kbd(k, "↵", true));
                }
                list = list.child(k.interactive(row_el.on_press(submit_label_create)));
            }
            crate::LabelPickerItem::RemoveAll => {
                list = list.child(
                    el().role("none")
                        .w_full()
                        .h(1.0)
                        .mx(6.0)
                        .my(4.0)
                        .fill(c.border_muted),
                );
                let mut row_el = row()
                    .key("label-picker-remove-all")
                    .role("button")
                    .label("Remove all labels")
                    .w_full()
                    .h(34.0)
                    .px(10.0)
                    .center_y()
                    .gap(9.0)
                    .radius(k.radius.sm)
                    .fill(if active { c.layer_02 } else { c.layer_01 })
                    .child(
                        text("Remove all labels")
                            .font(if active { k.ty.ui_medium } else { k.ty.ui })
                            .color(if active { c.text_strong } else { c.text_muted })
                            .grow(1.0),
                    );
                if active {
                    row_el = row_el.child(picker_kbd(k, "↵", true));
                }
                list = list.child(k.interactive(row_el.on_press(submit_label_remove_all)));
            }
        }
    }
    if items.is_empty() {
        list = list.child(
            row().w_full().h(34.0).px(10.0).center_y().child(
                text("No matching labels")
                    .font(k.ty.small)
                    .color(c.text_faint),
            ),
        );
    }
    if let Some(error) = &state.label_error {
        list = list.child(
            row()
                .w_full()
                .h(28.0)
                .px(10.0)
                .center_y()
                .child(text(error.clone()).font(k.ty.small).color(c.danger.fg)),
        );
    }

    let card = col()
        .key("label-card")
        .role("none")
        .w_full()
        .max_w(420.0)
        .radius(k.radius.lg)
        .fill(c.layer_01)
        .border(1.0, c.border_weak)
        .on_press(|_: &mut State| {})
        .child(header)
        .child(
            col()
                .w_full()
                .max_h(280.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(list),
        );

    el().key("label-scrim")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .fill(c.scrim)
        .center()
        .padding(24.0)
        .role("dialog")
        .label("Label thread")
        .modal(true, close_label_prompt)
        .on_press(close_label_prompt)
        .child(card)
}

pub(crate) fn clip_prompt_overlay(state: &State, k: &'static Kit) -> El {
    let c = &k.c;
    let input = text_input(&state.clip_content, k.ty.ui)
        .key("clip-content")
        .color(c.text_strong)
        .caret(c.text_strong, c.text_strong.alpha(0.18))
        .label("Clip content")
        .w_full()
        .h_full()
        .placeholder("Paste or write the passage to save", c.text_faint)
        .placeholder_font(k.ty.ui)
        .on_edit(|state: &mut State| &mut state.clip_content)
        .on_submit(|state: &mut State, _| submit_clip(state));

    let header = row()
        .key("clip-header")
        .w_full()
        .px(14.0)
        .py(12.0)
        .center_y()
        .gap(9.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], c.border_muted)
        .child(icon(&icons::OUTLINE_QUOTE, 14.0).color(c.text_muted))
        .child(
            text("Save clip")
                .font(k.ty.ui_medium)
                .color(c.text_strong)
                .grow(1.0),
        )
        .child(
            k.interactive(
                el().key("clip-cancel")
                    .role("button")
                    .label("Cancel")
                    .h(24.0)
                    .px(8.0)
                    .center()
                    .radius(k.radius.sm)
                    .child(text("Cancel").font(k.ty.small).color(c.text_muted))
                    .on_press(close_clip_prompt),
            ),
        )
        .child(
            k.interactive(
                row()
                    .key("clip-submit")
                    .role("button")
                    .label("Save clip")
                    .h(24.0)
                    .px(8.0)
                    .center_y()
                    .gap(5.0)
                    .radius(k.radius.sm)
                    .fill(c.layer_02)
                    .border(1.0, c.border_muted)
                    .child(text("Save").font(k.ty.small_medium).color(c.text_strong))
                    .child(picker_kbd(k, "⌘↩", false))
                    .on_press(submit_clip),
            ),
        );

    let mut body = col()
        .w_full()
        .px(14.0)
        .py(12.0)
        .child(el().w_full().h(112.0).child(input));
    if let Some(error) = &state.clip_error {
        body = body.child(
            row()
                .w_full()
                .pt(8.0)
                .child(text(error.clone()).font(k.ty.small).color(c.danger.fg)),
        );
    }

    let card = col()
        .key("clip-card")
        .role("none")
        .w_full()
        .max_w(420.0)
        .radius(k.radius.lg)
        .fill(c.layer_01)
        .border(1.0, c.border_weak)
        .on_press(|_: &mut State| {})
        .child(header)
        .child(body);

    el().key("clip-scrim")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .fill(c.scrim)
        .center()
        .padding(24.0)
        .role("dialog")
        .label("Save clip")
        .modal(true, close_clip_prompt)
        .on_press(close_clip_prompt)
        .child(card)
}

pub(crate) fn bubble_prompt_overlay(state: &State, k: &'static Kit) -> El {
    let c = &k.c;
    let ids = state.bubble_prompt.clone().unwrap_or_default();
    let today = chrono::Local::now().date_naive();
    let input = text_input(&state.bubble_date, k.ty.ui)
        .key("bubble-date")
        .color(c.text_strong)
        .caret(c.text_strong, c.text_strong.alpha(0.18))
        .label("Bubble up date")
        .grow(1.0)
        .min_w(0.0)
        .single_line()
        .placeholder("Bubble up, or type YYYY-MM-DD…", c.text_faint)
        .placeholder_font(k.ty.ui)
        .on_edit(|state: &mut State| &mut state.bubble_date)
        .on_input_change(|state: &mut State, _| {
            state.bubble_cursor = 0;
            state.bubble_error = None;
        })
        .on_key_preview(|state: &mut State, event, tx| bubble_prompt_key(state, event, tx));

    let mut header = row()
        .key("bubble-picker-header")
        .w_full()
        .px(14.0)
        .py(12.0)
        .center_y()
        .gap(10.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], c.border_muted)
        .child(icon(&CLOCK, 15.0).color(c.text_muted))
        .child(input);
    if ids.len() > 1 {
        header = header.child(
            el().h(20.0)
                .px(7.0)
                .center()
                .radius(5.0)
                .fill(c.layer_02)
                .child(
                    text(format!("{} threads", ids.len()))
                        .font(k.ty.small)
                        .color(c.text_muted),
                ),
        );
    }

    let mut list = col()
        .key("bubble-picker-list")
        .w_full()
        .padding(6.0)
        .gap(2.0);
    if state.bubble_date.text.trim().is_empty() {
        let presets = [
            ("Now", "Top of Imbox".to_owned(), "N", BubbleSchedule::Now),
            (
                "Later today",
                "6:00 PM".to_owned(),
                "T",
                BubbleSchedule::LaterToday(today.format("%Y-%m-%d").to_string()),
            ),
            (
                "Tomorrow",
                bubble_preset_tomorrow_meta(today),
                "M",
                BubbleSchedule::Tomorrow,
            ),
            (
                "This weekend",
                "Sat, 9:00 AM".to_owned(),
                "W",
                BubbleSchedule::Weekend,
            ),
            (
                "Next week",
                "Mon, 9:00 AM".to_owned(),
                "K",
                BubbleSchedule::NextWeek,
            ),
        ];
        for (index, (label, meta, keycap, schedule)) in presets.iter().enumerate() {
            let active = state.bubble_cursor == index;
            let row_el = row()
                .key(format!("bubble-preset-{index}"))
                .role("button")
                .label(*label)
                .w_full()
                .h(34.0)
                .px(10.0)
                .center_y()
                .gap(9.0)
                .radius(k.radius.sm)
                .fill(if active { c.layer_02 } else { c.layer_01 })
                .child(
                    text(*label)
                        .font(if active { k.ty.ui_medium } else { k.ty.ui })
                        .color(if active { c.text_strong } else { c.text_base })
                        .w(96.0)
                        .shrink(),
                )
                .child(el().grow(1.0))
                .child(text(meta.clone()).font(k.ty.small).color(c.text_muted))
                .child(picker_kbd(k, keycap, active))
                .on_press({
                    let schedule = schedule.clone();
                    move |state: &mut State| submit_bubble_schedule(state, schedule.clone())
                });
            list = list.child(k.interactive(row_el));
        }
        if state.mailbox == Mailbox::BubbleUp {
            let active = state.bubble_cursor == 5;
            list = list
                .child(
                    el().role("none")
                        .w_full()
                        .h(1.0)
                        .mx(6.0)
                        .my(4.0)
                        .fill(c.border_muted),
                )
                .child(
                    k.interactive(
                        row()
                            .key("bubble-cancel")
                            .role("button")
                            .label("Cancel bubble up")
                            .w_full()
                            .h(34.0)
                            .px(10.0)
                            .center_y()
                            .gap(9.0)
                            .radius(k.radius.sm)
                            .fill(if active { c.layer_02 } else { c.layer_01 })
                            .child(
                                text("Cancel bubble up")
                                    .font(if active { k.ty.ui_medium } else { k.ty.ui })
                                    .color(if active { c.text_strong } else { c.text_muted })
                                    .grow(1.0),
                            )
                            .child(picker_kbd(k, "C", active))
                            .on_press(submit_bubble_pop),
                    ),
                );
        }
    } else if let Some((date, title, meta)) =
        bubble_custom_date_preview(&state.bubble_date.text, today)
    {
        list = list.child(
            k.interactive(
                row()
                    .key("bubble-custom-date")
                    .role("button")
                    .label(&title)
                    .w_full()
                    .h(34.0)
                    .px(10.0)
                    .center_y()
                    .gap(9.0)
                    .radius(k.radius.sm)
                    .fill(c.layer_02)
                    .child(
                        text(title)
                            .font(k.ty.ui_medium)
                            .color(c.text_strong)
                            .grow(1.0)
                            .min_w(0.0)
                            .truncate(),
                    )
                    .child(text(meta).font(k.ty.small).color(c.text_muted))
                    .child(picker_kbd(k, "↵", true))
                    .on_press(move |state: &mut State| {
                        submit_bubble_schedule(state, BubbleSchedule::OnDate(date.clone()))
                    }),
            ),
        );
    } else {
        list = list.child(
            row().w_full().h(34.0).px(10.0).center_y().child(
                text("Type a date as YYYY-MM-DD")
                    .font(k.ty.small)
                    .color(c.text_faint),
            ),
        );
    }
    if let Some(error) = &state.bubble_error {
        list = list.child(
            row()
                .w_full()
                .h(28.0)
                .px(10.0)
                .center_y()
                .child(text(error.clone()).font(k.ty.small).color(c.danger.fg)),
        );
    }

    let card = col()
        .key("bubble-card")
        .role("none")
        .w_full()
        .max_w(420.0)
        .radius(k.radius.lg)
        .fill(c.layer_01)
        .border(1.0, c.border_weak)
        .on_press(|_: &mut State| {})
        .child(header)
        .child(list);

    el().key("bubble-scrim")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .fill(c.scrim)
        .center()
        .padding(24.0)
        .role("dialog")
        .label("Bubble Up")
        .modal(true, close_bubble_prompt)
        .on_press(close_bubble_prompt)
        .child(card)
}

pub(crate) fn toast_overlay(state: &State, k: &'static Kit) -> El {
    let c = &k.c;
    let Some(toast) = &state.toast else {
        return el();
    };
    let mut card = row()
        .key("toast")
        .role("group")
        .gap(10.0)
        .px(14.0)
        .py(8.0)
        .center_y()
        .radius(k.radius.md)
        .fill(c.layer_01)
        .border(1.0, c.border_weak)
        .child(
            text(toast.message.clone())
                .font(k.ty.small)
                .color(c.text_base),
        );
    if let Some(action) = &toast.action {
        let action_label = match action {
            crate::ToastAction::UndoPosting { .. } => "Undo",
            crate::ToastAction::RevealPath(_) => "Show in Finder",
        };
        card = card.child(
            k.interactive(
                el().key("toast-undo")
                    .role("button")
                    .label(action_label)
                    .h(24.0)
                    .px(8.0)
                    .center()
                    .radius(k.radius.sm)
                    .child(
                        text(action_label)
                            .font(k.ty.small_medium)
                            .color(c.text_strong),
                    )
                    .on_press_tx(run_toast_action),
            ),
        );
    }
    card = card.child(
        k.interactive(
            el().key("toast-dismiss")
                .role("button")
                .label("Dismiss")
                .size(22.0, 22.0)
                .center()
                .radius(k.radius.sm)
                .child(icon(&icons::CLOSE_SMALL, 12.0).color(c.text_faint))
                .on_press(dismiss_toast),
        ),
    );

    el().key("toast-layer")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .child(
            col()
                .w_full()
                .h_full()
                .child(el().grow(1.0))
                .child(row().w_full().center().pb(24.0).child(card)),
        )
}

pub(crate) fn palette_overlay(state: &State, k: &'static Kit) -> El {
    let c = &k.c;
    let context = if state.screener.open {
        commands::Context::Screener
    } else {
        commands::Context::Mail
    };
    let results = commands::filter(&state.palette_query.text, context);
    let cursor = state.palette_cursor.min(results.len().saturating_sub(1));

    let mut list = col().w_full().gap(1.0);
    if results.is_empty() {
        list = list.child(
            row().w_full().h(40.0).center().child(
                text("No matching commands")
                    .font(k.ty.ui)
                    .color(c.text_faint),
            ),
        );
    } else {
        for (index, command) in results.iter().enumerate() {
            let selected = index == cursor;
            let action = command.action;
            list = list.child(
                k.interactive(
                    row()
                        .key(format!("palette-{index}"))
                        .role("button")
                        .label(command.title)
                        .w_full()
                        .h(34.0)
                        .px(12.0)
                        .center_y()
                        .radius(k.radius.sm)
                        .fill(if selected { c.layer_02 } else { c.layer_01 })
                        .child(
                            text(command.title)
                                .font(if selected { k.ty.ui_medium } else { k.ty.ui })
                                .color(if selected { c.text_strong } else { c.text_base })
                                .grow(1.0),
                        )
                        .child(text(command.shortcut).font(k.ty.mono).color(c.text_faint))
                        .on_press_tx(move |state: &mut State, tx| {
                            run_palette_action(state, action, tx);
                        }),
                ),
            );
        }
    }

    let card = col()
        .key("palette-card")
        .role("none")
        .w_full()
        .max_w(540.0)
        .max_h(480.0)
        .gap(10.0)
        .padding(16.0)
        .radius(k.radius.lg)
        .fill(c.layer_01)
        .border(1.0, c.border_weak)
        .on_press(|_: &mut State| {})
        .child(
            row()
                .w_full()
                .pb(10.0)
                .gap(8.0)
                .center_y()
                .border_sides([0.0, 0.0, 1.0, 0.0], c.border_muted)
                .child(icon(&icons::MAGNIFYING_GLASS, 14.0).color(c.text_faint))
                .child(
                    text_input(&state.palette_query, k.ty.ui)
                        .key("palette-query")
                        .color(c.text_strong)
                        .caret(c.text_strong, c.text_strong.alpha(0.18))
                        .label("Command palette")
                        .grow(1.0)
                        .min_w(0.0)
                        .single_line()
                        .placeholder("Type a command…", c.text_faint)
                        .placeholder_font(k.ty.ui)
                        .on_edit(|state: &mut State| &mut state.palette_query)
                        .on_key_preview(palette_key),
                ),
        )
        .child(
            col()
                .w_full()
                .h(340.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(list),
        );

    el().key("palette-scrim")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .fill(c.scrim)
        .center()
        .padding(24.0)
        .role("dialog")
        .label("Command palette")
        .modal(true, close_palette)
        .on_press(close_palette)
        .child(card)
}
