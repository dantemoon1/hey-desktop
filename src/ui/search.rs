use super::*;

pub(crate) fn search_view(state: &State, k: &'static Kit, titlebar_inset: f32) -> El {
    let c = &k.c;
    let top_bar = unified_top_bar(state, k, titlebar_inset);

    let has_query = !state.search.query.text.trim().is_empty()
        || state.search.box_filter.is_some()
        || state.search.date_filter.is_some()
        || state.search.attachment_filter.is_some();

    let mut query_row = row()
        .key("search-query-row")
        .w_full()
        .h(46.0)
        .shrink()
        .center_y()
        .gap(10.0)
        .child(icon(&icons::MAGNIFYING_GLASS, 15.0).color(c.text_muted))
        .child(
            text_input(&state.search.query, k.ty.ui)
                .key("search-query")
                .color(c.text_strong)
                .caret(c.text_strong, c.text_strong.alpha(0.18))
                .label("Search mail")
                .grow(1.0)
                .min_w(0.0)
                .single_line()
                .placeholder(
                    "Search mail — try from:, subject:, or keywords…",
                    c.text_faint,
                )
                .placeholder_font(k.ty.ui)
                .on_edit(|state: &mut State| &mut state.search.query)
                .on_input_change(|state: &mut State, _| search_text_changed(state))
                .on_submit(|state: &mut State, tx| {
                    tx.blur();
                    run_search(state, false);
                })
                .on_key_preview(search_query_key),
        );

    if has_query {
        query_row = query_row.child(
            k.interactive(
                el().key("search-clear")
                    .role("button")
                    .label("Clear search")
                    .help("Clear search")
                    .h(24.0)
                    .px(8.0)
                    .center()
                    .radius(k.radius.sm)
                    .child(text("Clear").font(k.ty.small).color(c.text_muted))
                    .on_press_tx(clear_search),
            ),
        );
    }

    query_row = query_row.child(
        ghost_icon_button(
            k,
            "search-close",
            "Close search",
            &icons::CLOSE_SMALL,
            13.0,
            false,
        )
        .help("Close search")
        .help_keys(["Esc"])
        .on_press_tx(close_search),
    );

    let status = if state.search.loading {
        "Searching…".to_owned()
    } else if state.search.searched && !state.search.results.is_empty() {
        let n = state.search.results.len();
        if state.search.has_more {
            format!("{n}+ results")
        } else if n == 1 {
            "1 result".to_owned()
        } else {
            format!("{n} results")
        }
    } else {
        String::new()
    };

    let refinement_strip = row()
        .key("search-refinements")
        .w_full()
        .h(34.0)
        .shrink()
        .pb(6.0)
        .center_y()
        .gap(6.0)
        .child(search_filter_chip(state, k, SearchChip::Box))
        .child(search_filter_chip(state, k, SearchChip::Date))
        .child(search_filter_chip(state, k, SearchChip::Attachment))
        .child(el().grow(1.0))
        .child(text(status).font(k.ty.small).color(c.text_faint));

    let header = col()
        .key("search-header")
        .w_full()
        .shrink()
        .pl(LIST_LEFT_GUTTER)
        .pr(20.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], c.border_muted)
        .child(query_row)
        .child(refinement_strip);

    let hand_ratio = brand::HAND_W as f32 / brand::HAND_H as f32;
    let centered = |title: &'static str, subtitle: Option<&'static str>| {
        let mut empty = col()
            .key("search-empty")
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
            .child(text(title).font(k.ty.ui).color(c.text_faint));
        if let Some(subtitle) = subtitle {
            empty = empty.child(
                text(subtitle)
                    .font(k.ty.small)
                    .color(c.text_faint.alpha(0.8)),
            );
        }
        empty
    };

    let body = if state.search.loading && state.search.results.is_empty() {
        col()
            .key("search-scroll")
            .w_full()
            .grow(1.0)
            .center()
            .child(text("Searching…").font(k.ty.ui).color(c.text_faint))
    } else if !state.search.searched && state.search.results.is_empty() {
        centered(
            "Search across all mail",
            Some("Try from:, subject:, or filter above"),
        )
    } else if state.search.searched && state.search.results.is_empty() {
        centered("No matching threads", None)
    } else {
        let result_count = state.search.results.len();
        let row_count = result_count + usize::from(state.search.loading_more);
        let rows = col()
            .key("search-rows")
            .w_full()
            .growth(GrowthSpec::default())
            .virtual_rows(
                row_count,
                LIST_ROW_HEIGHT,
                move |state: &State, index| {
                    if index < state.search.results.len() {
                        format!("search-result-{}", state.search.results[index].topic_id()).into()
                    } else {
                        "search-loading-footer".into()
                    }
                },
                move |state: &State, index| {
                    if index < state.search.results.len() {
                        search_result_row(state, k, index)
                    } else {
                        list_footer_row(k)
                    }
                },
            )
            .on_visible_rows(move |state: &mut State, range| {
                if range.end + 5 >= row_count {
                    let was_loading = state.search.loading_more;
                    load_more_search(state);
                    return state.search.loading_more != was_loading;
                }
                false
            });
        col()
            .key("search-scroll")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .child(rows)
    };

    let mut page = col()
        .key("search-canvas")
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .fill(c.page)
        .child(top_bar)
        .child(header);

    if let Some(error) = &state.search.error {
        page = page.child(error_banner(error, k));
    }

    page.child(body)
}

#[derive(Clone, Copy)]
pub(crate) enum SearchChip {
    Box,
    Date,
    Attachment,
}

pub(crate) fn search_filter_chip(state: &State, k: &'static Kit, chip: SearchChip) -> El {
    let c = &k.c;
    let (key, label, active) = match chip {
        SearchChip::Box => (
            "search-filter-box",
            match state.search.box_filter.as_deref() {
                Some("imbox") => "Imbox",
                Some("feed") => "The Feed",
                Some("papertrail") => "Paper Trail",
                Some("trash") => "Trash",
                _ => "Box",
            },
            state.search.box_filter.is_some(),
        ),
        SearchChip::Date => (
            "search-filter-date",
            match state.search.date_filter.as_deref() {
                Some("last_7_days") => "Last 7 days",
                Some("last_30_days") => "Last 30 days",
                Some("last_90_days") => "Last 90 days",
                Some("year") => "This year",
                _ => "Date",
            },
            state.search.date_filter.is_some(),
        ),
        SearchChip::Attachment => (
            "search-filter-attachment",
            match state.search.attachment_filter.as_deref() {
                Some("any") => "Any attachment",
                Some("images") => "Images",
                Some("pdfs") => "PDFs",
                Some("documents") => "Documents",
                Some("spreadsheets") => "Spreadsheets",
                Some("presentations") => "Presentations",
                Some("calendar_invites") => "Calendar invites",
                Some("media") => "Media",
                Some("zip_files") => "Zip files",
                _ => "Attachment",
            },
            state.search.attachment_filter.is_some(),
        ),
    };

    k.interactive(
        row()
            .key(key)
            .role("button")
            .label(label)
            .help(label)
            .h(24.0)
            .px(9.0)
            .center_y()
            .gap(5.0)
            .radius(k.radius.sm)
            .fill(if active { c.bg_inverse } else { c.layer_01 })
            .border(1.0, if active { c.bg_inverse } else { c.border_muted })
            .child(
                text(label)
                    .font(if active {
                        k.ty.small_medium
                    } else {
                        k.ty.small
                    })
                    .color(if active { c.text_inverse } else { c.text_muted }),
            )
            .child(icon(&icons::CHEVRON_DOWN, 10.0).color(if active {
                c.text_inverse.alpha(0.7)
            } else {
                c.text_faint
            }))
            .on_press_tx(move |_state: &mut State, tx| {
                let menu = match chip {
                    SearchChip::Box => PopupMenu::new()
                        .item(PopupItem::new("none", "Any box"))
                        .separator()
                        .item(PopupItem::new("imbox", "Imbox"))
                        .item(PopupItem::new("feed", "The Feed"))
                        .item(PopupItem::new("papertrail", "Paper Trail"))
                        .item(PopupItem::new("trash", "Trash")),
                    SearchChip::Date => PopupMenu::new()
                        .item(PopupItem::new("none", "Any time"))
                        .separator()
                        .item(PopupItem::new("last_7_days", "Last 7 days"))
                        .item(PopupItem::new("last_30_days", "Last 30 days"))
                        .item(PopupItem::new("last_90_days", "Last 90 days"))
                        .item(PopupItem::new("year", "This year")),
                    SearchChip::Attachment => PopupMenu::new()
                        .item(PopupItem::new("none", "Any"))
                        .separator()
                        .item(PopupItem::new("any", "Any attachment"))
                        .item(PopupItem::new("images", "Images"))
                        .item(PopupItem::new("pdfs", "PDFs"))
                        .item(PopupItem::new("documents", "Documents"))
                        .item(PopupItem::new("spreadsheets", "Spreadsheets"))
                        .item(PopupItem::new("presentations", "Presentations"))
                        .item(PopupItem::new("calendar_invites", "Calendar invites"))
                        .item(PopupItem::new("media", "Media"))
                        .item(PopupItem::new("zip_files", "Zip files")),
                };
                tx.popup_menu(menu, key, move |state, picked, _| {
                    let value = picked.filter(|value| *value != "none").map(str::to_owned);
                    match chip {
                        SearchChip::Box => set_search_box(state, value),
                        SearchChip::Date => set_search_date(state, value),
                        SearchChip::Attachment => set_search_attachment(state, value),
                    }
                });
            }),
    )
}

pub(crate) fn search_result_row(state: &State, k: &'static Kit, index: usize) -> El {
    let result = &state.search.results[index];
    let c = &k.c;
    let selected = state.search.cursor == Some(index);
    let subject = if result.subject.trim().is_empty() {
        "No subject"
    } else {
        result.subject.trim()
    };
    let subject = subject.to_owned();
    let summary = result.summary().unwrap_or("").trim().to_owned();
    let date = format_date(result.updated_at.as_deref());
    let topic_id = result.topic_id();
    let sender = result.sender();
    let count = result.message_count();
    let label = format!("{}, {}, {}", sender, subject, date);

    let mut sender_col = row().w(168.0).shrink().center_y().gap(5.0).child(
        text(sender.clone())
            .font(if selected { k.ty.ui_medium } else { k.ty.ui })
            .color(if selected { c.text_strong } else { c.text_weak })
            .grow(1.0)
            .min_w(0.0)
            .truncate(),
    );
    if count > 1 {
        sender_col = sender_col.child(
            text(count.to_string())
                .font(k.ty.small)
                .color(c.text_faint)
                .shrink(),
        );
    }

    let mut middle = row()
        .key("search-result-copy")
        .grow(1.0)
        .min_w(0.0)
        .center_y()
        .gap(8.0)
        .child(
            text(subject.clone())
                .font(if selected { k.ty.ui_medium } else { k.ty.ui })
                .color(if selected { c.text_strong } else { c.text_base })
                .max_w(460.0)
                .truncate(),
        );
    if !summary.is_empty() {
        middle = middle.child(
            text(summary.clone())
                .font(k.ty.ui)
                .color(c.text_faint)
                .grow(1.0)
                .min_w(0.0)
                .truncate(),
        );
    }

    let row_el = k.interactive(
        row()
            .key(format!("search-result-{topic_id}"))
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
            .child(sender_col)
            .child(middle)
            .child(
                row()
                    .w(68.0)
                    .shrink()
                    .child(el().grow(1.0))
                    .child(text(date).font(k.ty.small).color(c.text_faint).shrink()),
            ),
    );

    row_el
        .on_press_tx(move |state: &mut State, tx| open_search_thread_at(state, tx, index))
        .on_secondary_press(move |state: &mut State, press, tx| {
            state.search.cursor = Some(index);
            state.selected = Some(topic_id);
            state.selected_subject = Some(subject.clone());
            show_search_context_menu(index, press, tx);
        })
}

pub(crate) fn show_search_context_menu(
    index: usize,
    press: impl Into<rune::PopupAnchor>,
    tx: &mut Tx,
) {
    let menu = PopupMenu::new()
        .item(PopupItem::new("open", "Open Thread"))
        .item(PopupItem::new("reply", "Reply"))
        .item(PopupItem::new("forward", "Forward"))
        .item(PopupItem::new("rich", "Render as Sent"))
        .separator()
        .item(PopupItem::new("open-hey", "Open in HEY"))
        .item(PopupItem::new("copy-link", "Copy Link"));

    tx.popup_menu(menu, press, move |state, picked, tx| match picked {
        Some("open") => open_search_thread_at(state, tx, index),
        Some("reply") => run_palette_action(state, Action::Reply, tx),
        Some("forward") => run_palette_action(state, Action::Forward, tx),
        Some("rich") => run_palette_action(state, Action::ToggleRich, tx),
        Some("open-hey") => open_thread_in_hey(state, tx),
        Some("copy-link") => copy_thread_link(state, tx),
        _ => {}
    });
}
