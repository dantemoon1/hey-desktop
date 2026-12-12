use std::collections::HashMap;
use std::rc::Rc;

use chrono::{DateTime, Datelike, Local, NaiveDate};
use rune::{
    El, GrowthSpec, Icon, Image, ImageFilter, Key, KeyEvent, PopupItem, PopupMenu, ScrollSpec,
    SurfaceFit, TextStyle, Tx, auto_grow, col, el, icon, row, text, text_input,
};
use rune_kit::{Kit, Markdown, TooltipAppearance, TooltipStyle};
use rune_theme_opencode::{icons, kit as opencode_kit};

use crate::brand;
use crate::commands::{self, Action};
use crate::hey::{Attachment, BubbleSchedule, Mailbox, format_byte_size};
use crate::{
    DraftKind, LibraryDrill, LibraryTab, PostingAction, RecipientField, Screen, ScreenerAction,
    ScreenerTab, State, active_account_label, add_current_to_collection, apply_contact_suggestion,
    ask_render, bubble_custom_date_preview, bubble_preset_tomorrow_meta, bubble_prompt_key,
    cancel_discard, cancel_login, cancel_screener_clear, check_for_updates, clear_cache,
    clear_search, clear_selection, close_bubble_prompt, close_bundle, close_clip_prompt,
    close_draft, close_label_prompt, close_library_drill, close_palette, close_render_ask,
    close_search, close_thread, confirm_screener_clear, copy_saved_text, copy_thread_link,
    current_posting, delete_clip, delete_draft_entry, delete_snippet, discard_draft,
    dismiss_onboarding_error, dismiss_toast, draft_recipient_key, drop_draft_attachments,
    forget_sender, has_blocked_trackers, label_prompt_key, load_more, load_more_search,
    match_contacts, new_message, open_attachment, open_bundle, open_clip_prompt, open_draft_entry,
    open_drafts, open_label_prompt, open_library, open_library_drill, open_library_thread,
    open_render, open_screener, open_search, open_search_thread_at, open_thread_at,
    open_thread_in_hey, palette_key, pick_draft_attachments, posting_action, preview_thread,
    reload_rich, remove_draft_attachment, render_ask_key, reply_to_selection, retry_auth_status,
    run_palette_action, run_posting_action, run_screener_action, run_search, run_toast_action,
    save_attachment_as, save_draft_and_close, search_query_key, search_text_changed, send_draft,
    set_library_tab, set_screener_cursor, set_screener_tab, set_search_attachment, set_search_box,
    set_search_date, sign_out, start_login, submit_bubble_pop, submit_bubble_schedule, submit_clip,
    submit_label_add, submit_label_create, submit_label_remove_all, submit_library_create,
    switch_account, switch_mailbox, toggle_auto_check_updates, toggle_background_agent,
    toggle_dock_badge, toggle_library_creating, toggle_notify_imbox, toggle_palette,
    toggle_read_on_preview, toggle_render_ask_setting, toggle_select_row, toggle_settings,
    toggle_trimmed,
};

mod compose;
mod inbox;
mod library;
mod onboarding;
mod overlays;
mod reader;
mod screener;
mod search;

pub(crate) use compose::*;
pub(crate) use inbox::*;
pub(crate) use library::*;
pub(crate) use onboarding::*;
pub(crate) use overlays::*;
pub(crate) use reader::*;
pub(crate) use screener::*;
pub(crate) use search::*;

pub(crate) static PAPERCLIP: Icon = Icon {
    name: "paperclip",
    view: 16.0,
    body: r#"<path d="M13.5 7.5L7.85 13.15C6.48 14.52 4.27 14.52 2.9 13.15C1.53 11.78 1.53 9.57 2.9 8.2L9.25 1.85C10.17 0.93 11.67 0.93 12.59 1.85C13.51 2.77 13.51 4.27 12.59 5.19L6.59 11.19C6.13 11.65 5.38 11.65 4.92 11.19C4.46 10.73 4.46 9.98 4.92 9.52L10.22 4.22" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

pub(crate) static CLOCK: Icon = Icon {
    name: "clock",
    view: 16.0,
    body: r#"<circle cx="8" cy="8" r="5.75" stroke="currentColor"/><path d="M8 4.8V8L10.3 9.4" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

pub(crate) static TAG: Icon = Icon {
    name: "tag",
    view: 16.0,
    body: r#"<path d="M2.5 8.2V3.3C2.5 2.86 2.86 2.5 3.3 2.5H8.2L13.5 7.8L8.2 13.1L2.5 8.2Z" stroke="currentColor" stroke-linejoin="round"/><circle cx="5.5" cy="5.5" r="0.9" fill="currentColor"/>"#,
};

pub(crate) fn picker_kbd(k: &'static Kit, label: &str, active: bool) -> El {
    let c = &k.c;
    el().min_w(20.0)
        .h(20.0)
        .px(5.0)
        .shrink()
        .center()
        .radius(4.0)
        .border(
            1.0,
            if active {
                c.border_weak
            } else {
                c.border_muted
            },
        )
        .child(
            text(label)
                .font(k.ty.mono)
                .color(if active { c.text_strong } else { c.text_muted }),
        )
}

/// The width a message body is set to inside the focused reader.
pub(crate) const READING_WIDTH: f32 = 680.0;
/// Height of the top navigation/action bar.
pub(crate) const TOP_BAR_HEIGHT: f32 = 44.0;
/// Left gutter for inbox rows so the quiet corner mark never overlaps text.
pub(crate) const LIST_LEFT_GUTTER: f32 = 44.0;
/// Uniform row height for virtualized inbox items (section headers, rows, footer).
pub(crate) const LIST_ROW_HEIGHT: f32 = 38.0;

pub fn view(state: &State, cx: &mut rune::Cx<State>) -> El {
    // The webview is a native subview above Rune's canvas; keep it in step with
    // overlays, list/reader transitions, and loading state on every frame.
    state.sync_rich();
    let k = opencode_kit(cx.system_dark());
    cx.help_look(
        TooltipStyle::from_kit(k, TooltipAppearance::Compact)
            .help_look()
            .delay(0.22),
    );
    let [top, right, bottom, left] = cx.safe_area();
    let titlebar_inset = cx.titlebar_inset();

    let content = match state.screen {
        Screen::Loading => loading(k),
        Screen::Onboarding => onboarding(state, k, titlebar_inset),
        Screen::Mail => mail(state, k, titlebar_inset),
    };

    let mut root = col()
        .key("root")
        .w_full()
        .h_full()
        .pt(top)
        .pr(right)
        .pb(bottom)
        .pl(left)
        .fill(k.c.page)
        .on_key_preview(crate::preview_key)
        .child(content);

    if state.screen == Screen::Mail
        && !state.selected_ids.is_empty()
        && !state.thread_open
        && !state.screener.open
        && !state.search.open
        && !state.drafts_open
        && state.toast.is_none()
    {
        root = root.child(bulk_bar_overlay(state, k));
    }

    if state.screen == Screen::Mail && state.show_help {
        root = root.child(help_overlay(k));
    }

    if state.screen == Screen::Mail && state.show_settings {
        root = root.child(settings_overlay(state, k));
    }

    if state.screen == Screen::Mail && state.show_palette {
        root = root.child(palette_overlay(state, k));
    }

    if state.screen == Screen::Mail && state.draft.is_some() {
        root = root.child(draft_overlay(state, k));
    }

    if state.screen == Screen::Mail && state.draft_prompt {
        root = root.child(draft_prompt_overlay(k));
    }

    if state.screen == Screen::Mail && state.render_ask.is_some() {
        root = root.child(render_ask_overlay(state, k));
    }

    if state.screen == Screen::Mail && state.screener_confirm_clear {
        root = root.child(screener_clear_overlay(k));
    }

    if state.screen == Screen::Mail && state.bubble_prompt.is_some() {
        root = root.child(bubble_prompt_overlay(state, k));
    }

    if state.screen == Screen::Mail && state.label_prompt.is_some() {
        root = root.child(label_prompt_overlay(state, k));
    }

    if state.screen == Screen::Mail && state.clip_prompt.is_some() {
        root = root.child(clip_prompt_overlay(state, k));
    }

    if state.screen == Screen::Mail && state.toast.is_some() {
        root = root.child(toast_overlay(state, k));
    }

    root
}

pub(crate) fn ghost_icon_button(
    k: &'static Kit,
    key: impl Into<String>,
    label: impl Into<String>,
    glyph: &'static Icon,
    size: f32,
    active: bool,
) -> El {
    let c = &k.c;
    k.interactive(
        el().key(key)
            .role("button")
            .label(label)
            .size(28.0, 28.0)
            .shrink()
            .center()
            .radius(k.radius.sm)
            .fill(if active {
                c.layer_01
            } else {
                c.page.alpha(0.0)
            })
            .child(icon(glyph, size).color(if active { c.text_strong } else { c.text_muted }))
            .on_key_preview(crate::preview_key),
    )
}

pub(crate) fn mail(state: &State, k: &'static Kit, titlebar_inset: f32) -> El {
    let c = &k.c;

    let main_canvas = if state.drafts_open {
        drafts_view(state, k, titlebar_inset)
    } else if state.screener.open {
        screener_view(state, k, titlebar_inset)
    } else if state.thread_open {
        thread_view(state, k, titlebar_inset)
    } else if state.bundle.is_some() {
        bundle_view(state, k, titlebar_inset)
    } else if state.library.open {
        library_view(state, k, titlebar_inset)
    } else if state.search.open {
        search_view(state, k, titlebar_inset)
    } else {
        inbox_view(state, k, titlebar_inset)
    };

    let hand_ratio = brand::HAND_W as f32 / brand::HAND_H as f32;
    let corner_hand = el()
        .key("rail-hand")
        .role("image")
        .label("HEY")
        .pin(Some(13.0), None, None, Some(12.0))
        .w(20.0)
        .aspect_ratio(hand_ratio)
        .pixels_fit(brand::dithered_hand(), SurfaceFit::Fit)
        .image_filter(ImageFilter::Nearest)
        .pixels_tint(c.text_muted.alpha(0.75));

    col()
        .key("mail")
        .w_full()
        .h_full()
        .fill(c.page)
        .child(main_canvas)
        .child(corner_hand)
}

pub(crate) fn bar_left_inset(titlebar_inset: f32) -> f32 {
    if titlebar_inset > 0.0 {
        82.0
    } else {
        LIST_LEFT_GUTTER
    }
}

pub(crate) fn show_account_menu(anchor: &'static str, state: &mut State, tx: &mut Tx) {
    let mut menu = PopupMenu::new()
        .item(PopupItem::new("all", "All accounts"))
        .separator();
    for account in &state.accounts {
        let label = if account.active {
            format!("✓ {}", account.name)
        } else {
            account.name.clone()
        };
        menu = menu.item(PopupItem::new(account.id.to_string(), label));
    }
    tx.popup_menu(menu, anchor, |state, picked, _| {
        let Some(picked) = picked else {
            return;
        };
        if picked == "all" {
            switch_account(state, "all".to_owned(), "all accounts".to_owned());
        } else if let Some(account) = state.accounts.iter().find(|account| account.id == picked) {
            let name = account.name.clone();
            switch_account(state, picked.to_owned(), name);
        }
    });
}

pub(crate) fn unified_top_bar(state: &State, k: &'static Kit, titlebar_inset: f32) -> El {
    let c = &k.c;

    let mut tabs = row().key("mailbox-tabs").h_full().center_y().gap(18.0);
    for mailbox in Mailbox::ALL {
        let active = !state.screener.open
            && !state.library.open
            && !state.search.open
            && !state.drafts_open
            && state.mailbox == mailbox;
        let key = format!("nav-{}", mailbox.name().to_lowercase().replace(' ', "-"));
        let shortcut = mailbox.shortcut().to_string();
        tabs = tabs.child(
            k.interactive(
                el().key(key)
                    .role("button")
                    .label(mailbox.name())
                    .help(mailbox.name())
                    .help_keys([shortcut])
                    .h_full()
                    .px(2.0)
                    .center()
                    .border_sides(
                        [0.0, 0.0, if active { 1.5 } else { 0.0 }, 0.0],
                        c.text_strong,
                    )
                    .child(
                        text(mailbox.name())
                            .font(if active { k.ty.ui_medium } else { k.ty.ui })
                            .color(if active { c.text_strong } else { c.text_faint }),
                    )
                    .on_key_preview(crate::preview_key)
                    .on_press(move |state: &mut State| switch_mailbox(state, mailbox)),
            ),
        );
    }

    let screener_active = state.screener.open;
    let screener_label = if state.screener.pending > 0 {
        format!("Screener ({})", state.screener.pending)
    } else {
        "Screener".to_owned()
    };
    let screener_tab_content = text(screener_label)
        .font(if screener_active {
            k.ty.ui_medium
        } else {
            k.ty.ui
        })
        .color(if screener_active {
            c.text_strong
        } else {
            c.text_faint
        });

    tabs = tabs
        .child(
            el().role("none")
                .w(1.0)
                .h(14.0)
                .shrink()
                .fill(c.border_muted),
        )
        .child(
            k.interactive(
                el().key("nav-screener")
                    .role("button")
                    .label("Screener")
                    .help("Screener")
                    .help_keys(["S"])
                    .h_full()
                    .px(2.0)
                    .center()
                    .border_sides(
                        [0.0, 0.0, if screener_active { 1.5 } else { 0.0 }, 0.0],
                        c.text_strong,
                    )
                    .child(screener_tab_content)
                    .on_key_preview(crate::preview_key)
                    .on_press(open_screener),
            ),
        );

    if crate::total_draft_count(state) > 0 || state.drafts_open {
        let active = state.drafts_open;
        let label = if crate::total_draft_count(state) > 0 {
            format!("Drafts ({})", crate::total_draft_count(state))
        } else {
            "Drafts".into()
        };
        tabs = tabs.child(
            k.interactive(
                el().key("nav-drafts")
                    .role("button")
                    .label("Drafts")
                    .help("Drafts")
                    .help_keys(["D"])
                    .h_full()
                    .px(2.0)
                    .center()
                    .border_sides(
                        [0.0, 0.0, if active { 1.5 } else { 0.0 }, 0.0],
                        c.text_strong,
                    )
                    .child(
                        text(label)
                            .font(if active { k.ty.ui_medium } else { k.ty.ui })
                            .color(if active { c.text_strong } else { c.text_faint }),
                    )
                    .on_press(open_drafts),
            ),
        );
    }

    let refreshing = state.loading_mail || state.screener.loading || state.search.loading;
    let mut top_bar = row()
        .key("inbox-header")
        .w_full()
        .h(TOP_BAR_HEIGHT)
        .shrink()
        .pl(bar_left_inset(titlebar_inset))
        .pr(16.0)
        .center_y()
        .gap(6.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], c.border_muted)
        .child(tabs)
        .child(el().grow(1.0));

    if !state.live_connected {
        top_bar = top_bar.child(
            text("Reconnecting")
                .font(k.ty.small)
                .color(c.text_faint)
                .pr(6.0),
        );
    }

    if state.accounts.len() > 1 {
        let account_label = active_account_label(&state.accounts, state.account_label.as_deref());
        let account_label = if account_label == "All accounts" {
            "All".to_owned()
        } else {
            account_label
        };
        top_bar = top_bar.child(
            k.interactive(
                row()
                    .key("nav-account")
                    .role("button")
                    .label("Switch account")
                    .help("Switch account")
                    .h(24.0)
                    .px(8.0)
                    .center_y()
                    .gap(5.0)
                    .radius(k.radius.sm)
                    .fill(c.layer_01)
                    .border(1.0, c.border_muted)
                    .child(
                        text(account_label)
                            .font(k.ty.small)
                            .color(c.text_muted)
                            .max_w(116.0)
                            .truncate(),
                    )
                    .child(icon(&icons::CHEVRON_DOWN, 10.0).color(c.text_faint))
                    .on_press_tx(|state, tx| show_account_menu("nav-account", state, tx)),
            ),
        );
    }

    top_bar
        .child(
            ghost_icon_button(
                k,
                "nav-search",
                "Search",
                &icons::MAGNIFYING_GLASS,
                15.0,
                state.search.open,
            )
            .help("Search mail")
            .help_keys(["/"])
            .on_press_tx(open_search),
        )
        .child(
            ghost_icon_button(
                k,
                "compose-button",
                "New message",
                &icons::PENCIL_LINE,
                15.0,
                false,
            )
            .help("New message")
            .help_keys(["N"])
            .on_press(|state: &mut State| {
                let _ = new_message(state);
            }),
        )
        .child(
            ghost_icon_button(
                k,
                "palette-button",
                "Command palette",
                &icons::TERMINAL,
                15.0,
                state.show_palette,
            )
            .help("Command palette")
            .help_keys(["⌘", "K"])
            .on_press(toggle_palette),
        )
        .child(
            k.interactive(
                el().key("refresh")
                    .role("button")
                    .label(if refreshing { "Refreshing" } else { "Refresh" })
                    .help("Refresh")
                    .help_keys(["⌘", "R"])
                    .size(28.0, 28.0)
                    .shrink()
                    .center()
                    .radius(k.radius.sm)
                    .child(icon(&icons::REFRESH, 15.0).color(if refreshing {
                        c.text_faint
                    } else {
                        c.text_muted
                    }))
                    .on_key_preview(crate::preview_key)
                    .on_press(crate::refresh),
            ),
        )
        .child(
            ghost_icon_button(
                k,
                "nav-settings",
                "Settings",
                &icons::SETTINGS_GEAR,
                15.0,
                state.show_settings,
            )
            .help("Settings")
            .help_keys([","])
            .on_press(toggle_settings),
        )
}

pub(crate) fn error_banner(error: &str, k: &'static Kit) -> El {
    let c = &k.c;
    row()
        .key("error")
        .w_full()
        .shrink()
        .px(22.0)
        .py(8.0)
        .fill(c.danger.bg)
        .child(
            text(error)
                .font(k.ty.small)
                .color(c.danger.fg)
                .w_full()
                .truncate(),
        )
}

pub(crate) fn group_header_row(label: &str, k: &'static Kit) -> El {
    let c = &k.c;
    let group_font = TextStyle::new(11.0, 500.0).lh(14.0).tracking(0.2);
    row()
        .role("none")
        .w_full()
        .h(LIST_ROW_HEIGHT)
        .shrink()
        .pt(14.0)
        .pb(4.0)
        .pl(LIST_LEFT_GUTTER)
        .pr(20.0)
        .child(text(label).font(group_font).color(c.text_faint))
}

pub(crate) fn list_footer_row(k: &'static Kit) -> El {
    let c = &k.c;
    row()
        .key("list-footer")
        .w_full()
        .h(LIST_ROW_HEIGHT)
        .shrink()
        .center()
        .child(text("Loading more…").font(k.ty.small).color(c.text_faint))
}

/// Returns a monotonically increasing age rank (0 = Today, higher = older) and
/// display label so date sections stay cleanly ordered even when a thread is
/// bumped above newer threads.
pub(crate) fn date_group_bucket(value: Option<&str>, today: NaiveDate) -> (i32, String) {
    let Some(value) = value else {
        return (i32::MAX, "Earlier".to_owned());
    };
    let day = DateTime::parse_from_rfc3339(value)
        .ok()
        .map(|dt| dt.with_timezone(&Local).date_naive())
        .or_else(|| NaiveDate::parse_from_str(value, "%Y-%m-%d").ok());
    let Some(day) = day else {
        return (i32::MAX, "Earlier".to_owned());
    };

    if day == today {
        return (0, "Today".to_owned());
    }
    if Some(day) == today.pred_opt() {
        return (1, "Yesterday".to_owned());
    }
    let days_ago = today.signed_duration_since(day).num_days();
    if (2..=6).contains(&days_ago) {
        return (2, "This week".to_owned());
    }
    if day.year() == today.year() && day.month() == today.month() {
        return (3, "Earlier this month".to_owned());
    }
    let months_ago = (today.year() - day.year()) * 12 + (today.month() as i32 - day.month() as i32);
    let rank = 4 + months_ago.max(1);
    let label = if day.year() == today.year() {
        day.format("%B").to_string()
    } else {
        day.format("%B %Y").to_string()
    };
    (rank, label)
}

#[cfg(test)]
fn date_group_label(value: Option<&str>, today: NaiveDate) -> String {
    date_group_bucket(value, today).1
}

pub(crate) fn format_date(value: Option<&str>) -> String {
    let Some(value) = value else {
        return String::new();
    };
    let today = Local::now().date_naive();
    if let Ok(date) = DateTime::parse_from_rfc3339(value) {
        let date = date.with_timezone(&Local);
        let day = date.date_naive();
        if day == today {
            return date.format("%H:%M").to_string();
        }
        if Some(day) == today.pred_opt() {
            return "Yesterday".to_owned();
        }
        if date.year() == today.year() {
            return date.format("%b %d").to_string();
        }
        return date.format("%b %d, %Y").to_string();
    }
    chrono::NaiveDate::parse_from_str(value, "%Y-%m-%d")
        .ok()
        .map(|date| {
            if date.year() == today.year() {
                date.format("%b %d").to_string()
            } else {
                date.format("%b %d, %Y").to_string()
            }
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_are_relative_to_today() {
        let now = Local::now();
        assert_eq!(
            format_date(Some(&now.to_rfc3339())),
            now.format("%H:%M").to_string()
        );
        let yesterday = now - chrono::Duration::days(1);
        assert_eq!(format_date(Some(&yesterday.to_rfc3339())), "Yesterday");
        assert_eq!(format_date(Some("2020-01-02")), "Jan 02, 2020");
    }

    #[test]
    fn date_groups_bucket_today_yesterday_and_older_dates() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 15).unwrap();
        assert_eq!(date_group_label(Some("2026-12-15"), today), "Today");
        assert_eq!(date_group_label(Some("2026-12-14"), today), "Yesterday");
        assert_eq!(date_group_label(Some("2026-12-11"), today), "This week");
        assert_eq!(
            date_group_label(Some("2026-12-01"), today),
            "Earlier this month"
        );
        assert_eq!(date_group_label(Some("2026-10-03"), today), "October");
        assert_eq!(date_group_label(Some("2025-11-20"), today), "November 2025");
    }

    #[test]
    fn bumped_older_threads_do_not_duplicate_month_headers() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 2).unwrap();
        let dates = [
            Some("2026-12-02"),
            Some("2026-12-01"),
            Some("2026-10-15"), // bumped older thread sitting above This week
            Some("2026-11-29"),
            Some("2026-10-10"),
        ];
        let mut buckets: Vec<(i32, String)> = dates
            .into_iter()
            .map(|d| date_group_bucket(d, today))
            .collect();
        for i in (0..buckets.len().saturating_sub(1)).rev() {
            if buckets[i + 1].0 < buckets[i].0 {
                buckets[i] = buckets[i + 1].clone();
            }
        }
        let labels: Vec<&str> = buckets.iter().map(|(_, l)| l.as_str()).collect();
        assert_eq!(
            labels,
            ["Today", "Yesterday", "This week", "This week", "October"]
        );
    }
}
