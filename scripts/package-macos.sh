#!/usr/bin/env bash
# Build Pomo.app and a distributable DMG for macOS.
#
#   scripts/package-macos.sh             # native arch
#   scripts/package-macos.sh --universal # arm64 + x86_64 (needs both rustup targets)
#
# Output: dist/Pomo-<version>-macos-<arch>.dmg
# Environment:
#   VERSION  override the version (defaults to the one in Cargo.toml)
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/.."

UNIVERSAL=0
for arg in "$@"; do
  case "$arg" in
    --universal) UNIVERSAL=1 ;;
    -h|--help) sed -n '2,9p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) echo "unknown argument: $arg" >&2; exit 2 ;;
  esac
done

VERSION="${VERSION:-$(sed -n 's/^version *= *"\(.*\)"/\1/p' Cargo.toml | head -n 1)}"
if [ -z "$VERSION" ]; then
  echo "error: could not read version from Cargo.toml" >&2
  exit 1
fi

BUNDLE_ID="com.kimolalekan.pomo"
APP_NAME="Pomo"
EXECUTABLE="pomo"
DIST="dist"
APP="$DIST/$APP_NAME.app"
STAGE="$DIST/dmg-stage"
BUILD="$DIST/.build"

rm -rf "$APP" "$STAGE" "$BUILD"
mkdir -p "$DIST" "$BUILD"

# --- Compile -----------------------------------------------------------------
if [ "$UNIVERSAL" -eq 1 ]; then
  echo "==> Building universal binary"
  rustup target add aarch64-apple-darwin x86_64-apple-darwin >/dev/null 2>&1 || true
  for target in aarch64-apple-darwin x86_64-apple-darwin; do
    cargo build --release --locked --target "$target"
  done
  lipo -create -output "$BUILD/$EXECUTABLE" \
    "target/aarch64-apple-darwin/release/$EXECUTABLE" \
    "target/x86_64-apple-darwin/release/$EXECUTABLE"
  ARCH_TAG="universal"
else
  echo "==> Building native binary"
  cargo build --release --locked
  cp "target/release/$EXECUTABLE" "$BUILD/$EXECUTABLE"
  ARCH_TAG="$(uname -m)"
fi

# --- Icon --------------------------------------------------------------------
ICON_SRC="$BUILD/AppIcon.icns"
if [ -x /usr/bin/python3 ] || command -v python3 >/dev/null 2>&1; then
  ICONSET="$BUILD/AppIcon.iconset"
  rm -rf "$ICONSET"
  mkdir -p "$ICONSET"
  for spec in "16 16x16" "32 16x16@2x" "32 32x32" "64 32x32@2x" \
              "128 128x128" "256 128x128@2x" "256 256x256" \
              "512 256x256@2x" "512 512x512" "1024 512x512@2x"; do
    set -- $spec
    python3 scripts/make-icon.py "$1" "$ICONSET/icon_$2.png"
  done
  iconutil -c icns "$ICONSET" -o "$ICON_SRC"
fi

# --- Bundle ------------------------------------------------------------------
echo "==> Assembling $APP_NAME.app"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$BUILD/$EXECUTABLE" "$APP/Contents/MacOS/$EXECUTABLE"
chmod +x "$APP/Contents/MacOS/$EXECUTABLE"
printf 'APPL????' > "$APP/Contents/PkgInfo"

if [ -f "$ICON_SRC" ]; then
  cp "$ICON_SRC" "$APP/Contents/Resources/AppIcon.icns"
  ICON_ENTRY="
	<key>CFBundleIconFile</key>
	<string>AppIcon</string>"
else
  ICON_ENTRY=""
fi

cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>CFBundleDevelopmentRegion</key>
	<string>en</string>
	<key>CFBundleDisplayName</key>
	<string>$APP_NAME</string>
	<key>CFBundleExecutable</key>
	<string>$EXECUTABLE</string>
	<key>CFBundleIdentifier</key>
	<string>$BUNDLE_ID</string>$ICON_ENTRY
	<key>CFBundleInfoDictionaryVersion</key>
	<string>6.0</string>
	<key>CFBundleName</key>
	<string>$APP_NAME</string>
	<key>CFBundlePackageType</key>
	<string>APPL</string>
	<key>CFBundleShortVersionString</key>
	<string>$VERSION</string>
	<key>CFBundleVersion</key>
	<string>$VERSION</string>
	<key>LSMinimumSystemVersion</key>
	<string>12.0</string>
	<key>LSUIElement</key>
	<true/>
	<key>NSHighResolutionCapable</key>
	<true/>
	<key>NSPrincipalClass</key>
	<string>NSApplication</string>
</dict>
</plist>
PLIST

plutil -lint "$APP/Contents/Info.plist" >/dev/null

# Ad-hoc signature: enough for local use; replace with a Developer ID identity
# and notarization for a fully Gatekeeper-friendly download.
codesign --force --deep --sign - "$APP" >/dev/null 2>&1 || true

# --- DMG ---------------------------------------------------------------------
DMG="$DIST/$APP_NAME-$VERSION-macos-$ARCH_TAG.dmg"
rm -f "$DMG"

echo "==> Creating $DMG"
if command -v create-dmg >/dev/null 2>&1; then
  set +e
  create-dmg \
    --overwrite \
    --volname "$APP_NAME" \
    --window-size 540 380 \
    --icon-size 128 \
    --icon "$APP_NAME.app" 150 180 \
    --app-drop-link 390 180 \
    --hide-extension "$APP_NAME.app" \
    "$DMG" "$APP"
  create_status=$?
  set -e
  # create-dmg exits 2 when it cannot code-sign the disk image; the DMG is
  # still usable, so only fail when no image was produced.
  if [ ! -f "$DMG" ]; then
    echo "error: create-dmg failed (exit $create_status)" >&2
    exit "$create_status"
  fi
else
  echo "    create-dmg not found, falling back to hdiutil"
  mkdir -p "$STAGE"
  cp -R "$APP" "$STAGE/"
  ln -s /Applications "$STAGE/Applications"
  hdiutil create -quiet -volname "$APP_NAME" -srcfolder "$STAGE" \
    -ov -format UDZO "$DMG"
  rm -rf "$STAGE"
fi

echo
echo "Built:"
echo "  $APP"
echo "  $DMG"
echo
shasum -a 256 "$DMG"
