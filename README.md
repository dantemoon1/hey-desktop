# HEY Desktop

A native desktop client for HEY, built with Rune.

Not affiliated with or endorsed by 37signals.

## Goals

- A fast, native mail and calendar experience
- Self-contained installation with browser-based sign-in
- macOS first, with Linux support planned
- Privacy-first, local-first architecture

## Status

Private alpha. Core mail workflows are implemented and being hardened for daily-driver use: a Rune native shell that follows macOS light and dark appearance (with an adaptive app icon), an embedded HEY CLI, browser OAuth onboarding, a focused full-canvas inbox and thread reader, mail search with refinements (including Sent Mail), attachment viewing/saving and drag-and-drop composer attachments, a composer with Cc/Bcc, contact autocomplete, send-as sender selection, reusable snippets, and a unified Drafts view, Bubble Up scheduling, multi-account switching, multi-select bulk triage, Labels, Collections, Workflows, Bundles, Clips & Snippets, live updates with selective native notifications and a Dock badge, the Screener, a command palette, and keyboard- and pointer-complete triage.

Not yet implemented: contact management UI and calendar.

The currently verified artifact is the macOS 13+ Apple Silicon `.app`.

## Install

Download the latest `HEY-Desktop-*-macos-arm64.dmg` from GitHub Releases, open it, and drag **HEY Desktop** into **Applications**. The app is self-contained: it bundles the pinned official HEY CLI and signs in through your browser. Preview builds without Developer ID notarization may need to be opened once from Finder's context menu or allowed in System Settings.

## Architecture

HEY Desktop is a Rust application built with Rune. The source is organized by responsibility:

- `src/app/`: application state, mailbox flows, triage, search, compose, library, and keyboard routing
- `src/ui/`: native views, lists, reader, composer, overlays, and onboarding
- `src/hey.rs`: typed access to the official HEY CLI and its JSON output
- `src/cache.rs`: local SQLite cache and preferences
- `src/watch.rs`: live mailbox updates
- `src/reading.rs`: message cleanup and safe plain-text rendering
- `src/rich.rs`: isolated native webview integration for optional rich rendering
- `src/images.rs`: HEY-proxy image fetching and retention
- `src/notify.rs`: native notifications and Dock badge
- `src/brand.rs`: generated monochrome brand assets
- `src/commands.rs`: command palette actions and search

## Development

Requires Rust 1.99.1. Running from source also needs the official HEY CLI on your PATH, or `HEY_CLI_PATH` pointing at its executable.

```sh
cargo run
cargo test
cargo clippy --all-targets -- -D warnings
make package
make notices
make release-macos
```

`make package` builds the macOS app, compiles the light/dark app icon asset catalog (using `actool`, falling back to `iconutil`), and downloads the official HEY CLI v1.7.0 for the host architecture into `target/hey-cli-1.7.0/`, verifying its SHA-256 against the release checksums. `HEY_CLI_PATH` remains a development override; `REQUIRE_PINNED_CLI=1` rejects it and always uses the pinned release. `make notices` regenerates `third-party/THIRD-PARTY-NOTICES.md` from the locked Cargo dependency graph, and `make notices-check` verifies it in CI. `make release-macos` creates a release `.app`, `.dmg`, `.zip`, and `SHA256SUMS.txt` in `dist/`.

Local packages are ad-hoc signed. Set `SIGN_IDENTITY` to a Developer ID Application identity for Hardened Runtime signing with a secure timestamp. `NOTARIZE=1` submits the app and disk image with `notarytool`, staples them, and verifies them with `codesign`, `spctl`, and `stapler`; it uses `NOTARY_PROFILE` when set, or otherwise requires `APPLE_ID`, `APPLE_TEAM_ID`, and `APPLE_APP_SPECIFIC_PASSWORD`.

The macOS release workflow runs locally, so publishing a release does not consume GitHub Actions minutes. Store notarization credentials once with `xcrun notarytool store-credentials` and a keychain profile name, then run `NOTARY_PROFILE=<profile-name> make publish-release`. The release script verifies formatting, Clippy, tests, notices, and a clean tracked worktree; signs, packages, checksums, and optionally notarizes the app and disk image; then creates a draft GitHub Release with the GitHub CLI. Use `make publish-release-dry` to run the full verification and packaging path without contacting GitHub. `AD_HOC=1` forces an ad-hoc signed build, and `SIGN_IDENTITY`, `APP_VERSION`, `NOTARIZE`, `ALLOW_DIRTY`, and `DRY_RUN` can be overridden explicitly.

## Local cache

Mail is cached in SQLite at `~/Library/Application Support/HEY Desktop/cache.db`, written through whenever a mailbox or a thread is fetched. The cache is scoped to the signed-in HEY identity and account filter, so accounts never share rows. Both paint from the cache before the CLI answers, so the app opens and reads with the network down. A successful refresh replaces the mailbox's cached snapshot with the freshly fetched first page; older pages you had scrolled through are loaded again on demand. `⌘R` refetches the mailbox and the open thread; threads nobody has opened for 30 days are dropped at startup. `HEY_DESKTOP_CACHE` points the cache at another file.

## Live mail

The app follows the mailboxes through `hey watch`, so mail arrives without a refresh: rows are added where mail arrives, changed rows are updated in place, and the highlighted row stays highlighted while new mail lands above it. A thread that changes while it is open is re-read without moving your place in it. When the feed drops the app starts it again, backing off while it keeps failing. The watch gives up after twenty minutes and is started again, which is what keeps a copy left behind by a crash from living forever. Calendars stay out of the stream for now.

Selective native macOS notifications (off by default, toggled in Settings `,` or via `⌘K`) alert silently on newly arriving Imbox mail while the app is unfocused, with click-to-open and a **Mark Seen** action button; notifications are cleared automatically once a thread is read or triaged. The **Dock badge** (on by default, also toggleable in Settings) shows the unread Imbox plus waiting Screener count.

## The Screener

New senders wait in the Screener before their mail reaches any box, and the app places it in the top navigation bar (`s` or `7`). When anyone is waiting, the tab shows the pending count. The view lists waiting senders or past decisions — swapped with `h` or the sub-bar toggle — with inline Approve, Deny, Spam, and Preview in HEY actions on the selected row, context menus, and `a`/`x`/`!`/`c` shortcuts. Clearing the queue asks for confirmation first. Preview in HEY (`Space` or `Enter`) opens the Screener in your browser to inspect the waiting message body the CLI cannot show. The live feed carries no clearance events, so the waiting count is polled once a minute; `⌘R` reloads the Screener when it is on screen.

## Pictures in mail

HEY rewrites every remote picture in a message to its own proxy, so picture fetching is HTTPS-only: the app fetches HEY-provided `https://gopher.hey.com` URLs and never the sender's host. Bytes are kept beside the mail cache in `pictures/`, so a picture is downloaded once. Nothing is fetched until a message is selected. The fetch uses the system's `curl`, with redirects disabled, a 10-second timeout, and a 12 MB cap, so no HTTP stack ships in the app.

## Reading mail

Imbox groups messages into **New for you** and **Previously seen**, with a quiet caught-up state when nothing is unread; the other mailboxes group messages into monotonic date buckets. Moving the highlight through the list pre-fetches threads quietly in the background, so opening a thread (`Enter`, `Space`, `→`, or click) shows it immediately in a focused full-canvas reader. When HEY reports that it stripped spy trackers from a message, a quiet shield indicator sits in the thread header. File attachments appear inline under their message (and as a compact strip above the rich view): click an attachment to open it in its default app, or use the download button or context menu to save it with a native Save sheet and reveal it in Finder.

## Searching mail

Press `/` or `⌘F` (or click the search button in the top bar) to search across HEY via `hey search`. Results stream in page by page in the same full-width list and open into the focused thread reader (with `[` / `]` stepping across matches and `Esc` returning to your results). Refine queries with the **Box**, **Date**, and **Attachment** filter chips or inline operators (`from:`, `to:`, `subject:`, `in:`, `label:`, `has:`).

## Clean and rendered views

The default reading view is the CLI's Markdown: no HTML engine, no script. A campaign's picture usually arrives wrapped in a link — `[image](tracker)` — so the picture is gone and a click tracker carrying your address stands in its place. `src/reading.rs` puts the picture back from the message's own HTML and tidies the rest: impression pixels, a picture repeated back to back, a row of `[Star]` widget links, tables drawn with nothing in them, a double-escaped `&amp;`, long quoted replies collapsed to one line, signatures cut at their `--` delimiter, and trailing boilerplate paragraphs (unsubscribe and legal links, the "sent to" line, the postal address, copyright) dropped. Bodies are set in a 680 pt column, and a picture that cannot be fetched leaves nothing behind rather than its label.

When a message still does not look right, `o` — or the eye icon ("Render as sent") in the thread header — asks whether to render it as sent. The More menu opens the thread in HEY, copies its link, or toggles between the cleaned and original untrimmed body. A live reply while the rich view is open offers a Reload action instead of moving your scroll position. Rendering happens in-app: a `WKWebView` attached to the app window frames the message body beneath the native subject and sender header. The thread's rich HTML (`thread read --html`) has its CLI metadata preamble stripped and Trix attachments unwrapped, then is sanitized before loading under a restrictive Content Security Policy with JavaScript disabled, so nothing in the message can run; link clicks open in your browser instead. Choosing "Always for this sender" remembers the choice per sender address, and their threads render in-app automatically when opened. `,` opens settings, where the per-sender prompt and mark-read-when-opened can be toggled, remembered senders forgotten, the mail cache cleared, and the account signed out. Where no webview can attach (non-macOS, headless), `o` opens the thread in HEY on the web instead.

## Keyboard

Navigation is unified around a top bar (the six mailboxes plus the Screener), a full-width message list, and a focused thread reader.

- `1`–`6` / `s` (or `7`): switch mailbox or open the Screener
- `Tab` / `⇧Tab`: cycle across mailboxes and the Screener
- `↑` / `↓` or `j` / `k`: move in the list or scroll an open thread
- `Enter` / `Space` / `→`: open the highlighted thread (`Space` / `⇧Space` pages an open thread; `Enter` marks an already-open thread read immediately)
- `Esc` / `←`: return to the message list (or close an open overlay)
- `[` / `]`: step to the previous or next thread while reading
- `Page Up` / `Page Down`: page the list or scroll an open thread
- `Home` / `End`: jump to the top or bottom
- `e` / `u`: mark seen / unseen
- `i` / `d` / `p`: move to Imbox / Feed / Paper Trail
- `l` / `a`: move to Reply Later / Set Aside
- `t`: trash
- `!`: spam
- `-` / `+`: ignore / stop ignoring
- `z`: Bubble Up (now, later today, tomorrow, weekend, next week, custom date, or cancel)
- `x` / `⇧↑` / `⇧↓` / `⌘A`: select rows for bulk triage (`Esc` clears selection)
- `n`: write a new message
- `D`: open Drafts
- `L`: open Labels, Collections, Workflows, Clips & Snippets
- `r` / `f`: reply to / forward the selected thread
- `o`: toggle the rendered rich-HTML view ("Render as sent"); opens HEY on the web where no webview can attach
- in the Screener: `a` / `x` / `!`: approve / deny / deny as spam, `c`: clear the queue, `h`: waiting / history, `Space` / `Enter`: preview in HEY
- `/` or `⌘F`: search mail
- `⌘K`: command palette
- `,`: settings
- `⌘R`: refresh
- `?`: keyboard shortcuts
- `⌘Q`: quit

## Writing mail

`r`, `f` and `n` open a modal compose sheet: a reply is addressed by HEY itself (with the resolved envelope shown), a forward and a new message name their recipient (and a new message its subject), and **Cc / Bcc** expands additional recipient fields. When an account has multiple send-as addresses, a **From** selector appears on new messages. Typing in `To`, `Cc`, or `Bcc` suggests contacts and recent senders (`↑`/`↓` to navigate, `Enter`/`Tab` to insert, `Esc` to dismiss). `Tab` walks the fields, a plain `Enter` breaks a paragraph in the body, and `⌘↩` sends. Nothing is sent until then. New messages and replies include a paperclip **Attach** button (using the native macOS file picker) and accept files dragged and dropped directly onto the compose sheet. The header has Send and Close buttons, and `Esc` or a click outside the sheet puts it away. Closing with unsent changes offers Save draft, Discard, or Cancel; drafts are restored the next time that compose session opens, mirrored to HEY when supported, and browsable anytime in **Drafts** (`D` or `⌘K` → *Open Drafts*). **Sent Mail** is available from `⌘K` via a `from:` search on your default sender address.

## License & Attribution

HEY Desktop is available under the MIT License; see `LICENSE`. Bundled and dependent third-party components are attributed in `third-party/THIRD-PARTY-NOTICES.md`.
