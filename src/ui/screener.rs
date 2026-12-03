use super::*;

pub(crate) fn screener_status_label(status: &str) -> String {
    match status.to_ascii_lowercase().as_str() {
        "" | "pending" => "Waiting to be screened".to_owned(),
        "approved" => "Approved".to_owned(),
        "denied" => "Denied".to_owned(),
        "spam" | "denied_spam" | "denied-as-spam" => "Denied as spam".to_owned(),
        other => {
            let mut chars = other.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        }
    }
}

pub(crate) fn screener_view(state: &State, k: &'static Kit, titlebar_inset: f32) -> El {
    let c = &k.c;
    let waiting_active = state.screener.tab == ScreenerTab::Waiting;
    let top_bar = unified_top_bar(state, k, titlebar_inset);

    let mut sub_bar = row()
        .key("screener-header")
        .w_full()
        .h(34.0)
        .shrink()
        .pl(LIST_LEFT_GUTTER)
        .pr(20.0)
        .center_y()
        .gap(10.0);

    if !waiting_active {
        sub_bar = sub_bar
            .child(
                k.interactive(
                    row()
                        .key("screener-tab-waiting")
                        .role("button")
                        .label("Back to Waiting")
                        .help("Back to Waiting")
                        .help_keys(["H"])
                        .h(24.0)
                        .px(6.0)
                        .center_y()
                        .gap(5.0)
                        .radius(k.radius.sm)
                        .child(icon(&icons::ARROW_LEFT, 12.0).color(c.text_muted))
                        .child(text("Waiting").font(k.ty.small_medium).color(c.text_muted))
                        .on_key_preview(crate::preview_key)
                        .on_press(|state: &mut State| {
                            set_screener_tab(state, ScreenerTab::Waiting);
                        }),
                ),
            )
            .child(text("History").font(k.ty.small).color(c.text_faint))
            .child(el().grow(1.0));
    } else {
        sub_bar = sub_bar.child(el().grow(1.0));
        if !state.screener.waiting.is_empty() {
            sub_bar = sub_bar.child(
                k.interactive(
                    el().key("screener-clear-top")
                        .role("button")
                        .label("Clear queue")
                        .help("Clear everyone waiting")
                        .help_keys(["C"])
                        .h(24.0)
                        .px(8.0)
                        .center()
                        .radius(k.radius.sm)
                        .child(text("Clear").font(k.ty.small).color(c.text_faint))
                        .on_press(|state: &mut State| {
                            let _ = run_screener_action(state, ScreenerAction::Clear);
                        }),
                ),
            );
        }
        sub_bar = sub_bar.child(
            k.interactive(
                el().key("screener-tab-history")
                    .role("button")
                    .label("History")
                    .help("Screener history")
                    .help_keys(["H"])
                    .h(24.0)
                    .px(8.0)
                    .center()
                    .radius(k.radius.sm)
                    .child(text("History").font(k.ty.small).color(c.text_faint))
                    .on_key_preview(crate::preview_key)
                    .on_press(|state: &mut State| set_screener_tab(state, ScreenerTab::History)),
            ),
        );
    }

    let entries = state.screener.entries();
    let list_body = if state.screener.loading && entries.is_empty() {
        col()
            .key("screener-scroll")
            .w_full()
            .grow(1.0)
            .center()
            .child(text("Loading…").font(k.ty.ui).color(c.text_faint))
    } else if entries.is_empty() {
        let hand_ratio = brand::HAND_W as f32 / brand::HAND_H as f32;
        col()
            .key("screener-scroll")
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
            .child(
                text(if waiting_active {
                    "All clear — no new senders"
                } else {
                    "No decisions yet"
                })
                .font(k.ty.ui)
                .color(c.text_faint),
            )
    } else {
        let rows = col()
            .key("screener-rows")
            .w_full()
            .growth(GrowthSpec::default())
            .virtual_rows(
                entries.len(),
                LIST_ROW_HEIGHT,
                |state: &State, index| {
                    format!("screener-{}", state.screener.entries()[index].id).into()
                },
                move |state: &State, index| screener_row(state, k, index),
            );
        col()
            .key("screener-scroll")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .child(rows)
    };

    let mut page = col()
        .key("screener-canvas")
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .fill(c.page)
        .child(top_bar);

    if let Some(error) = &state.screener.error {
        page = page.child(error_banner(error, k));
    }

    page.child(sub_bar).child(list_body)
}

pub(crate) fn screener_row(state: &State, k: &'static Kit, index: usize) -> El {
    let entry = &state.screener.entries()[index];
    let c = &k.c;
    let selected = state.screener.cursor == Some(index);
    let key = format!("screener-{}", entry.id);
    let name = entry.sender();
    let show_email = name != entry.email_address;
    let label = if show_email {
        format!("{name}, {}", entry.email_address)
    } else {
        name.clone()
    };

    let status_text = match state.screener.tab {
        ScreenerTab::Waiting => String::new(),
        ScreenerTab::History => {
            let status = screener_status_label(&entry.status);
            let date = format_date(entry.decided_at.as_deref());
            if date.is_empty() {
                status
            } else {
                format!("{status} · {date}")
            }
        }
    };

    let mut trailing = row().shrink().center_y().gap(6.0);
    if selected {
        trailing = trailing
            .child(
                k.interactive(
                    el().key(format!("screener-approve-{}", entry.id))
                        .role("button")
                        .label("Approve sender")
                        .help("Approve sender")
                        .help_keys(["A"])
                        .h(24.0)
                        .px(10.0)
                        .center()
                        .radius(k.radius.sm)
                        .fill(c.bg_inverse)
                        .child(
                            text("Approve")
                                .font(k.ty.small_medium)
                                .color(c.text_inverse),
                        )
                        .on_press(move |state: &mut State| {
                            state.screener.cursor = Some(index);
                            let _ = run_screener_action(state, ScreenerAction::Approve);
                        }),
                ),
            )
            .child(
                k.interactive(
                    el().key(format!("screener-deny-{}", entry.id))
                        .role("button")
                        .label("Deny sender")
                        .help("Deny sender")
                        .help_keys(["X"])
                        .h(24.0)
                        .px(10.0)
                        .center()
                        .radius(k.radius.sm)
                        .fill(c.layer_02)
                        .border(1.0, c.border_weak)
                        .child(text("Deny").font(k.ty.small_medium).color(c.text_base))
                        .on_press(move |state: &mut State| {
                            state.screener.cursor = Some(index);
                            let _ = run_screener_action(state, ScreenerAction::Deny);
                        }),
                ),
            );
        if entry.is_pending() {
            trailing = trailing
                .child(
                    k.interactive(
                        el().key(format!("screener-spam-{}", entry.id))
                            .role("button")
                            .label("Deny as spam")
                            .help("Deny as spam")
                            .help_keys(["!"])
                            .h(24.0)
                            .px(8.0)
                            .center()
                            .radius(k.radius.sm)
                            .child(text("Spam").font(k.ty.small).color(c.text_muted))
                            .on_press(move |state: &mut State| {
                                state.screener.cursor = Some(index);
                                let _ = run_screener_action(state, ScreenerAction::DenySpam);
                            }),
                    ),
                )
                .child(
                    k.interactive(
                        el().key(format!("screener-open-hey-{}", entry.id))
                            .role("button")
                            .label("Preview in HEY")
                            .help("Preview in HEY")
                            .help_keys(["Space"])
                            .size(24.0, 24.0)
                            .center()
                            .radius(k.radius.sm)
                            .child(icon(&icons::ARROW_UP_RIGHT, 13.0).color(c.text_muted))
                            .on_press_tx(|_: &mut State, tx| {
                                let _ = tx.open_url("https://app.hey.com/screener");
                            }),
                    ),
                );
        }
    }

    if !status_text.is_empty() {
        trailing = trailing.child(
            text(status_text)
                .font(k.ty.small)
                .color(c.text_faint)
                .pl(6.0)
                .shrink(),
        );
    }

    let mut row_el = row()
        .key(key)
        .role("listitem")
        .label(label)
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
        .on_key_preview(crate::preview_key)
        .child(
            text(name)
                .font(if selected { k.ty.ui_medium } else { k.ty.ui })
                .color(if selected { c.text_strong } else { c.text_base })
                .w(210.0)
                .shrink()
                .truncate(),
        );

    if show_email {
        row_el = row_el.child(
            text(entry.email_address.clone())
                .font(k.ty.ui)
                .color(c.text_faint)
                .grow(1.0)
                .min_w(0.0)
                .truncate(),
        );
    } else {
        row_el = row_el.child(el().grow(1.0));
    }

    row_el = row_el.child(trailing);

    k.interactive(row_el)
        .on_press_tx(move |state: &mut State, tx| set_screener_cursor(state, tx, index))
        .on_secondary_press(move |state: &mut State, press, tx| {
            state.screener.cursor = Some(index);
            let mut menu = PopupMenu::new()
                .item(PopupItem::new("approve", "Approve"))
                .item(PopupItem::new("deny", "Deny"))
                .item(PopupItem::new("spam", "Deny as Spam"))
                .separator()
                .item(PopupItem::new("open-hey", "Preview in HEY"));
            if state.screener.tab == ScreenerTab::Waiting {
                menu = menu
                    .separator()
                    .item(PopupItem::new("clear", "Clear Everyone Waiting"));
            }
            tx.popup_menu(menu, press, move |state, picked, tx| match picked {
                Some("approve") => run_palette_action(state, Action::ScreenerApprove, tx),
                Some("deny") => run_palette_action(state, Action::ScreenerDeny, tx),
                Some("spam") => run_palette_action(state, Action::ScreenerSpam, tx),
                Some("clear") => run_palette_action(state, Action::ScreenerClear, tx),
                Some("open-hey") => {
                    let _ = tx.open_url("https://app.hey.com/screener");
                }
                _ => {}
            });
        })
}
