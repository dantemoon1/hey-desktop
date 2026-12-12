#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
PROFILE="${PROFILE:-debug}"
APP="$ROOT/dist/HEY Desktop.app"
CONTENTS="$APP/Contents"
MACOS="$CONTENTS/MacOS"
RESOURCES="$CONTENTS/Resources"
FRAMEWORKS="$CONTENTS/Frameworks"

HEY_CLI_VERSION="1.7.0"
HEY_CLI_TAG="v$HEY_CLI_VERSION"
HEY_CLI_RELEASE_URL="https://github.com/basecamp/hey-cli/releases/tag/$HEY_CLI_TAG"
HEY_CLI_DOWNLOAD_BASE="https://github.com/basecamp/hey-cli/releases/download/$HEY_CLI_TAG"
HEY_CLI_CACHE="$ROOT/target/hey-cli-$HEY_CLI_VERSION"
REQUIRE_PINNED_CLI="${REQUIRE_PINNED_CLI:-0}"
SIGN_IDENTITY="${SIGN_IDENTITY:--}"
NOTARIZE="${NOTARIZE:-0}"
NOTARY_PROFILE="${NOTARY_PROFILE:-}"
CREATE_ZIP="${CREATE_ZIP:-0}"
CREATE_DMG="${CREATE_DMG:-0}"
APP_VERSION="${APP_VERSION:-$(sed -n 's/^version = "\(.*\)"/\1/p' "$ROOT/Cargo.toml" | head -n 1)}"

SPARKLE_VERSION="2.10.1"
SPARKLE_SHA256="1a856d2a9edb8e628de88121d7be04cf0e2167f8641650b78fca00b14244cf27"
SPARKLE_URL="https://github.com/sparkle-project/Sparkle/releases/download/${SPARKLE_VERSION}/Sparkle-${SPARKLE_VERSION}.tar.xz"
SPARKLE_CACHE="$ROOT/target/sparkle-${SPARKLE_VERSION}"
SPARKLE_FEED_URL="${SPARKLE_FEED_URL:-https://github.com/dantemoon1/hey-desktop/releases/latest/download/appcast.xml}"
SPARKLE_PUBLIC_ED_KEY="${SPARKLE_PUBLIC_ED_KEY:-5HS/BJZmAzfLpoNOkaXoT85t+cYROLIIGA/g24t9n/Y=}"

case "$(uname -m)" in
  arm64 | aarch64) HEY_CLI_ARCH="arm64" ;;
  x86_64 | amd64) HEY_CLI_ARCH="amd64" ;;
  *)
    echo "Unsupported macOS architecture: $(uname -m)" >&2
    exit 1
    ;;
esac

if [[ -z "$APP_VERSION" ]]; then
  echo "Could not determine the application version from Cargo.toml." >&2
  exit 1
fi

if [[ "$REQUIRE_PINNED_CLI" == "1" && -n "${HEY_CLI_PATH:-}" ]]; then
  echo "REQUIRE_PINNED_CLI=1 rejects HEY_CLI_PATH; use the pinned HEY CLI $HEY_CLI_VERSION." >&2
  exit 1
fi

if [[ "$NOTARIZE" == "1" ]]; then
  if [[ "$SIGN_IDENTITY" == "-" ]]; then
    echo "NOTARIZE=1 requires SIGN_IDENTITY to name a Developer ID Application identity." >&2
    exit 1
  fi
  if [[ -z "$NOTARY_PROFILE" ]]; then
    missing=()
    for name in APPLE_ID APPLE_TEAM_ID APPLE_APP_SPECIFIC_PASSWORD; do
      if [[ -z "${!name:-}" ]]; then
        missing+=("$name")
      fi
    done
    if (( ${#missing[@]} > 0 )); then
      echo "NOTARIZE=1 requires NOTARY_PROFILE or these environment variables: ${missing[*]}" >&2
      exit 1
    fi
  fi
fi

notarize_artifact() {
  local artifact="$1"
  local staple_target="${2:-$1}"

  echo "Submitting $artifact for notarization..."
  if [[ -n "$NOTARY_PROFILE" ]]; then
    xcrun notarytool submit "$artifact" \
      --keychain-profile "$NOTARY_PROFILE" \
      --wait
  else
    xcrun notarytool submit "$artifact" \
      --apple-id "$APPLE_ID" \
      --team-id "$APPLE_TEAM_ID" \
      --password "$APPLE_APP_SPECIFIC_PASSWORD" \
      --wait
  fi

  xcrun stapler staple "$staple_target"
  xcrun stapler validate "$staple_target"
}

if [[ "$PROFILE" == "release" ]]; then
  cargo build --release --manifest-path "$ROOT/Cargo.toml"
  BIN="$ROOT/target/release/hey-desktop"
else
  cargo build --manifest-path "$ROOT/Cargo.toml"
  BIN="$ROOT/target/debug/hey-desktop"
fi

# Resolves the official macOS asset for this host and verifies it against the
# checksums published on the HEY CLI release page:
# $HEY_CLI_RELEASE_URL
resolve_pinned_cli() {
  HEY_CLI_ASSET="hey_${HEY_CLI_VERSION}_darwin_${HEY_CLI_ARCH}.tar.gz"

  mkdir -p "$HEY_CLI_CACHE"
  local checksums="$HEY_CLI_CACHE/checksums.txt"
  echo "Fetching HEY CLI $HEY_CLI_VERSION checksums..."
  curl -fsSL "$HEY_CLI_DOWNLOAD_BASE/checksums.txt" -o "$checksums.tmp"
  mv "$checksums.tmp" "$checksums"

  local expected
  expected="$(awk -v asset="$HEY_CLI_ASSET" '$2 == asset { print $1 }' "$checksums")"
  if [[ -z "$expected" ]]; then
    echo "Could not find $HEY_CLI_ASSET in the official HEY CLI checksums." >&2
    exit 1
  fi
  if [[ ! "$expected" =~ ^[0-9a-f]{64}$ ]]; then
    echo "Invalid SHA-256 for $HEY_CLI_ASSET in the official checksums." >&2
    exit 1
  fi

  local archive="$HEY_CLI_CACHE/$HEY_CLI_ASSET"
  if [[ -f "$archive" ]] && ! echo "$expected  $archive" | shasum -a 256 -c - >/dev/null 2>&1; then
    rm -f "$archive"
  fi
  if [[ ! -f "$archive" ]]; then
    echo "Downloading $HEY_CLI_ASSET..."
    curl -fsSL "$HEY_CLI_DOWNLOAD_BASE/$HEY_CLI_ASSET" -o "$archive.tmp"
    mv "$archive.tmp" "$archive"
  fi
  echo "Verifying $HEY_CLI_ASSET..."
  echo "$expected  $archive" | shasum -a 256 -c -

  local extract_dir="$HEY_CLI_CACHE/extracted-$HEY_CLI_ARCH"
  rm -rf "$extract_dir"
  mkdir -p "$extract_dir"
  tar -xzf "$archive" -C "$extract_dir"
  if [[ ! -x "$extract_dir/hey" ]]; then
    echo "The official $HEY_CLI_ASSET did not contain an executable hey binary." >&2
    exit 1
  fi
  HEY_BIN="$extract_dir/hey"
}

resolve_sparkle() {
  mkdir -p "$SPARKLE_CACHE"
  local asset="Sparkle-${SPARKLE_VERSION}.tar.xz"
  local archive="$SPARKLE_CACHE/$asset"

  if [[ -f "$archive" ]] && ! echo "$SPARKLE_SHA256  $archive" | shasum -a 256 -c - >/dev/null 2>&1; then
    rm -f "$archive"
  fi
  if [[ ! -f "$archive" ]]; then
    echo "Downloading $asset..."
    curl -fsSL "$SPARKLE_URL" -o "$archive.tmp"
    mv "$archive.tmp" "$archive"
  fi
  echo "Verifying $asset..."
  echo "$SPARKLE_SHA256  $archive" | shasum -a 256 -c -

  local extract_dir="$SPARKLE_CACHE/extracted"
  rm -rf "$extract_dir"
  mkdir -p "$extract_dir"
  tar -xJf "$archive" -C "$extract_dir"
  if [[ ! -d "$extract_dir/Sparkle.framework/Versions/B" ]]; then
    echo "The verified Sparkle archive did not contain Sparkle.framework." >&2
    exit 1
  fi
  SPARKLE_FRAMEWORK="$extract_dir/Sparkle.framework"
}

# HEY_CLI_PATH is a development convenience only. Production builds always use
# the pinned official release.
if [[ -n "${HEY_CLI_PATH:-}" ]]; then
  HEY_BIN="$HEY_CLI_PATH"
  if [[ ! -x "$HEY_BIN" ]]; then
    echo "HEY_CLI_PATH is not an executable: $HEY_BIN" >&2
    exit 1
  fi
else
  resolve_pinned_cli
fi

resolve_sparkle

rm -rf "$APP"
mkdir -p "$MACOS" "$RESOURCES" "$FRAMEWORKS"

cp "$BIN" "$MACOS/hey-desktop"
cp "$HEY_BIN" "$RESOURCES/hey"
ditto "$SPARKLE_FRAMEWORK" "$FRAMEWORKS/Sparkle.framework"
cp "$ROOT/third-party/hey-cli-LICENSE.md" "$RESOURCES/hey-cli-LICENSE.md"
cp "$ROOT/third-party/rune-LICENSE" "$RESOURCES/rune-LICENSE"
cp "$ROOT/third-party/sparkle-LICENSE" "$RESOURCES/sparkle-LICENSE"
cp "$ROOT/third-party/THIRD-PARTY-NOTICES.md" "$RESOURCES/THIRD-PARTY-NOTICES.md"

build_app_icon() {
  local icon_bundle="$ROOT/assets/AppIcon.icon"
  if xcrun --find actool >/dev/null 2>&1 && [[ -d "$icon_bundle" ]]; then
    xcrun actool \
      --compile "$RESOURCES" \
      --platform macosx \
      --minimum-deployment-target 13.0 \
      --app-icon AppIcon \
      --output-partial-info-plist "$ROOT/target/icon-info.plist" \
      "$icon_bundle" >/dev/null
    return
  fi

  local dark_src="$ROOT/assets/icon-dark.png"
  if [[ ! -f "$dark_src" ]]; then
    return
  fi

  local iconset="$ROOT/target/AppIcon.iconset"
  rm -rf "$iconset"
  mkdir -p "$iconset"

  sips -z 16 16     "$dark_src" --out "$iconset/icon_16x16.png" >/dev/null
  sips -z 32 32     "$dark_src" --out "$iconset/icon_16x16@2x.png" >/dev/null
  sips -z 32 32     "$dark_src" --out "$iconset/icon_32x32.png" >/dev/null
  sips -z 64 64     "$dark_src" --out "$iconset/icon_32x32@2x.png" >/dev/null
  sips -z 128 128   "$dark_src" --out "$iconset/icon_128x128.png" >/dev/null
  sips -z 256 256   "$dark_src" --out "$iconset/icon_128x128@2x.png" >/dev/null
  sips -z 256 256   "$dark_src" --out "$iconset/icon_256x256.png" >/dev/null
  sips -z 512 512   "$dark_src" --out "$iconset/icon_256x256@2x.png" >/dev/null
  sips -z 512 512   "$dark_src" --out "$iconset/icon_512x512.png" >/dev/null
  sips -z 1024 1024 "$dark_src" --out "$iconset/icon_512x512@2x.png" >/dev/null
  iconutil -c icns "$iconset" -o "$RESOURCES/AppIcon.icns"
}

build_app_icon

cat > "$CONTENTS/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key>
  <string>en</string>
  <key>CFBundleExecutable</key>
  <string>hey-desktop</string>
  <key>CFBundleIconFile</key>
  <string>AppIcon</string>
  <key>CFBundleIconName</key>
  <string>AppIcon</string>
  <key>CFBundleIdentifier</key>
  <string>dev.hey-desktop</string>
  <key>CFBundleInfoDictionaryVersion</key>
  <string>6.0</string>
  <key>CFBundleName</key>
  <string>HEY Desktop</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleShortVersionString</key>
  <string>0.1.0</string>
  <key>CFBundleVersion</key>
  <string>1</string>
  <key>LSMinimumSystemVersion</key>
  <string>13.0</string>
  <key>NSHighResolutionCapable</key>
  <true/>
  <key>SUEnableAutomaticChecks</key>
  <true/>
  <key>SUFeedURL</key>
  <string></string>
  <key>SUPublicEDKey</key>
  <string></string>
  <key>SUScheduledCheckInterval</key>
  <integer>86400</integer>
</dict>
</plist>
PLIST

/usr/libexec/PlistBuddy -c "Set :CFBundleShortVersionString $APP_VERSION" "$CONTENTS/Info.plist"
/usr/libexec/PlistBuddy -c "Set :CFBundleVersion $APP_VERSION" "$CONTENTS/Info.plist"
/usr/libexec/PlistBuddy -c "Set :SUFeedURL $SPARKLE_FEED_URL" "$CONTENTS/Info.plist"
/usr/libexec/PlistBuddy -c "Set :SUPublicEDKey $SPARKLE_PUBLIC_ED_KEY" "$CONTENTS/Info.plist"
plutil -lint "$CONTENTS/Info.plist"

# The background agent is the app's own executable run with --agent. The system
# starts it at login from this property list once the app registers it
# (SMAppService), and lists it under the app's name in Login Items.
LAUNCH_AGENTS="$CONTENTS/Library/LaunchAgents"
mkdir -p "$LAUNCH_AGENTS"
cat > "$LAUNCH_AGENTS/dev.hey-desktop.agent.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>dev.hey-desktop.agent</string>
  <key>BundleProgram</key>
  <string>Contents/MacOS/hey-desktop</string>
  <key>ProgramArguments</key>
  <array>
    <string>hey-desktop</string>
    <string>--agent</string>
  </array>
  <key>AssociatedBundleIdentifiers</key>
  <string>dev.hey-desktop</string>
  <key>RunAtLoad</key>
  <true/>
  <key>KeepAlive</key>
  <dict>
    <key>SuccessfulExit</key>
    <false/>
  </dict>
</dict>
</plist>
PLIST
plutil -lint "$LAUNCH_AGENTS/dev.hey-desktop.agent.plist"

# Sign the embedded CLI and the app executable explicitly, then the bundle.
# Developer ID builds use the Hardened Runtime and a secure timestamp;
# local ad-hoc builds stay self-signed and need neither.
CODESIGN_ARGS=(--force --sign "$SIGN_IDENTITY")
if [[ "$SIGN_IDENTITY" != "-" ]]; then
  CODESIGN_ARGS+=(--options runtime --timestamp)
fi
codesign "${CODESIGN_ARGS[@]}" "$FRAMEWORKS/Sparkle.framework/Versions/B/XPCServices/Downloader.xpc"
codesign "${CODESIGN_ARGS[@]}" "$FRAMEWORKS/Sparkle.framework/Versions/B/XPCServices/Installer.xpc"
codesign "${CODESIGN_ARGS[@]}" "$FRAMEWORKS/Sparkle.framework/Versions/B/Autoupdate"
codesign "${CODESIGN_ARGS[@]}" "$FRAMEWORKS/Sparkle.framework/Versions/B/Updater.app"
codesign "${CODESIGN_ARGS[@]}" "$FRAMEWORKS/Sparkle.framework"
codesign "${CODESIGN_ARGS[@]}" "$RESOURCES/hey"
codesign "${CODESIGN_ARGS[@]}" "$MACOS/hey-desktop"
codesign "${CODESIGN_ARGS[@]}" "$APP"

codesign --verify --strict --verbose=2 "$FRAMEWORKS/Sparkle.framework"
codesign --verify --strict --verbose=2 "$RESOURCES/hey"
codesign --verify --strict --verbose=2 "$MACOS/hey-desktop"
codesign --verify --deep --strict --verbose=2 "$APP"

if [[ "$NOTARIZE" == "1" ]]; then
  NOTARIZE_ZIP="$ROOT/target/HEY-Desktop-notarize.zip"
  rm -f "$NOTARIZE_ZIP"
  ditto -c -k --keepParent "$APP" "$NOTARIZE_ZIP"

  notarize_artifact "$NOTARIZE_ZIP" "$APP"
  spctl --assess --type execute --verbose=4 "$APP"
  codesign --verify --strict --verbose=2 "$APP"
fi


ZIP_PATH="$ROOT/dist/HEY-Desktop-${APP_VERSION}-macos-${HEY_CLI_ARCH}.zip"
DMG_PATH="$ROOT/dist/HEY-Desktop-${APP_VERSION}-macos-${HEY_CLI_ARCH}.dmg"
CHECKSUM_TARGETS=()

if [[ "$CREATE_ZIP" == "1" ]]; then
  rm -f "$ZIP_PATH"
  echo "Creating $ZIP_PATH..."
  ditto -c -k --keepParent "$APP" "$ZIP_PATH"
  CHECKSUM_TARGETS+=("$(basename "$ZIP_PATH")")
fi

if [[ "$CREATE_DMG" == "1" ]]; then
  DMG_STAGE="$ROOT/target/dmg-stage"
  DMG_MOUNT=""
  DMG_RW="$ROOT/target/HEY-Desktop-${APP_VERSION}-macos-${HEY_CLI_ARCH}-rw.dmg"
  rm -rf "$DMG_STAGE"
  rm -f "$DMG_RW" "$DMG_PATH"
  mkdir -p "$DMG_STAGE/.background"
  cp -R "$APP" "$DMG_STAGE/HEY Desktop.app"
  ln -s /Applications "$DMG_STAGE/Applications"
  cp "$ROOT/assets/dmg-background.png" "$DMG_STAGE/.background/background.png"

  echo "Creating $DMG_PATH..."
  (
    trap 'if [[ -n "$DMG_MOUNT" ]]; then hdiutil detach "$DMG_MOUNT" -quiet >/dev/null 2>&1 || true; fi; rm -rf "$DMG_STAGE"; rm -f "$DMG_RW"' EXIT

    hdiutil create -volname "HEY Desktop" -srcfolder "$DMG_STAGE" -ov -format UDRW "$DMG_RW" >/dev/null
    ATTACH_OUTPUT="$(hdiutil attach -readwrite -noverify -noautoopen "$DMG_RW")"
    DMG_MOUNT="$(printf '%s\n' "$ATTACH_OUTPUT" | awk '/\/Volumes\// { print substr($0, index($0, "/Volumes/")); exit }')"
    if [[ -z "$DMG_MOUNT" ]]; then
      echo "Could not determine the DMG mount point." >&2
      exit 1
    fi

    osascript >/dev/null 2>&1 <<'APPLESCRIPT' || true
tell application "Finder"
  repeat 20 times
    try
      tell disk "HEY Desktop" to open
      exit repeat
    on error
      delay 0.5
    end try
  end repeat
  tell disk "HEY Desktop"
    open
    delay 0.5
    set current view of container window to icon view
    set toolbar visible of container window to false
    set statusbar visible of container window to false
    set the bounds of container window to {200, 120, 800, 528}
    set viewOptions to the icon view options of container window
    set arrangement of viewOptions to not arranged
    set icon size of viewOptions to 104
    set text size of viewOptions to 12
    set background picture of viewOptions to file ".background:background.png"
    set position of item "HEY Desktop.app" of container window to {170, 200}
    set position of item "Applications" of container window to {430, 200}
    close
    open
    update without registering applications
    delay 1
    set the bounds of container window to {200, 120, 800, 528}
    close
  end tell
end tell
APPLESCRIPT

    sync
    if ! hdiutil detach "$DMG_MOUNT" -quiet; then
      sleep 1
      hdiutil detach "$DMG_MOUNT" -quiet || hdiutil detach "$DMG_MOUNT" -force -quiet
    fi
    hdiutil convert "$DMG_RW" -format UDZO -imagekey zlib-level=9 -o "$DMG_PATH" >/dev/null
    hdiutil verify "$DMG_PATH" >/dev/null
  )

  if [[ "$SIGN_IDENTITY" != "-" ]]; then
    codesign --force --sign "$SIGN_IDENTITY" --timestamp "$DMG_PATH"
    codesign --verify --strict --verbose=2 "$DMG_PATH"
  fi

  if [[ "$NOTARIZE" == "1" ]]; then
    notarize_artifact "$DMG_PATH"
  fi

  CHECKSUM_TARGETS+=("$(basename "$DMG_PATH")")
fi

if (( ${#CHECKSUM_TARGETS[@]} > 0 )); then
  (cd "$ROOT/dist" && shasum -a 256 "${CHECKSUM_TARGETS[@]}" > SHA256SUMS.txt)
fi

echo "Packaged $APP"
