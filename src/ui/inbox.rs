use super::*;

#[derive(Clone, Debug)]
pub(crate) enum ListRow {
    Group(String),
    Posting(usize),
    Footer,
}

pub(crate) fn build_list_rows(state: &State) -> Vec<ListRow> {
    let mut rows = Vec::with_capacity(state.postings.len() + 6);

    if state.mailbox == Mailbox::Imbox {
        // Imbox follows HEY's native two-part rhythm: "New for you" (unseen) and
        // "Previously seen" (seen). Keep each section header monotonic so toggling
        // unread mid-list never duplicates a header.
        let mut emitted_new = false;
        let mut emitted_seen = false;
        for (index, posting) in state.postings.iter().enumerate() {
            if !posting.seen && !emitted_seen {
                if !emitted_new {
                    rows.push(ListRow::Group("New for you".to_owned()));
                    emitted_new = true;
                }
            } else if !emitted_seen {
                rows.push(ListRow::Group("Previously seen".to_owned()));
                emitted_seen = true;
            }
            rows.push(ListRow::Posting(index));
        }
    } else {
        let today = Local::now().date_naive();

        // HEY orders boxes by recent activity rather than original `created_at`, so a
        // bumped thread can sit above newer threads. Clamp each row's date bucket to
        // the newest date appearing at or below it so section headers stay monotonic
        // and never duplicate (e.g. Yesterday -> October -> This week -> October).
        let raw_buckets: Vec<(i32, String)> = state
            .postings
            .iter()
            .map(|posting| date_group_bucket(posting.created_at.as_deref(), today))
            .collect();

        let mut suffix_newest: Vec<(i32, String)> = raw_buckets;
        for i in (0..suffix_newest.len().saturating_sub(1)).rev() {
            if suffix_newest[i + 1].0 < suffix_newest[i].0 {
                suffix_newest[i] = suffix_newest[i + 1].clone();
            }
        }

        let mut last_group: Option<String> = None;
        for (index, (_, label)) in suffix_newest.into_iter().enumerate() {
            if last_group.as_deref() != Some(label.as_str()) {
                rows.push(ListRow::Group(label.clone()));
                last_group = Some(label);
            }
            rows.push(ListRow::Posting(index));
        }
    }

    if state.loading_more {
        rows.push(ListRow::Footer);
    }

    rows
}

pub(crate) fn imbox_zero_band(k: &'static Kit) -> El {
    let c = &k.c;
    let logo_ratio = brand::PIXEL_W as f32 / brand::PIXEL_H as f32;
    let title_font = TextStyle::new(14.0, 500.0).lh(20.0).tracking(-0.15);

    let wash = el()
        .role("none")
        .absolute(0.0, 0.0)
        .w_full()
        .h(brand::WASH_H as f32)
        .pixels_tile(
            brand::top_dither_wash(),
            [brand::WASH_W as f32, brand::WASH_H as f32],
        )
        .image_filter(ImageFilter::Nearest)
        .pixels_tint(c.text_strong.alpha(0.11));

    col()
        .key("imbox-zero-band")
        .role("none")
        .w_full()
        .h_frac(0.30)
        .min_h(196.0)
        .max_h(340.0)
        .shrink()
        .center()
        .gap(14.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], c.border_muted)
        .child(wash)
        .child(
            el().key("imbox-zero-logo")
                .role("image")
                .label("HEY")
                .w(216.0)
                .shrink()
                .aspect_ratio(logo_ratio)
                .pixels_fit(brand::dithered_logo(), SurfaceFit::Fit)
                .image_filter(ImageFilter::Nearest)
                .pixels_tint(c.text_strong),
        )
        .child(
            text("Nothing needs you")
                .font(title_font)
                .color(c.text_muted),
        )
}

fn skeleton_bar(width: f32, height: f32, radius: f32, color: rune::Color) -> El {
    el().role("none")
        .w(width)
        .h(height)
        .shrink()
        .radius(radius)
        .fill(color)
}

fn skeleton_group_header_row(k: &'static Kit) -> El {
    let c = &k.c;
    row()
        .role("none")
        .w_full()
        .h(LIST_ROW_HEIGHT)
        .shrink()
        .pt(14.0)
        .pb(4.0)
        .pl(LIST_LEFT_GUTTER)
        .pr(20.0)
        .child(skeleton_bar(56.0, 10.0, 3.0, c.layer_01))
}

fn skeleton_posting_row(index: usize, k: &'static Kit) -> El {
    const SENDER_WIDTHS: [f32; 5] = [108.0, 134.0, 96.0, 146.0, 118.0];
    const SUBJECT_WIDTHS: [f32; 5] = [210.0, 260.0, 180.0, 240.0, 290.0];

    let c = &k.c;
    let sender_width = SENDER_WIDTHS[index % SENDER_WIDTHS.len()];
    let subject_width = SUBJECT_WIDTHS[index % SUBJECT_WIDTHS.len()];

    row()
        .key(format!("skeleton-row-{index}"))
        .role("none")
        .w_full()
        .h(LIST_ROW_HEIGHT)
        .shrink()
        .pl(LIST_LEFT_GUTTER)
        .pr(20.0)
        .center_y()
        .gap(12.0)
        .child(el().role("none").w(6.0).shrink())
        .child(
            row()
                .role("none")
                .w(168.0)
                .shrink()
                .center_y()
                .child(skeleton_bar(sender_width, 10.0, 4.0, c.layer_01)),
        )
        .child(
            row()
                .role("none")
                .grow(1.0)
                .min_w(0.0)
                .center_y()
                .gap(8.0)
                .child(skeleton_bar(
                    subject_width,
                    10.0,
                    4.0,
                    c.layer_02.alpha(0.75),
                ))
                .child(
                    el().role("none")
                        .grow(1.0)
                        .max_w(220.0)
                        .h(10.0)
                        .radius(4.0)
                        .fill(c.layer_01),
                ),
        )
        .child(
            row()
                .role("none")
                .w(68.0)
                .shrink()
                .center_y()
                .child(el().grow(1.0))
                .child(skeleton_bar(42.0, 9.0, 3.0, c.layer_01)),
        )
}

pub(crate) fn loading_skeleton_rows(k: &'static Kit) -> El {
    let mut rows = col()
        .key("posting-skeleton")
        .role("none")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(skeleton_group_header_row(k));
    for index in 0..10 {
        rows = rows.child(skeleton_posting_row(index, k));
    }
    rows
}

pub(crate) fn inbox_view(state: &State, k: &'static Kit, titlebar_inset: f32) -> El {
    let c = &k.c;
    let top_bar = unified_top_bar(state, k, titlebar_inset);

    let list_body = if state.loading_mail && state.postings.is_empty() {
        loading_skeleton_rows(k)
    } else if state.postings.is_empty() {
        let hand_ratio = brand::HAND_W as f32 / brand::HAND_H as f32;
        col()
            .key("posting-scroll")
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
                text(format!("Nothing in {}", state.mailbox.name()))
                    .font(k.ty.ui)
                    .color(c.text_faint),
            )
    } else {
        let plan = Rc::new(build_list_rows(state));
        let row_count = plan.len();
        let key_plan = plan.clone();
        let build_plan = plan.clone();

        let rows = col()
            .key("posting-rows")
            .w_full()
            .growth(GrowthSpec::default())
            .virtual_rows(
                row_count,
                LIST_ROW_HEIGHT,
                move |state: &State, index| match &key_plan[index] {
                    ListRow::Group(label) => format!("group-{index}-{label}").into(),
                    ListRow::Posting(posting_idx) => {
                        format!("posting-{}", state.postings[*posting_idx].id).into()
                    }
                    ListRow::Footer => "list-footer".into(),
                },
                move |state: &State, index| match &build_plan[index] {
                    ListRow::Group(label) => group_header_row(label, k),
                    ListRow::Posting(posting_idx) => posting_row(state, k, *posting_idx),
                    ListRow::Footer => list_footer_row(k),
                },
            )
            .on_visible_rows(move |state: &mut State, range| {
                if range.end + 5 >= row_count {
                    let was_loading = state.loading_more;
                    load_more(state);
                    return state.loading_more != was_loading;
                }
                false
            });

        let imbox_zero =
            state.mailbox == Mailbox::Imbox && state.postings.iter().all(|posting| posting.seen);

        let mut scroll = col()
            .key("posting-scroll")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec {
                stick_bottom: false,
            });
        if imbox_zero {
            scroll = scroll.child(imbox_zero_band(k));
        }
        scroll.child(rows)
    };

    let mut page = col()
        .key("inbox-canvas")
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .fill(c.page)
        .child(top_bar);

    if let Some(error) = &state.error {
        page = page.child(error_banner(error, k));
    }

    page.child(list_body)
}

pub(crate) fn posting_row(state: &State, k: &'static Kit, index: usize) -> El {
    let posting = &state.postings[index];
    let c = &k.c;
    let selected = state.cursor == Some(index);
    let checked = state.selected_ids.contains(&posting.id);
    let selecting = !state.selected_ids.is_empty();
    let unread = !posting.seen;
    let subject = if posting.name.trim().is_empty() {
        "No subject"
    } else {
        posting.name.trim()
    };
    let summary = posting.summary.as_deref().unwrap_or("").trim();
    let date = format_date(posting.created_at.as_deref());
    let topic_id = posting.topic_id;
    let posting_id = posting.id;
    let actionable = posting.is_actionable();
    let key = format!("posting-{posting_id}");
    let label = format!(
        "{}, {}, {}, {}",
        if unread { "Unread" } else { "Read" },
        posting.sender(),
        subject,
        date
    );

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
        .fill(if selected {
            c.layer_01
        } else if checked {
            c.layer_02
        } else {
            c.page
        })
        .border_sides(
            [0.0, 0.0, 0.0, if selected { 2.0 } else { 0.0 }],
            c.text_strong,
        )
        .on_key_preview(crate::preview_key);

    if topic_id.is_some() || posting.is_bundle() {
        let is_bundle = posting.is_bundle();
        let bundle_name = if posting.sender().trim().is_empty() {
            posting.name.clone()
        } else {
            posting.sender()
        };
        row_el = k
            .interactive(row_el)
            .on_press_tx(move |state: &mut State, tx| {
                if is_bundle {
                    open_bundle(state, posting_id, bundle_name.clone());
                } else {
                    open_thread_at(state, tx, index);
                }
            })
            .on_secondary_press(move |state: &mut State, press, tx| {
                state.cursor_touched = true;
                state.cursor = Some(index);
                if let Some(posting) = state.postings.get(index) {
                    state.selected = posting.topic_id;
                    state.selected_subject = Some(posting.name.clone());
                }
                let collections = state.library.collections.clone();
                show_posting_context_menu(press, tx, &collections);
            });
    }

    let show_check = actionable && (checked || selecting || selected);
    let unread_slot = if show_check {
        el().role("none").w(14.0).shrink().center().child(
            k.interactive(
                el().key(format!("row-check-{posting_id}"))
                    .role("checkbox")
                    .label("Select row")
                    .help("Select row")
                    .help_keys(["X"])
                    .size(14.0, 14.0)
                    .center()
                    .radius(3.0)
                    .fill(if checked {
                        c.bg_inverse
                    } else {
                        c.page.alpha(0.0)
                    })
                    .border(1.0, if checked { c.bg_inverse } else { c.border_weak })
                    .child(if checked {
                        icon(&icons::CHECK_SMALL, 10.0).color(c.text_inverse)
                    } else {
                        icon(&icons::CHECK_SMALL, 10.0).color(c.text_inverse.alpha(0.0))
                    })
                    .on_press(move |state: &mut State| toggle_select_row(state, posting_id)),
            ),
        )
    } else {
        el().role("none").w(6.0).shrink().center().child(if unread {
            el().role("none")
                .size(5.0, 5.0)
                .radius(2.5)
                .fill(c.text_strong)
        } else {
            el().role("none").size(5.0, 5.0)
        })
    };

    let sender_col = text(posting.sender())
        .font(if unread { k.ty.ui_medium } else { k.ty.ui })
        .color(if unread || selected {
            c.text_strong
        } else {
            c.text_weak
        })
        .w(168.0)
        .shrink()
        .truncate();

    let mut middle = row()
        .key("posting-copy")
        .grow(1.0)
        .min_w(0.0)
        .center_y()
        .gap(8.0)
        .child(
            text(subject.to_owned())
                .font(if unread { k.ty.ui_medium } else { k.ty.ui })
                .color(if unread || selected {
                    c.text_strong
                } else {
                    c.text_base
                })
                .max_w(460.0)
                .truncate(),
        );

    if !summary.is_empty() {
        middle = middle.child(
            text(summary.to_owned())
                .font(k.ty.ui)
                .color(c.text_faint)
                .grow(1.0)
                .min_w(0.0)
                .truncate(),
        );
    }

    let mut trailing = row().shrink().center_y().gap(6.0);
    if selected && actionable {
        let toggle_action = if unread {
            PostingAction::Seen
        } else {
            PostingAction::Unseen
        };
        let toggle_label = if unread {
            "Mark as seen"
        } else {
            "Mark as unseen"
        };
        let toggle_key = if unread { "E" } else { "U" };
        trailing = trailing
            .child(
                k.interactive(
                    el().key(format!("row-seen-{posting_id}"))
                        .role("button")
                        .label(toggle_label)
                        .help(toggle_label)
                        .help_keys([toggle_key])
                        .size(24.0, 24.0)
                        .shrink()
                        .center()
                        .radius(k.radius.sm)
                        .child(icon(&icons::CHECK, 13.0).color(c.text_muted))
                        .on_press(move |state: &mut State| {
                            let _ = posting_action(state, posting_id, toggle_action);
                        }),
                ),
            )
            .child(
                k.interactive(
                    el().key(format!("row-trash-{posting_id}"))
                        .role("button")
                        .label("Move to Trash")
                        .help("Move to Trash")
                        .help_keys(["T"])
                        .size(24.0, 24.0)
                        .shrink()
                        .center()
                        .radius(k.radius.sm)
                        .child(icon(&icons::OUTLINE_TRASH, 13.0).color(c.text_muted))
                        .on_press(move |state: &mut State| {
                            let _ = posting_action(state, posting_id, PostingAction::Trash);
                        }),
                ),
            );
    }
    if posting.is_bundle() {
        trailing = trailing.child(
            row()
                .key(format!("bundle-pill-{posting_id}"))
                .h(18.0)
                .px(6.0)
                .center()
                .radius(k.radius.sm)
                .border(1.0, c.border_muted)
                .child(text("Bundle").font(k.ty.small).color(c.text_faint)),
        );
    }
    trailing = trailing.child(
        row()
            .w(68.0)
            .shrink()
            .child(el().grow(1.0))
            .child(text(date).font(k.ty.small).color(c.text_faint).shrink()),
    );

    row_el
        .child(unread_slot)
        .child(sender_col)
        .child(middle)
        .child(trailing)
}

pub(crate) fn show_posting_context_menu(
    press: impl Into<rune::PopupAnchor>,
    tx: &mut Tx,
    collections: &[crate::hey::Collection],
) {
    let mut menu = PopupMenu::new()
        .item(PopupItem::new("seen", "Mark as Seen"))
        .item(PopupItem::new("unseen", "Mark as Unseen"))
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
        .separator()
        .item(PopupItem::new("reply", "Reply"))
        .item(PopupItem::new("forward", "Forward"))
        .item(PopupItem::new("rich", "Render as Sent"))
        .separator()
        .item(PopupItem::new("ignore", "Ignore Thread"))
        .item(PopupItem::new("stop-ignoring", "Stop Ignoring"))
        .item(PopupItem::new("bubble", "Bubble Up"))
        .item(PopupItem::new("labels", "Labels…"))
        .item(PopupItem::new("trash", "Move to Trash"))
        .item(PopupItem::new("spam", "Mark as Spam"));
    if !collections.is_empty() {
        let mut collection_menu = PopupMenu::new();
        for collection in collections {
            collection_menu = collection_menu.item(PopupItem::new(
                format!("collection-{}", collection.id),
                collection.name.clone(),
            ));
        }
        menu = menu.submenu("Add to Collection", collection_menu);
    }

    tx.popup_menu(menu, press, move |state, picked, tx| {
        if picked == Some("labels") {
            open_label_prompt(state);
            tx.focus("label-query", false);
            return;
        }
        if let Some(picked) = picked
            && let Some(id) = picked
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
            return;
        }
        let action = match picked {
            Some("seen") => Some(Action::MarkSeen),
            Some("unseen") => Some(Action::MarkUnseen),
            Some("move-imbox") => Some(Action::Move(Mailbox::Imbox)),
            Some("move-feed") => Some(Action::Move(Mailbox::Feed)),
            Some("move-paper-trail") => Some(Action::Move(Mailbox::PaperTrail)),
            Some("move-reply-later") => Some(Action::Move(Mailbox::ReplyLater)),
            Some("move-set-aside") => Some(Action::Move(Mailbox::SetAside)),
            Some("reply") => Some(Action::Reply),
            Some("forward") => Some(Action::Forward),
            Some("rich") => Some(Action::ToggleRich),
            Some("ignore") => Some(Action::Ignore),
            Some("stop-ignoring") => Some(Action::StopIgnoring),
            Some("bubble") => Some(Action::BubbleUp),
            Some("trash") => Some(Action::Trash),
            Some("spam") => Some(Action::Spam),
            _ => None,
        };
        if let Some(action) = action {
            run_palette_action(state, action, tx);
        }
    });
}
