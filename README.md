# HEY Desktop

A fast, native desktop client for HEY on macOS, built in Rust with Rune.

Independent third-party project — not affiliated with or endorsed by 37signals.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/inbox-dark.png">
  <source media="(prefers-color-scheme: light)" srcset="docs/screenshots/inbox-light.png">
  <img alt="HEY Desktop Imbox" src="docs/screenshots/inbox-dark.png">
</picture>

## Why HEY Desktop

- **Built for HEY's workflow**: Imbox with **New for you**, **Previously seen**, and quiet Imbox Zero; The Feed, Paper Trail, Reply Later, Set Aside, Bubble Up scheduling, Screener, Bundles, Labels, Collections, Workflows, Clips, and Snippets.
- **Fast and offline-ready**: a local SQLite cache paints lists and threads immediately, while `hey watch` keeps mail live as it arrives.
- **Current before it opens**: an optional background agent keeps following HEY while the app is closed, so the Imbox is already up to date at launch and notifications still arrive. It runs as a login item you can switch off in Settings.
- **Focused reading**: a clean Markdown-first reader by default, with one-keystroke rich HTML rendering in a sanitized, JavaScript-disabled `WKWebView` and per-sender preferences.
- **Complete daily mail**: full-canvas search with operators and filter chips, Sent Mail, attachment open and Save As, drag-and-drop composer attachments, Cc/Bcc, contact autocomplete, send-as sender selection, unified local and HEY Drafts, multi-account switching, multi-select bulk triage with Undo, and quiet opt-in notifications with a Dock badge.
- **Keyboard-first**: a searchable command palette and complete keyboard control, with full pointer parity.
- **Native macOS polish**: GPU-rendered with Rune, automatic light and dark appearance, and an adaptive app icon.

![Focused thread reader with attachments](docs/screenshots/reader-dark.png)

![Compose with attachments](docs/screenshots/compose-dark.png)

## Install

Requires macOS 13 or later on Apple Silicon.

1. Download the latest `HEY-Desktop-*-macos-arm64.dmg` from [GitHub Releases](../../releases).
2. Open the disk image and drag **HEY Desktop** into **Applications**.
3. Launch the app and sign in with HEY in your browser.

HEY Desktop is self-contained. It bundles the official MIT-licensed HEY CLI, so no Homebrew or terminal setup is required. Release builds check for updates automatically with Sparkle; this can be changed in Settings.

Preview builds that are not notarized may need to be opened once from Finder's context menu, or allowed in System Settings after the first launch attempt.

## Status

Alpha. Mail is ready for daily-driver evaluation and is being hardened for public release. Calendar and Linux support are not implemented yet.

## Keyboard Shortcuts

| Action | Keys |
| --- | --- |
| **Navigate** | |
| Switch mailboxes | `1`–`6` |
| Open Screener | `s` or `7` |
| Cycle sections | `Tab` / `⇧Tab` |
| Move through mail | `↑` / `↓` or `j` / `k` |
| Open a thread | `Enter`, `Space`, or `→` |
| Return to the list | `Esc`, `Space`, or `←` |
| Previous / next thread | `[` / `]` |
| Toggle rich HTML view | `o` |
| Page or jump | `Page Up` / `Page Down`, `Home` / `End` |
| Search mail | `/` or `⌘F` |
| **Triage** | |
| Mark seen / unseen | `e` / `u` |
| Move to Imbox / Feed / Paper Trail | `i` / `d` / `p` |
| Move to Reply Later / Set Aside | `l` / `a` |
| Trash / spam | `t` / `!` |
| Ignore / stop ignoring | `-` / `+` |
| Bubble Up | `z` |
| Select for bulk triage | `x`, `⇧↑`, `⇧↓`, or `⌘A` |
| **Compose** | |
| New message | `n` |
| Reply / forward | `r` / `f` |
| Open Drafts | `D` |
| Open Library | `L` |
| Send from composer | `⌘↩` |
| **App** | |
| Command palette | `⌘K` |
| Settings | `,` |
| Refresh | `⌘R` |
| Keyboard shortcuts | `?` |
| Quit | `⌘Q` |

## Privacy & Security

- Sign-in uses HEY's browser OAuth flow through the official HEY CLI; credentials stay in macOS Keychain.
- Rich mail rendering is sanitized, JavaScript-disabled, and locked behind a restrictive Content Security Policy.
- Remote images are fetched only through HEY's HTTPS image proxy; message senders are never contacted directly.
- Local mail cache and attachment previews are stored with owner-only permissions.

See [`SECURITY.md`](SECURITY.md) for the security model and vulnerability reporting.

## Development

Requires Rust 1.99.1. Running from source also needs the official HEY CLI on your `PATH`, or `HEY_CLI_PATH` pointing at its executable.

```sh
cargo run
cargo test
cargo clippy --all-targets -- -D warnings
make package
make notices
make release-macos
```

`make package` creates the macOS app bundle and verifies the pinned official HEY CLI. `make notices` regenerates third-party license notices. `make release-macos` creates a release `.app`, `.dmg`, `.zip`, and `SHA256SUMS.txt` in `dist/`.

Releases are normally published locally without consuming GitHub Actions minutes. Store notarization credentials once with `xcrun notarytool store-credentials`, then run:

```sh
NOTARY_PROFILE=<profile-name> make publish-release
```

Use `make publish-release-dry` to run the full verification and packaging path without contacting GitHub.

### Architecture

- `src/app/` — application state, mailbox flows, triage, search, compose, library, and keyboard routing
- `src/ui/` — native views, lists, reader, composer, overlays, and onboarding
- `src/hey.rs` — typed access to the official HEY CLI and its JSON output
- `src/cache.rs` — local SQLite cache and preferences
- `src/watch.rs` — live mailbox updates
- `src/agent.rs` — the background agent (`--agent`) and the socket the app reads its feed from
- `src/login_item.rs` — login-item registration for the agent
- `src/reading.rs` — message cleanup and safe plain-text rendering
- `src/rich.rs` — isolated native webview integration for optional rich rendering
- `src/images.rs` — HEY-proxy image fetching and retention
- `src/notify.rs` — native notifications and Dock badge
- `src/brand.rs` — generated monochrome brand assets
- `src/commands.rs` — command palette actions and search

## License & Attribution

HEY Desktop is available under the MIT License; see [`LICENSE`](LICENSE). Bundled and dependent third-party components are attributed in [`third-party/THIRD-PARTY-NOTICES.md`](third-party/THIRD-PARTY-NOTICES.md).
