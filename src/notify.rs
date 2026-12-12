use crate::hey::{Mailbox, Posting};

pub fn should_notify_arrival(
    enabled: bool,
    app_focused: bool,
    mailbox: Mailbox,
    posting: &Posting,
    is_new: bool,
) -> bool {
    enabled
        && !app_focused
        && mailbox == Mailbox::Imbox
        && is_new
        && !posting.seen
        && !posting.muted
        && posting.is_actionable()
}

pub fn notification_id(posting_id: i64) -> String {
    format!("posting-{posting_id}")
}

pub fn mail_notification_body(posting: &Posting) -> String {
    let subject = posting.name.trim();
    let summary = posting.summary.as_deref().unwrap_or("").trim();
    let mut body = if !subject.is_empty() && !summary.is_empty() && summary != subject {
        format!("{subject} — {summary}")
    } else if !subject.is_empty() {
        subject.to_owned()
    } else if !summary.is_empty() {
        summary.to_owned()
    } else {
        "New message".to_owned()
    };
    if body.chars().count() > 140 {
        body = body
            .chars()
            .take(139)
            .collect::<String>()
            .trim_end()
            .to_owned();
        body.push('…');
    }
    body
}

pub fn mail_notification(posting: &Posting) -> rune_notify::Notification {
    let notification =
        rune_notify::Notification::new(notification_id(posting.id), posting.sender())
            .body(mail_notification_body(posting))
            .info("posting_id", posting.id.to_string())
            .action("mark_seen", "Mark Seen")
            .sound(false);
    if let Some(topic_id) = posting.topic_id {
        notification.info("topic_id", topic_id.to_string())
    } else {
        notification
    }
}

pub fn dock_badge_count(
    enabled: bool,
    signed_in: bool,
    imbox_unread: u32,
    screener_pending: i64,
) -> u32 {
    if !enabled || !signed_in {
        0
    } else {
        imbox_unread.saturating_add(screener_pending.max(0) as u32)
    }
}

pub fn dock_badge_description(count: u32) -> String {
    match count {
        0 => String::new(),
        1 => "1 unread item".to_owned(),
        n => format!("{n} unread items"),
    }
}

pub fn init(
    on_click: impl Fn(rune_notify::Click) + Send + Sync + 'static,
    on_perm: impl FnOnce(rune_notify::Permission) + Send + 'static,
) {
    if !rune_notify::available() {
        return;
    }
    let _ = rune_notify::register(&rune_notify::Identity::new(
        "dev.hey-desktop",
        "HEY Desktop",
    ));
    rune_notify::on_click(on_click);
    rune_notify::permission(on_perm);
}

/// Notifications from a process with no window: there is nothing to click
/// through to here, so a click opens the app, which hears it itself.
pub fn init_headless() {
    if rune_notify::available() {
        let _ = rune_notify::register(&rune_notify::Identity::new(
            "dev.hey-desktop",
            "HEY Desktop",
        ));
    }
}

/// Whether macOS already lets the app post, asked without prompting. Waits
/// briefly for the answer, so it is for a worker thread, not the UI.
pub fn allowed() -> bool {
    if !rune_notify::available() {
        return false;
    }
    let (answer, heard) = std::sync::mpsc::channel();
    rune_notify::permission(move |permission| {
        let _ = answer.send(permission);
    });
    matches!(
        heard.recv_timeout(std::time::Duration::from_secs(2)),
        Ok(rune_notify::Permission::Allowed | rune_notify::Permission::Provisional)
    )
}

pub fn request_permission(on_perm: impl FnOnce(rune_notify::Permission) + Send + 'static) {
    if rune_notify::available() {
        rune_notify::request_permission(on_perm);
    }
}

pub fn post_mail(posting: &Posting) {
    if rune_notify::available() {
        let _ = rune_notify::post(&mail_notification(posting));
    }
}

pub fn clear_mail(posting_id: i64) {
    if rune_notify::available() {
        rune_notify::remove(&[notification_id(posting_id).as_str()]);
    }
}

pub fn app_focused() -> bool {
    rune_notify::app_focused()
}

pub fn bring_to_front() {
    rune_notify::bring_to_front();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hey::Contact;

    fn sample_posting() -> Posting {
        Posting {
            id: 42,
            topic_id: Some(84),
            kind: "topic".into(),
            name: "Quarterly plan".into(),
            summary: Some("The final numbers are inside.".into()),
            seen: false,
            muted: false,
            created_at: None,
            contacts: vec![],
            creator: Some(Contact {
                name: Some("Maya Chen".into()),
                email_address: "maya@example.com".into(),
            }),
            sender: None,
            blocked_trackers: None,
            app_url: None,
        }
    }

    #[test]
    fn should_notify_only_for_unfocused_new_unseen_unmuted_imbox_mail() {
        let posting = sample_posting();
        assert!(should_notify_arrival(
            true,
            false,
            Mailbox::Imbox,
            &posting,
            true
        ));
        assert!(!should_notify_arrival(
            false,
            false,
            Mailbox::Imbox,
            &posting,
            true
        ));
        assert!(!should_notify_arrival(
            true,
            true,
            Mailbox::Imbox,
            &posting,
            true
        ));
        assert!(!should_notify_arrival(
            true,
            false,
            Mailbox::Feed,
            &posting,
            true
        ));
        assert!(!should_notify_arrival(
            true,
            false,
            Mailbox::Imbox,
            &posting,
            false
        ));
        let mut seen = posting.clone();
        seen.seen = true;
        assert!(!should_notify_arrival(
            true,
            false,
            Mailbox::Imbox,
            &seen,
            true
        ));
        let mut muted = posting.clone();
        muted.muted = true;
        assert!(!should_notify_arrival(
            true,
            false,
            Mailbox::Imbox,
            &muted,
            true
        ));
        let mut bundled = posting.clone();
        bundled.kind = "notification".into();
        assert!(!should_notify_arrival(
            true,
            false,
            Mailbox::Imbox,
            &bundled,
            true
        ));
    }

    #[test]
    fn mail_notification_formats_title_body_and_actions() {
        let posting = sample_posting();
        assert_eq!(notification_id(posting.id), "posting-42");
        assert_eq!(
            mail_notification_body(&posting),
            "Quarterly plan — The final numbers are inside."
        );
        let rendered = format!("{:?}", mail_notification(&posting));
        assert!(rendered.contains("posting-42"));
        assert!(rendered.contains("Maya Chen"));
        assert!(rendered.contains("posting_id"));
        assert!(rendered.contains("topic_id"));
        assert!(rendered.contains("mark_seen"));

        let mut long = sample_posting();
        long.name = "x".repeat(180);
        let body = mail_notification_body(&long);
        assert_eq!(body.chars().count(), 140);
        assert!(body.ends_with('…'));
    }

    #[test]
    fn dock_badge_counts_imbox_unread_and_screener_pending() {
        assert_eq!(dock_badge_count(true, true, 3, 2), 5);
        assert_eq!(dock_badge_count(true, true, 3, -2), 3);
        assert_eq!(dock_badge_count(false, true, 3, 2), 0);
        assert_eq!(dock_badge_count(true, false, 3, 2), 0);
        assert_eq!(dock_badge_description(0), "");
        assert_eq!(dock_badge_description(1), "1 unread item");
        assert_eq!(dock_badge_description(5), "5 unread items");
    }
}
