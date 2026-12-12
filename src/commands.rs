use crate::hey::Mailbox;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Context {
    Mail,
    Screener,
    Global,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    SwitchMailbox(Mailbox),
    OpenScreener,
    Refresh,
    OpenSearch,
    OpenDrafts,
    OpenSent,
    SwitchAccount,
    OpenLabels,
    OpenCollections,
    OpenWorkflows,
    OpenClips,
    OpenSnippets,
    LabelThread,
    NewMessage,
    Reply,
    Forward,
    ToggleRich,
    MarkSeen,
    MarkUnseen,
    Move(Mailbox),
    Trash,
    Spam,
    Ignore,
    StopIgnoring,
    BubbleUp,
    MarkRead,
    ScreenerApprove,
    ScreenerDeny,
    ScreenerSpam,
    ScreenerClear,
    ScreenerToggleTab,
    OpenSettings,
    ToggleHelp,
    ScrollTop,
    ScrollBottom,
    ToggleReadOnPreview,
    ToggleNotifications,
    ToggleDockBadge,
    ToggleBackground,
    CheckForUpdates,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command {
    pub action: Action,
    pub title: &'static str,
    pub shortcut: &'static str,
    pub context: Context,
}

const MOVE_TARGETS: [Mailbox; 5] = [
    Mailbox::Imbox,
    Mailbox::Feed,
    Mailbox::PaperTrail,
    Mailbox::ReplyLater,
    Mailbox::SetAside,
];

const fn command(
    action: Action,
    title: &'static str,
    shortcut: &'static str,
    context: Context,
) -> Command {
    Command {
        action,
        title,
        shortcut,
        context,
    }
}

fn switch_command(mailbox: Mailbox) -> Command {
    let (title, shortcut) = match mailbox {
        Mailbox::Imbox => ("Switch to Imbox", "1"),
        Mailbox::Feed => ("Switch to Feed", "2"),
        Mailbox::PaperTrail => ("Switch to Paper Trail", "3"),
        Mailbox::ReplyLater => ("Switch to Reply Later", "4"),
        Mailbox::SetAside => ("Switch to Set Aside", "5"),
        Mailbox::BubbleUp => ("Switch to Bubble Up", "6"),
    };
    command(
        Action::SwitchMailbox(mailbox),
        title,
        shortcut,
        Context::Mail,
    )
}

fn move_command(mailbox: Mailbox) -> Command {
    let (title, shortcut) = match mailbox {
        Mailbox::Imbox => ("Move to Imbox", "i"),
        Mailbox::Feed => ("Move to Feed", "d"),
        Mailbox::PaperTrail => ("Move to Paper Trail", "p"),
        Mailbox::ReplyLater => ("Move to Reply Later", "l"),
        Mailbox::SetAside => ("Move to Set Aside", "a"),
        Mailbox::BubbleUp => ("Move to Bubble Up", ""),
    };
    command(Action::Move(mailbox), title, shortcut, Context::Mail)
}

/// Every command the palette knows, in the order they are shown before searching.
pub fn all() -> Vec<Command> {
    let mut commands = Vec::with_capacity(48);

    commands.extend(Mailbox::ALL.into_iter().map(switch_command));
    commands.extend([
        command(Action::OpenScreener, "Open Screener", "s", Context::Global),
        command(Action::Refresh, "Refresh", "⌘R", Context::Global),
        command(Action::OpenSearch, "Search Mail", "/", Context::Global),
        command(Action::OpenDrafts, "Open Drafts", "D", Context::Global),
        command(Action::OpenSent, "Sent Mail", "", Context::Global),
        command(Action::SwitchAccount, "Switch Account", "", Context::Global),
        command(Action::OpenLabels, "Labels", "L", Context::Global),
        command(Action::OpenCollections, "Collections", "", Context::Global),
        command(Action::OpenWorkflows, "Workflows", "", Context::Global),
        command(Action::OpenClips, "Clips", "", Context::Global),
        command(Action::OpenSnippets, "Snippets", "", Context::Global),
        command(Action::LabelThread, "Label Thread…", "", Context::Mail),
        command(Action::NewMessage, "New Message", "n", Context::Mail),
        command(Action::Reply, "Reply", "r", Context::Mail),
        command(Action::Forward, "Forward", "f", Context::Mail),
        command(Action::ToggleRich, "Toggle Rich View", "o", Context::Mail),
        command(Action::MarkSeen, "Mark as Seen", "e", Context::Mail),
        command(Action::MarkUnseen, "Mark as Unseen", "u", Context::Mail),
    ]);
    commands.extend(MOVE_TARGETS.into_iter().map(move_command));
    commands.extend([
        command(Action::Trash, "Move to Trash", "t", Context::Mail),
        command(Action::Spam, "Mark as Spam", "!", Context::Mail),
        command(Action::Ignore, "Ignore Thread", "-", Context::Mail),
        command(
            Action::StopIgnoring,
            "Stop Ignoring Thread",
            "+",
            Context::Mail,
        ),
        command(Action::BubbleUp, "Bubble Up…", "z", Context::Mail),
        command(Action::MarkRead, "Open Thread", "Enter", Context::Mail),
        command(
            Action::ScreenerApprove,
            "Screener: Approve Sender",
            "a",
            Context::Screener,
        ),
        command(
            Action::ScreenerDeny,
            "Screener: Deny Sender",
            "x",
            Context::Screener,
        ),
        command(
            Action::ScreenerSpam,
            "Screener: Deny Sender as Spam",
            "!",
            Context::Screener,
        ),
        command(
            Action::ScreenerClear,
            "Screener: Clear Queue",
            "c",
            Context::Screener,
        ),
        command(
            Action::ScreenerToggleTab,
            "Screener: Toggle Waiting/History Tab",
            "h",
            Context::Screener,
        ),
        command(Action::OpenSettings, "Open Settings", ",", Context::Global),
        command(Action::ToggleHelp, "Toggle Help", "?", Context::Global),
        command(Action::ScrollTop, "Scroll to Top", "Home", Context::Global),
        command(
            Action::ScrollBottom,
            "Scroll to Bottom",
            "End",
            Context::Global,
        ),
        command(
            Action::ToggleReadOnPreview,
            "Toggle Mark Read When Opened",
            "",
            Context::Mail,
        ),
        command(
            Action::ToggleNotifications,
            "Toggle Imbox Notifications",
            "",
            Context::Global,
        ),
        command(
            Action::ToggleDockBadge,
            "Toggle Dock Badge",
            "",
            Context::Global,
        ),
        command(
            Action::ToggleBackground,
            "Toggle Run in Background",
            "",
            Context::Global,
        ),
        command(
            Action::CheckForUpdates,
            "Check for Updates…",
            "",
            Context::Global,
        ),
    ]);

    commands
}

fn available(context: Context) -> impl Iterator<Item = Command> {
    all()
        .into_iter()
        .filter(move |command| command.context == Context::Global || command.context == context)
}

/// Searches the commands available in a context.
///
/// An empty query keeps the palette's natural order. Otherwise results are ranked
/// by exact, prefix, substring, and subsequence matches, with the title taking
/// precedence over the shortcut hint. Equal scores keep their natural order.
pub fn filter(query: &str, context: Context) -> Vec<Command> {
    let query = query.trim().to_lowercase();
    let commands = available(context);

    if query.is_empty() {
        return commands.collect();
    }

    let mut matches: Vec<(u32, Command)> = commands
        .filter_map(|command| command_score(&query, &command).map(|score| (score, command)))
        .collect();
    matches.sort_by_key(|left| std::cmp::Reverse(left.0));
    matches.into_iter().map(|(_, command)| command).collect()
}

fn command_score(query: &str, command: &Command) -> Option<u32> {
    let title = command.title.to_lowercase();
    let shortcut = command.shortcut.to_lowercase();
    let title_score = text_score(query, &title).map(|score| score + 1);
    let shortcut_score = text_score(query, &shortcut);
    title_score.max(shortcut_score)
}

/// Scores a match from 0 to 1000. Exact matches beat prefixes, prefixes beat
/// substrings, and substrings beat a scattered subsequence.
fn text_score(query: &str, text: &str) -> Option<u32> {
    if query.is_empty() || text.is_empty() {
        return None;
    }
    if text == query {
        return Some(1000);
    }
    if text.starts_with(query) {
        return Some(800);
    }
    if let Some(index) = text.find(query) {
        return Some(600_u32.saturating_sub(index as u32));
    }

    let mut query_chars = query.chars();
    let mut wanted = query_chars.next()?;
    let mut previous_match = None;
    let mut gaps = 0_usize;

    for (index, character) in text.chars().enumerate() {
        if character != wanted {
            continue;
        }
        if let Some(previous) = previous_match {
            gaps = gaps.saturating_add(index.saturating_sub(previous + 1));
        }
        previous_match = Some(index);
        match query_chars.next() {
            Some(next) => wanted = next,
            None => return Some(400_u32.saturating_sub(gaps.min(300) as u32)),
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn has_action(commands: &[Command], action: Action) -> bool {
        commands.iter().any(|command| command.action == action)
    }

    #[test]
    fn empty_query_returns_the_commands_for_the_context() {
        let global = filter("", Context::Global);
        assert!(!global.is_empty());
        assert!(
            global
                .iter()
                .all(|command| command.context == Context::Global)
        );

        let mail = filter("", Context::Mail);
        assert!(
            mail.iter()
                .any(|command| command.context == Context::Global)
        );
        assert!(mail.iter().any(|command| command.context == Context::Mail));
        assert!(
            mail.iter()
                .all(|command| command.context != Context::Screener)
        );

        let screener = filter("", Context::Screener);
        assert!(
            screener
                .iter()
                .any(|command| command.context == Context::Global)
        );
        assert!(
            screener
                .iter()
                .any(|command| command.context == Context::Screener)
        );
        assert!(
            screener
                .iter()
                .all(|command| command.context != Context::Mail)
        );

        assert_eq!(mail.len(), 44);
        assert_eq!(screener.len(), 24);
        assert_eq!(global.len(), 19);
        assert_eq!(filter("   ", Context::Mail), mail);
    }

    #[test]
    fn search_is_case_insensitive() {
        let lower = filter("settings", Context::Global);
        let upper = filter("SETTINGS", Context::Global);
        let mixed = filter("SeTtInGs", Context::Global);

        assert_eq!(lower, upper);
        assert_eq!(lower, mixed);
        assert!(has_action(&lower, Action::OpenSettings));
    }

    #[test]
    fn search_matches_subsequences_and_ranks_matches() {
        let switches = filter("swt", Context::Mail);
        assert!(has_action(&switches, Action::SwitchMailbox(Mailbox::Imbox)));
        assert!(
            switches
                .iter()
                .all(|command| command.context != Context::Screener)
        );

        let approvals = filter("aprv", Context::Screener);
        assert!(has_action(&approvals, Action::ScreenerApprove));

        let exact = filter("refresh", Context::Global);
        assert_eq!(
            exact.first().map(|command| command.action),
            Some(Action::Refresh)
        );
    }

    #[test]
    fn every_action_appears_at_least_once() {
        let mut expected = vec![
            Action::OpenScreener,
            Action::Refresh,
            Action::OpenSearch,
            Action::OpenDrafts,
            Action::OpenSent,
            Action::SwitchAccount,
            Action::OpenLabels,
            Action::OpenCollections,
            Action::OpenWorkflows,
            Action::OpenClips,
            Action::OpenSnippets,
            Action::LabelThread,
            Action::NewMessage,
            Action::Reply,
            Action::Forward,
            Action::ToggleRich,
            Action::MarkSeen,
            Action::MarkUnseen,
            Action::Trash,
            Action::Spam,
            Action::Ignore,
            Action::StopIgnoring,
            Action::BubbleUp,
            Action::MarkRead,
            Action::ScreenerApprove,
            Action::ScreenerDeny,
            Action::ScreenerSpam,
            Action::ScreenerClear,
            Action::ScreenerToggleTab,
            Action::OpenSettings,
            Action::ToggleHelp,
            Action::ScrollTop,
            Action::ScrollBottom,
            Action::ToggleReadOnPreview,
            Action::ToggleNotifications,
            Action::ToggleDockBadge,
            Action::ToggleBackground,
            Action::CheckForUpdates,
        ];
        expected.extend(Mailbox::ALL.into_iter().map(Action::SwitchMailbox));
        expected.extend(MOVE_TARGETS.into_iter().map(Action::Move));

        let commands = all();
        let actions: Vec<Action> = commands.iter().map(|command| command.action).collect();
        for action in &expected {
            assert!(actions.contains(action), "missing command for {action:?}");
        }
        assert_eq!(actions.len(), expected.len());
        assert_eq!(actions.len(), 49);
    }
}
