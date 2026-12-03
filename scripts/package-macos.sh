#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
PROFILE="${PROFILE:-debug}"
APP="$ROOT/dist/HEY Desktop.app"
CONTENTS="$APP/Contents"
MACOS="$CONTENTS/MacOS"
RESOURCES="$CONTENTS/Resources"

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

rm -rf "$APP"
mkdir -p "$MACOS" "$RESOURCES"

cp "$BIN" "$MACOS/hey-desktop"
cp "$HEY_BIN" "$RESOURCES/hey"
cp "$ROOT/third-party/hey-cli-LICENSE.md" "$RESOURCES/hey-cli-LICENSE.md"
cp "$ROOT/third-party/rune-LICENSE" "$RESOURCES/rune-LICENSE"
cp "$ROOT/third-party/THIRD-PARTY-NOTICES.md" "$RESOURCES/THIRD-PARTY-NOTICES.md"

build_app_icon() {
  local light_src="$ROOT/assets/icon-light.png"
  local dark_src="$ROOT/assets/icon-dark.png"
  if [[ ! -f "$light_src" || ! -f "$dark_src" ]]; then
    return
  fi

  local work="$ROOT/target/AppIcon.xcassets"
  local set="$work/AppIcon.appiconset"
  rm -rf "$work"
  mkdir -p "$set"

  local sizes=(16 32 64 128 256 512 1024)
  for sz in "${sizes[@]}"; do
    sips -z "$sz" "$sz" "$light_src" --out "$set/light_${sz}.png" >/dev/null
    sips -z "$sz" "$sz" "$dark_src" --out "$set/dark_${sz}.png" >/dev/null
  done

  cat > "$set/Contents.json" <<'JSON'
{
  "images": [
    {"filename": "light_16.png",   "idiom": "mac", "scale": "1x", "size": "16x16"},
    {"filename": "dark_16.png",    "idiom": "mac", "scale": "1x", "size": "16x16", "appearances": [{"appearance": "luminosity", "value": "dark"}]},
    {"filename": "light_32.png",   "idiom": "mac", "scale": "2x", "size": "16x16"},
    {"filename": "dark_32.png",    "idiom": "mac", "scale": "2x", "size": "16x16", "appearances": [{"appearance": "luminosity", "value": "dark"}]},
    {"filename": "light_32.png",   "idiom": "mac", "scale": "1x", "size": "32x32"},
    {"filename": "dark_32.png",    "idiom": "mac", "scale": "1x", "size": "32x32", "appearances": [{"appearance": "luminosity", "value": "dark"}]},
    {"filename": "light_64.png",   "idiom": "mac", "scale": "2x", "size": "32x32"},
    {"filename": "dark_64.png",    "idiom": "mac", "scale": "2x", "size": "32x32", "appearances": [{"appearance": "luminosity", "value": "dark"}]},
    {"filename": "light_128.png",  "idiom": "mac", "scale": "1x", "size": "128x128"},
    {"filename": "dark_128.png",   "idiom": "mac", "scale": "1x", "size": "128x128", "appearances": [{"appearance": "luminosity", "value": "dark"}]},
    {"filename": "light_256.png",  "idiom": "mac", "scale": "2x", "size": "128x128"},
    {"filename": "dark_256.png",   "idiom": "mac", "scale": "2x", "size": "128x128", "appearances": [{"appearance": "luminosity", "value": "dark"}]},
    {"filename": "light_256.png",  "idiom": "mac", "scale": "1x", "size": "256x256"},
    {"filename": "dark_256.png",   "idiom": "mac", "scale": "1x", "size": "256x256", "appearances": [{"appearance": "luminosity", "value": "dark"}]},
    {"filename": "light_512.png",  "idiom": "mac", "scale": "2x", "size": "256x256"},
    {"filename": "dark_512.png",   "idiom": "mac", "scale": "2x", "size": "256x256", "appearances": [{"appearance": "luminosity", "value": "dark"}]},
    {"filename": "light_512.png",  "idiom": "mac", "scale": "1x", "size": "512x512"},
    {"filename": "dark_512.png",   "idiom": "mac", "scale": "1x", "size": "512x512", "appearances": [{"appearance": "luminosity", "value": "dark"}]},
    {"filename": "light_1024.png", "idiom": "mac", "scale": "2x", "size": "512x512"},
    {"filename": "dark_1024.png",  "idiom": "mac", "scale": "2x", "size": "512x512", "appearances": [{"appearance": "luminosity", "value": "dark"}]}
  ],
  "info": {"author": "xcode", "version": 1}
}
JSON

  cat > "$work/Contents.json" <<'JSON'
{"info": {"author": "xcode", "version": 1}}
JSON

  if xcrun --find actool >/dev/null 2>&1; then
    xcrun actool \
      --compile "$RESOURCES" \
      --platform macosx \
      --minimum-deployment-target 13.0 \
      --app-icon AppIcon \
      --output-partial-info-plist "$ROOT/target/icon-info.plist" \
      "$work" >/dev/null
  else
    local iconset="$ROOT/target/AppIcon.iconset"
    rm -rf "$iconset"
    mkdir -p "$iconset"
    cp "$set/light_16.png"   "$iconset/icon_16x16.png"
    cp "$set/light_32.png"   "$iconset/icon_16x16@2x.png"
    cp "$set/light_32.png"   "$iconset/icon_32x32.png"
    cp "$set/light_64.png"   "$iconset/icon_32x32@2x.png"
    cp "$set/light_128.png"  "$iconset/icon_128x128.png"
    cp "$set/light_256.png"  "$iconset/icon_128x128@2x.png"
    cp "$set/light_256.png"  "$iconset/icon_256x256.png"
    cp "$set/light_512.png"  "$iconset/icon_256x256@2x.png"
    cp "$set/light_512.png"  "$iconset/icon_512x512.png"
    cp "$set/light_1024.png" "$iconset/icon_512x512@2x.png"
    iconutil -c icns "$iconset" -o "$RESOURCES/AppIcon.icns"
  fi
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
</dict>
</plist>
PLIST

/usr/libexec/PlistBuddy -c "Set :CFBundleShortVersionString $APP_VERSION" "$CONTENTS/Info.plist"
plutil -lint "$CONTENTS/Info.plist"

# Sign the embedded CLI and the app executable explicitly, then the bundle.
# Developer ID builds use the Hardened Runtime and a secure timestamp;
# local ad-hoc builds stay self-signed and need neither.
CODESIGN_ARGS=(--force --sign "$SIGN_IDENTITY")
if [[ "$SIGN_IDENTITY" != "-" ]]; then
  CODESIGN_ARGS+=(--options runtime --timestamp)
fi
codesign "${CODESIGN_ARGS[@]}" "$RESOURCES/hey"
codesign "${CODESIGN_ARGS[@]}" "$MACOS/hey-desktop"
codesign "${CODESIGN_ARGS[@]}" "$APP"

codesign --verify --strict --verbose=2 "$RESOURCES/hey"
codesign --verify --strict --verbose=2 "$MACOS/hey-desktop"
codesign --verify --strict --verbose=2 "$APP"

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
  rm -rf "$DMG_STAGE"
  mkdir -p "$DMG_STAGE"
  cp -R "$APP" "$DMG_STAGE/HEY Desktop.app"
  ln -s /Applications "$DMG_STAGE/Applications"

  rm -f "$DMG_PATH"
  echo "Creating $DMG_PATH..."
  hdiutil create -volname "HEY Desktop" -srcfolder "$DMG_STAGE" -ov -format UDZO "$DMG_PATH"
  rm -rf "$DMG_STAGE"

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
