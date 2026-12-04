#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

AD_HOC="${AD_HOC:-0}"
ALLOW_DIRTY="${ALLOW_DIRTY:-0}"
DRY_RUN="${DRY_RUN:-0}"
NOTARY_PROFILE="${NOTARY_PROFILE:-}"
SPARKLE_ACCOUNT="${SPARKLE_ACCOUNT:-hey-desktop}"
SPARKLE_VERSION="2.10.1"
REQUIRE_APPCAST="${REQUIRE_APPCAST:-0}"

if [[ "$ALLOW_DIRTY" != "1" && "$DRY_RUN" != "1" ]]; then
  if ! git diff --quiet --ignore-submodules -- || ! git diff --cached --quiet --ignore-submodules --; then
    echo "Tracked uncommitted changes are present. Commit or stash them, or set ALLOW_DIRTY=1." >&2
    exit 1
  fi
fi

cargo fmt --all --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
python3 scripts/generate-notices.py --check

if [[ -z "${APP_VERSION:-}" ]]; then
  APP_VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)"
fi
if [[ -z "$APP_VERSION" ]]; then
  echo "Could not determine the application version from Cargo.toml." >&2
  exit 1
fi
TAG="v$APP_VERSION"

case "$(uname -m)" in
  arm64 | aarch64) ARCH="arm64" ;;
  x86_64 | amd64) ARCH="amd64" ;;
  *)
    echo "Unsupported macOS architecture: $(uname -m)" >&2
    exit 1
    ;;
esac

if [[ -z "${SIGN_IDENTITY:-}" ]]; then
  if [[ "$AD_HOC" == "1" ]]; then
    SIGN_IDENTITY="-"
  else
    identities=()
    while IFS= read -r identity; do
      identities+=("$identity")
    done < <(
      security find-identity -v -p codesigning 2>/dev/null \
        | awk -F '"' '/Developer ID Application:/ { print $2 }' \
        | sort -u
    )

    if (( ${#identities[@]} == 1 )); then
      SIGN_IDENTITY="${identities[0]}"
      echo "Using signing identity: $SIGN_IDENTITY"
    elif (( ${#identities[@]} == 0 )); then
      SIGN_IDENTITY="-"
      echo "No Developer ID Application identity found; building an ad-hoc signed release."
    else
      echo "Multiple Developer ID Application identities found. Set SIGN_IDENTITY to choose one:" >&2
      printf '  %s\n' "${identities[@]}" >&2
      exit 1
    fi
  fi
fi

if [[ -z "${NOTARIZE:-}" ]]; then
  if [[ "$SIGN_IDENTITY" != "-" ]] && {
    [[ -n "$NOTARY_PROFILE" ]] || {
      [[ -n "${APPLE_ID:-}" ]] && [[ -n "${APPLE_TEAM_ID:-}" ]] && [[ -n "${APPLE_APP_SPECIFIC_PASSWORD:-}" ]]
    }
  }; then
    NOTARIZE=1
  else
    NOTARIZE=0
  fi
fi

if [[ "$NOTARIZE" == "1" && "$SIGN_IDENTITY" == "-" ]]; then
  echo "NOTARIZE=1 requires a Developer ID Application signing identity." >&2
  exit 1
fi

echo "Building HEY Desktop $TAG for macOS $ARCH (signing: $SIGN_IDENTITY, notarize: $NOTARIZE)"
PROFILE=release \
  REQUIRE_PINNED_CLI=1 \
  CREATE_DMG=1 \
  CREATE_ZIP=1 \
  APP_VERSION="$APP_VERSION" \
  SIGN_IDENTITY="$SIGN_IDENTITY" \
  NOTARIZE="$NOTARIZE" \
  NOTARY_PROFILE="$NOTARY_PROFILE" \
  scripts/package-macos.sh

(cd "$ROOT/dist" && shasum -a 256 -c SHA256SUMS.txt)

DMG_PATH="dist/HEY-Desktop-${APP_VERSION}-macos-${ARCH}.dmg"
ZIP_PATH="dist/HEY-Desktop-${APP_VERSION}-macos-${ARCH}.zip"
SUMS_PATH="dist/SHA256SUMS.txt"
APPCAST_PATH="dist/appcast.xml"
rm -f "$APPCAST_PATH"

if [[ "$SIGN_IDENTITY" != "-" || "$REQUIRE_APPCAST" == "1" ]]; then
  SIGN_UPDATE="$ROOT/target/sparkle-${SPARKLE_VERSION}/extracted/bin/sign_update"
  if [[ ! -x "$SIGN_UPDATE" ]]; then
    echo "Sparkle sign_update is missing at $SIGN_UPDATE." >&2
    exit 1
  fi

  echo "Signing update archive with Sparkle EdDSA key account '$SPARKLE_ACCOUNT'..."
  ED_SIG="$("$SIGN_UPDATE" --account "$SPARKLE_ACCOUNT" -p "$ZIP_PATH" | tr -d '[:space:]')"
  if [[ -z "$ED_SIG" ]]; then
    echo "Sparkle did not return an EdDSA signature for $ZIP_PATH." >&2
    exit 1
  fi
  "$SIGN_UPDATE" --account "$SPARKLE_ACCOUNT" --verify "$ZIP_PATH" "$ED_SIG" >/dev/null

  python3 scripts/generate-appcast.py \
    --version "$APP_VERSION" \
    --zip "$ZIP_PATH" \
    --url "https://github.com/dantemoon1/hey-desktop/releases/download/${TAG}/HEY-Desktop-${APP_VERSION}-macos-${ARCH}.zip" \
    --signature "$ED_SIG" \
    --min-system-version "13.0" \
    --release-notes-url "https://github.com/dantemoon1/hey-desktop/releases/tag/${TAG}" \
    --output "$APPCAST_PATH"
fi

RELEASE_ASSETS=("$DMG_PATH" "$ZIP_PATH" "$SUMS_PATH")
if [[ -f "$APPCAST_PATH" ]]; then
  RELEASE_ASSETS+=("$APPCAST_PATH")
fi

if [[ "$DRY_RUN" == "1" ]]; then
  echo "Dry run complete. GitHub release command not run:"
  printf 'gh release create %q' "$TAG"
  printf ' %q' "${RELEASE_ASSETS[@]}"
  printf ' %s %s %s\n' "--draft" "--generate-notes" "--title \"HEY Desktop $TAG\""
  exit 0
fi

if ! command -v gh >/dev/null 2>&1; then
  echo "GitHub CLI (gh) is required to publish a release." >&2
  exit 1
fi
if ! gh auth status >/dev/null 2>&1; then
  echo "GitHub CLI is not authenticated. Run \`gh auth login\` first." >&2
  exit 1
fi

gh release create "$TAG" "${RELEASE_ASSETS[@]}" \
  --draft \
  --generate-notes \
  --title "HEY Desktop $TAG"
