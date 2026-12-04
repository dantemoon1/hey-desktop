use super::*;
use serde_json::Value;

fn postings(json: &str) -> Vec<Posting> {
    let value: Value = serde_json::from_str(json).unwrap();
    serde_json::from_value(value).unwrap()
}

fn page_with_ids(ids: &[i64], next_page: Option<&str>) -> BoxPage {
    BoxPage {
        postings: ids
            .iter()
            .map(|id| serde_json::from_value(serde_json::json!({"id": id})).unwrap())
            .collect(),
        next_page: next_page.map(str::to_owned),
    }
}

#[test]
fn initial_box_fetch_chains_short_pages_until_viewport_fills() {
    let mut second_ids = vec![2];
    second_ids.extend(3..=18);
    let third_ids: Vec<i64> = (19..=32).collect();
    let mut pages = std::collections::VecDeque::from([
        page_with_ids(&[1, 2], Some("cursor-2")),
        page_with_ids(&second_ids, Some("cursor-3")),
        page_with_ids(&third_ids, Some("cursor-4")),
    ]);
    let mut requested = Vec::new();

    let page = collect_initial_pages(|cursor| {
        requested.push(cursor.map(str::to_owned));
        Ok(pages.pop_front().unwrap())
    })
    .unwrap();

    assert_eq!(
        requested,
        vec![
            None,
            Some("cursor-2".to_owned()),
            Some("cursor-3".to_owned())
        ]
    );
    let ids: Vec<i64> = page.postings.iter().map(|posting| posting.id).collect();
    assert_eq!(ids, (1..=32).collect::<Vec<_>>());
    assert_eq!(page.next_page.as_deref(), Some("cursor-4"));
}

#[test]
fn initial_box_fetch_respects_the_page_cap() {
    assert!(should_fill_more_initial(29, true, 1));
    assert!(!should_fill_more_initial(30, true, 1));
    assert!(!should_fill_more_initial(29, true, 4));
    assert!(!should_fill_more_initial(29, false, 1));

    let mut pages = std::collections::VecDeque::from([
        page_with_ids(&[1, 2], Some("cursor-2")),
        page_with_ids(&[3, 4], Some("cursor-3")),
        page_with_ids(&[5, 6], Some("cursor-4")),
        page_with_ids(&[7, 8], Some("cursor-5")),
        page_with_ids(&[9, 10], Some("cursor-6")),
    ]);
    let page = collect_initial_pages(|_| Ok(pages.pop_front().unwrap())).unwrap();
    assert_eq!(page.postings.len(), 8);
    assert_eq!(page.next_page.as_deref(), Some("cursor-5"));
}

#[test]
fn initial_box_fetch_keeps_the_first_page_when_a_followup_errors() {
    let mut calls = 0;
    let page = collect_initial_pages(|cursor| {
        calls += 1;
        match cursor {
            None => Ok(page_with_ids(&[1, 2], Some("cursor-2"))),
            Some("cursor-2") => Err("network unavailable".to_owned()),
            other => panic!("unexpected cursor: {other:?}"),
        }
    })
    .unwrap();

    assert_eq!(calls, 2);
    assert_eq!(
        page.postings
            .iter()
            .map(|posting| posting.id)
            .collect::<Vec<_>>(),
        vec![1, 2]
    );
    assert_eq!(page.next_page.as_deref(), Some("cursor-2"));
}

#[test]
fn cursor_moves_and_clamps() {
    assert_eq!(clamped_cursor(None, 3, 1), Some(1));
    assert_eq!(clamped_cursor(Some(0), 3, -1), Some(0));
    assert_eq!(clamped_cursor(Some(2), 3, 1), Some(2));
    assert_eq!(clamped_cursor(Some(1), 3, 8), Some(2));
    assert_eq!(clamped_cursor(Some(2), 3, -8), Some(0));
}

#[test]
fn empty_lists_have_no_cursor() {
    assert_eq!(clamped_cursor(None, 0, 1), None);
}

#[test]
fn the_highlighted_posting_is_the_one_previewed() {
    let list = postings(
        r#"[
            {"id": 10, "topic_id": 100, "kind": "topic", "name": "First"},
            {"id": 11, "topic_id": 101, "kind": "topic", "name": "Second"}
        ]"#,
    );
    let first = previewable(&list, Some(0)).unwrap();
    assert_eq!(first.topic_id, Some(100));
    let second = previewable(&list, Some(1)).unwrap();
    assert_eq!(second.topic_id, Some(101));
}

#[test]
fn postings_without_a_thread_have_no_preview() {
    let list = postings(
        r#"[
            {"id": 10, "topic_id": null, "kind": "notification", "name": "Bundled"},
            {"id": 11, "topic_id": 101, "kind": "topic", "name": "Second"}
        ]"#,
    );
    assert!(previewable(&list, Some(0)).is_none());
    assert!(previewable(&list, None).is_none());
    assert!(previewable(&list, Some(9)).is_none());
}

fn draft(kind: DraftKind) -> Draft {
    Draft {
        kind,
        sending: false,
        error: None,
    }
}

#[test]
fn draft_keys_are_stable_per_thread() {
    assert_eq!(DraftKind::New.key(), "new");
    assert_eq!(DraftKind::Reply { topic_id: 7 }.key(), "reply:7");
    assert_eq!(DraftKind::Forward { topic_id: 9 }.key(), "forward:9");
}

#[test]
fn a_reply_asks_for_no_recipient_and_no_subject() {
    let reply = draft(DraftKind::Reply { topic_id: 7 });
    assert_eq!(reply.title(), "Reply");
    assert!(!reply.wants_recipient());
    assert!(!reply.wants_subject());
    assert_eq!(draft_topic(reply.kind), Some(7));
}

#[test]
fn a_forward_asks_for_a_recipient_and_a_new_message_for_both() {
    let forward = draft(DraftKind::Forward { topic_id: 7 });
    assert_eq!(forward.title(), "Forward");
    assert!(forward.wants_recipient());
    assert!(!forward.wants_subject());

    let new = draft(DraftKind::New);
    assert_eq!(new.title(), "New message");
    assert!(new.wants_recipient());
    assert!(new.wants_subject());
    assert_eq!(draft_topic(new.kind), None);
}

#[test]
fn mail_arriving_above_the_cursor_keeps_the_highlighted_row() {
    let mut list = postings(
        r#"[{"id": 10, "topic_id": 100, "kind": "topic"}, {"id": 11, "topic_id": 101, "kind": "topic"}]"#,
    );
    let arrived: Posting =
        serde_json::from_str(r#"{"id": 12, "topic_id": 102, "kind": "topic"}"#).unwrap();
    // The reader was on the second row, posting 11.
    let cursor = place_posting(&mut list, arrived, Some(11));
    assert_eq!(list[0].id, 12);
    assert_eq!(cursor, Some(2));
    assert_eq!(list[cursor.unwrap()].id, 11);
}

#[test]
fn a_posting_the_box_already_holds_is_replaced_where_it_sits() {
    let mut list = postings(
        r#"[{"id": 10, "topic_id": 100, "kind": "topic", "seen": false}, {"id": 11, "topic_id": 101, "kind": "topic"}]"#,
    );
    let read: Posting =
        serde_json::from_str(r#"{"id": 10, "topic_id": 100, "kind": "topic", "seen": true}"#)
            .unwrap();
    let cursor = place_posting(&mut list, read, Some(11));
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].id, 10);
    assert!(list[0].seen);
    assert_eq!(cursor, Some(1));
}

fn clearances(json: &str) -> Vec<Clearance> {
    let value: Value = serde_json::from_str(json).unwrap();
    serde_json::from_value(value).unwrap()
}

#[test]
fn the_screener_tabs_hold_their_own_rows() {
    let mut screener = Screener::new();
    screener.waiting = clearances(
        r#"[{"id": 1, "status": "pending", "name": "New", "email_address": "new@example.com"}]"#,
    );
    screener.history = clearances(
        r#"[{"id": 2, "status": "approved", "name": "Old", "email_address": "old@example.com", "decided_at": "2026-11-19"}]"#,
    );
    assert_eq!(screener.tab, ScreenerTab::Waiting);
    assert_eq!(screener.entries().len(), 1);
    assert_eq!(screener.entries()[0].sender(), "New");
    screener.tab = ScreenerTab::History;
    assert_eq!(screener.entries().len(), 1);
    assert!(!screener.entries()[0].is_pending());
    assert_eq!(screener.entries()[0].sender(), "Old");
}

#[test]
fn the_screener_cursor_clamps_to_the_tab_on_screen() {
    let mut screener = Screener::new();
    screener.waiting = clearances(
        r#"[
            {"id": 1, "status": "pending", "email_address": "a@example.com"},
            {"id": 2, "status": "pending", "email_address": "b@example.com"}
        ]"#,
    );
    assert_eq!(
        clamped_cursor(screener.cursor, screener.entries().len(), 1),
        Some(1)
    );
    assert_eq!(
        clamped_cursor(Some(1), screener.entries().len(), 1),
        Some(1)
    );
    // The history tab is empty, so it has no cursor at all.
    screener.tab = ScreenerTab::History;
    assert_eq!(clamped_cursor(Some(1), screener.entries().len(), 1), None);
}

#[test]
fn mailbox_tabs_follow_hey_shortcut_order() {
    let names: Vec<&str> = Mailbox::ALL.iter().map(|m| m.name()).collect();
    assert_eq!(
        names,
        [
            "Imbox",
            "Feed",
            "Paper Trail",
            "Reply Later",
            "Set Aside",
            "Bubble Up",
        ]
    );
}

#[test]
fn icon_composer_bundle_references_existing_assets() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let descriptor: Value = serde_json::from_str(
        &std::fs::read_to_string(root.join("assets/AppIcon.icon/icon.json")).unwrap(),
    )
    .unwrap();
    let image_names: Vec<&str> = descriptor["groups"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|group| group["layers"].as_array().unwrap().iter())
        .filter_map(|layer| layer["image-name"].as_str())
        .collect();
    assert!(!image_names.is_empty());
    for image_name in image_names {
        assert!(image_name.ends_with(".png"));
        assert!(
            root.join("assets/AppIcon.icon/Assets")
                .join(image_name)
                .is_file()
        );
    }
}

#[test]
fn tab_cycling_wraps_across_mailboxes_and_screener() {
    assert_eq!(next_section_index(0, 1, 7), 1);
    assert_eq!(next_section_index(6, 1, 7), 0);
    assert_eq!(next_section_index(0, -1, 7), 6);
    assert_eq!(next_section_index(3, -1, 7), 2);
}

fn ids(list: &[Posting]) -> Vec<i64> {
    list.iter().map(|posting| posting.id).collect()
}

#[test]
fn the_cursor_follows_its_posting_across_a_refresh() {
    let list = postings(r#"[{"id": 10}, {"id": 11}, {"id": 12}]"#);
    assert_eq!(cursor_for_page(&list, Some(11), Some(0)), Some(1));
    assert_eq!(cursor_for_page(&list, Some(11), Some(2)), Some(1));
    // The posting left the snapshot: keep a clamped index instead.
    assert_eq!(cursor_for_page(&list, Some(99), Some(2)), Some(2));
    assert_eq!(cursor_for_page(&[], Some(99), Some(2)), None);
}

#[test]
fn refresh_anchor_only_follows_rows_the_reader_chose() {
    let list = postings(r#"[{"id": 10}, {"id": 11}, {"id": 12}, {"id": 13}]"#);

    assert_eq!(refresh_anchor(&list, Some(3), false, false, false), None);
    assert_eq!(refresh_anchor(&list, Some(0), true, false, false), None);
    assert_eq!(refresh_anchor(&list, Some(3), true, false, false), Some(13));
    assert_eq!(refresh_anchor(&list, Some(0), false, true, false), Some(10));
    assert_eq!(refresh_anchor(&list, Some(0), false, false, true), Some(10));
}

#[test]
fn arrival_anchor_keeps_the_top_unless_the_reader_chose_a_row() {
    let list = postings(r#"[{"id": 10}, {"id": 11}, {"id": 12}, {"id": 13}]"#);

    assert_eq!(arrival_anchor(&list, Some(0), false, false, false), None);
    assert_eq!(arrival_anchor(&list, Some(0), true, false, false), Some(10));
    assert_eq!(arrival_anchor(&list, Some(3), true, false, false), Some(13));
    assert_eq!(arrival_anchor(&list, Some(0), false, true, false), Some(10));
    assert_eq!(arrival_anchor(&list, Some(0), false, false, true), Some(10));
}

#[test]
fn cursor_for_page_pins_to_the_top_without_an_anchor_or_current_row() {
    let list = postings(r#"[{"id": 10}, {"id": 11}]"#);
    assert_eq!(cursor_for_page(&list, None, None), Some(0));
}

#[test]
fn rich_webview_only_shows_when_thread_is_open_and_unobstructed() {
    assert!(should_show_rich(true, Some(42), false, false, false));
    assert!(!should_show_rich(false, Some(42), false, false, false));
    assert!(!should_show_rich(true, None, false, false, false));
    assert!(!should_show_rich(true, Some(42), true, false, false));
    assert!(!should_show_rich(true, Some(42), false, true, false));
    assert!(!should_show_rich(true, Some(42), false, false, true));
}

#[test]
fn only_pictures_that_survive_the_reading_pass_are_fetched() {
    let entries: Vec<Entry> = serde_json::from_str(
        r#"[
            {"id": 1, "body": "![pixel](https://gopher.hey.com/a?stpe=pixel)\n\n![shown](https://gopher.hey.com/shown.png)"},
            {"id": 2, "body": "[image](https://tracker.example/click)"}
        ]"#,
    )
    .unwrap();
    let pictures = vec!["https://gopher.hey.com/restored.png".to_owned()];
    assert_eq!(
        visible_picture_sources(&entries, &pictures),
        vec![
            "https://gopher.hey.com/restored.png".to_owned(),
            "https://gopher.hey.com/shown.png".to_owned(),
        ]
    );
}

#[test]
fn an_updated_posting_does_not_insert_itself_into_the_list() {
    let mut list = postings(r#"[{"id": 1}, {"id": 2}]"#);
    let updated: Posting = serde_json::from_str(r#"{"id": 2, "name": "New"}"#).unwrap();
    let unknown: Posting = serde_json::from_str(r#"{"id": 99}"#).unwrap();
    let cursor = update_posting_in_place(&mut list, updated, Some(1));
    assert_eq!(ids(&list), [1, 2]);
    assert_eq!(list[1].name, "New");
    assert_eq!(cursor, Some(0));

    let cursor = update_posting_in_place(&mut list, unknown, Some(1));
    assert_eq!(ids(&list), [1, 2]);
    assert_eq!(cursor, Some(0));
}

#[test]
fn onboarding_enter_routes_by_state() {
    assert_eq!(
        onboarding_enter_action(false, false, false),
        OnboardingEnter::StartLogin
    );
    assert_eq!(
        onboarding_enter_action(false, false, true),
        OnboardingEnter::RetryAuth
    );
    assert_eq!(
        onboarding_enter_action(true, false, false),
        OnboardingEnter::Ignore
    );
    assert_eq!(
        onboarding_enter_action(false, true, false),
        OnboardingEnter::Ignore
    );
}

#[test]
fn tracker_shield_shows_only_when_blocked_trackers_is_true() {
    let blocked: Posting = serde_json::from_str(r#"{"id": 1, "blocked_trackers": true}"#).unwrap();
    let clean: Posting = serde_json::from_str(r#"{"id": 2, "blocked_trackers": false}"#).unwrap();
    let unknown: Posting = serde_json::from_str(r#"{"id": 3, "kind": "section"}"#).unwrap();
    assert!(has_blocked_trackers(Some(&blocked)));
    assert!(!has_blocked_trackers(Some(&clean)));
    assert!(!has_blocked_trackers(Some(&unknown)));
    assert!(!has_blocked_trackers(None));
}

#[test]
fn rich_html_includes_warm_dark_mode_paper_media_query() {
    let html = build_rich_html("<p>Hello</p>");
    assert!(html.contains("background:#fcfcfc"));
    assert!(html.contains("@media (prefers-color-scheme: dark)"));
    assert!(html.contains("background:#f4f4f2"));
    assert!(html.contains("<p>Hello</p>"));
}

#[test]
fn search_pagination_deduplicates_and_detects_end() {
    let first: SearchResult =
        serde_json::from_str(r#"{"id": 1, "topic_id": 10, "subject": "One", "messages": []}"#)
            .unwrap();
    let second: SearchResult =
        serde_json::from_str(r#"{"id": 2, "topic_id": 11, "subject": "Two", "messages": []}"#)
            .unwrap();
    let duplicate: SearchResult = serde_json::from_str(
        r#"{"id": 3, "topic_id": 10, "subject": "Duplicate", "messages": []}"#,
    )
    .unwrap();
    let mut results = vec![first.clone()];
    assert_eq!(
        append_search_results(&mut results, vec![duplicate, second]),
        1
    );
    assert_eq!(results.len(), 2);
    assert_eq!(results[0].subject, "One");
    assert_eq!(results[1].subject, "Two");

    let page: Vec<SearchResult> = Vec::new();
    assert_eq!(append_search_results(&mut results, page), 0);
    assert!(!search_has_more(0));
    assert!(!search_has_more(9));
    assert!(search_has_more(10));
}

#[test]
fn draft_attachments_deduplicate_and_dirty_check() {
    let path = PathBuf::from("/tmp/a file.pdf");
    let mut list = Vec::new();
    add_draft_attachments(&mut list, vec![path.clone(), path.clone()]);
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].name, "a file.pdf");
    let clean = (
        String::new(),
        String::new(),
        String::new(),
        String::new(),
        String::new(),
    );
    assert!(!draft_content_dirty(&clean, &clean, false));
    assert!(draft_content_dirty(&clean, &clean, true));
}

#[test]
fn contact_autocomplete_matches_ranks_and_applies() {
    let contacts = vec![
        Contact {
            name: Some("Maya Chen".into()),
            email_address: "maya@example.com".into(),
        },
        Contact {
            name: Some("Jonas".into()),
            email_address: "jonas@example.com".into(),
        },
    ];
    let m = match_contacts(&contacts, &[], "ma");
    assert_eq!(m[0].email_address, "maya@example.com");
    assert_eq!(
        apply_contact_suggestion("a@example.com, ma", "maya@example.com"),
        "a@example.com, maya@example.com"
    );
}

#[test]
fn drop_draft_attachments_accepts_files_and_skips_directories() {
    let file = std::env::temp_dir().join("hey-drop-test.txt");
    std::fs::write(&file, "x").unwrap();
    let files: Vec<PathBuf> = vec![file.clone(), std::env::temp_dir()];
    let accepted: Vec<PathBuf> = files.iter().filter(|p| p.is_file()).cloned().collect();
    assert_eq!(accepted, vec![file]);
    let _ = std::fs::remove_file(std::env::temp_dir().join("hey-drop-test.txt"));
}

#[test]
fn autocomplete_key_cycles_accepts_and_escape_dismisses() {
    let mods = Mods::default();
    let down = KeyEvent {
        key: Key::Down,
        mods,
    };
    assert_eq!(
        autocomplete_key_step("ma", "maya@example.com", 0, 2, &down),
        AutocompleteStep::Move(1)
    );
    let up = KeyEvent { key: Key::Up, mods };
    assert_eq!(
        autocomplete_key_step("ma", "maya@example.com", 0, 2, &up),
        AutocompleteStep::Move(-1)
    );
    let enter = KeyEvent {
        key: Key::Enter,
        mods,
    };
    assert_eq!(
        autocomplete_key_step("ma", "maya@example.com", 0, 2, &enter),
        AutocompleteStep::Accept("maya@example.com".into())
    );
    let escape = KeyEvent {
        key: Key::Escape,
        mods,
    };
    assert_eq!(
        autocomplete_key_step("ma", "maya@example.com", 0, 2, &escape),
        AutocompleteStep::Dismiss
    );
}
#[test]
fn multi_select_toggles_orders_and_clears() {
    let list = postings(
        r#"[{"id": 1, "topic_id": 11}, {"id": 2, "topic_id": 12}, {"id": 3, "kind": "section"}]"#,
    );
    let mut selected = HashSet::new();
    toggle_select_posting(&mut selected, 2);
    toggle_select_posting(&mut selected, 1);
    toggle_select_posting(&mut selected, 2);
    assert_eq!(actionable_selected_ids(&list, &selected), vec![1]);
    toggle_select_posting(&mut selected, 3);
    assert_eq!(actionable_selected_ids(&list, &selected), vec![1]);
    selected.clear();
    assert!(actionable_selected_ids(&list, &selected).is_empty());
}

#[test]
fn bubble_custom_date_validation() {
    assert_eq!(
        validate_bubble_date("2026-12-04"),
        Ok("2026-12-04".to_owned())
    );
    assert_eq!(
        validate_bubble_date(" 2026-12-04 "),
        Ok("2026-12-04".to_owned())
    );
    assert_eq!(
        validate_bubble_date("12/04/2026"),
        Err("Use YYYY-MM-DD".to_owned())
    );
}
#[test]
fn bundle_posting_is_openable() {
    let bundle: Posting =
        serde_json::from_str(r#"{"id": 1, "kind": "bundle", "name": "Weekly digest"}"#).unwrap();
    let normal: Posting = serde_json::from_str(r#"{"id": 2, "kind": "topic"}"#).unwrap();
    assert!(bundle.is_bundle());
    assert_eq!(bundle.topic_id, None);
    assert!(!bundle.is_actionable());
    assert!(!normal.is_bundle());
}
#[test]
fn picker_helpers_filter_create_and_preview_dates() {
    let labels = vec![
        Label {
            id: 1,
            name: "Receipts".to_owned(),
            postings_count: Some(4),
        },
        Label {
            id: 2,
            name: "Family".to_owned(),
            postings_count: None,
        },
        Label {
            id: 3,
            name: "Recipe ideas".to_owned(),
            postings_count: None,
        },
    ];
    let items = label_picker_items(&labels, "rec");
    assert_eq!(
        items[0],
        LabelPickerItem::Existing(labels[0].clone()),
        "prefix match comes first"
    );
    assert_eq!(items[1], LabelPickerItem::Existing(labels[2].clone()));
    assert_eq!(items[2], LabelPickerItem::Create("rec".to_owned()));
    let empty = label_picker_items(&labels, "");
    assert_eq!(empty.last(), Some(&LabelPickerItem::RemoveAll));

    let today = chrono::NaiveDate::from_ymd_opt(2026, 12, 9).unwrap();
    assert_eq!(bubble_preset_tomorrow_meta(today), "Thu, 9:00 AM");
    let preview = bubble_custom_date_preview("2026-12-10", today).unwrap();
    assert_eq!(preview.0, "2026-12-10");
    assert_eq!(preview.1, "Schedule for Thu, Dec 10, 2026");
    assert_eq!(preview.2, "9:00 AM");
    let preview = bubble_custom_date_preview("2026-12-09", today).unwrap();
    assert_eq!(preview.2, "6:00 PM");
    assert!(bubble_custom_date_preview("12/10/2026", today).is_none());
}
