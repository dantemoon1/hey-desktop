# Security

HEY Desktop is designed to keep mail access narrow, local, and auditable.

- Authentication uses the official HEY CLI's browser OAuth flow. Credentials and tokens are stored by the HEY CLI in macOS Keychain rather than by the application.
- The crate uses `#![deny(unsafe_code)]` everywhere except the isolated `src/rich.rs` module, whose platform FFI is required to attach the native webview.
- Optional rich message rendering uses a `WKWebView` with JavaScript disabled. Message HTML is sanitized first and loaded under a restrictive Content Security Policy; links open in the user's browser.
- Remote pictures are fetched only from HEY's HTTPS image proxy. Sender-controlled hosts are not contacted, redirects are disabled, and downloads are size-limited.
- The local mail cache and attachment preview directory are created with owner-only permissions. Compose and reply bodies are passed to the HEY CLI over standard input rather than command-line arguments.
- Release builds embed the official HEY CLI v1.7.0 downloaded from its public release and verified against the published SHA-256 checksum before packaging.
- Dependency and release notices are generated from the locked Cargo dependency graph and checked in CI.

## Reporting a vulnerability

Please report security issues privately through GitHub Security Advisories for this repository. Do not open a public issue with sensitive details or include real mail content, credentials, tokens, or personal data in a report.
