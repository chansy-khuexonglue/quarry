#!/usr/bin/env bash
# Builds Quarry.app and a drag-to-install DMG into ./dist.
#
#   scripts/build-macos.sh            # native architecture
#   UNIVERSAL=1 scripts/build-macos.sh  # arm64 + x86_64 (needs both Rust targets)
#   SIGN_ID="Developer ID Application: …" scripts/build-macos.sh  # real signing
#
# Without SIGN_ID the app is ad-hoc signed: it runs on this Mac, but other
# Macs will show a Gatekeeper warning until it is signed and notarized.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

APP_NAME="Quarry"
BIN_NAME="quarry"
BUNDLE_ID="${BUNDLE_ID:-dev.quarry.app}"
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
DIST="$ROOT/dist"
APP="$DIST/$APP_NAME.app"
ICON_SRC="$ROOT/assets/icon/quarry-1024.png"
ICNS="$ROOT/assets/icon/$APP_NAME.icns"

step() { printf '\n\033[1;35m▸ %s\033[0m\n' "$*"; }

# ---------------------------------------------------------------- binary
step "Building $APP_NAME $VERSION (release)"
if [[ "${UNIVERSAL:-0}" == "1" ]]; then
  for target in aarch64-apple-darwin x86_64-apple-darwin; do
    cargo build --release -p quarry-app --target "$target"
  done
  mkdir -p target/universal
  lipo -create -output "target/universal/$BIN_NAME" \
    "target/aarch64-apple-darwin/release/$BIN_NAME" \
    "target/x86_64-apple-darwin/release/$BIN_NAME"
  BIN="target/universal/$BIN_NAME"
  ARCH="universal"
else
  cargo build --release -p quarry-app
  BIN="target/release/$BIN_NAME"
  ARCH="$(uname -m)"
fi

# ---------------------------------------------------------------- icon
step "Generating $APP_NAME.icns"
ICONSET="$(mktemp -d)/$APP_NAME.iconset"
mkdir -p "$ICONSET"
for size in 16 32 128 256 512; do
  sips -z $size $size "$ICON_SRC" --out "$ICONSET/icon_${size}x${size}.png" >/dev/null
  sips -z $((size * 2)) $((size * 2)) "$ICON_SRC" --out "$ICONSET/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$ICONSET" -o "$ICNS"

# ---------------------------------------------------------------- bundle
step "Assembling $APP_NAME.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$BIN" "$APP/Contents/MacOS/$BIN_NAME"
cp "$ICNS" "$APP/Contents/Resources/$APP_NAME.icns"
cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key>                 <string>$APP_NAME</string>
  <key>CFBundleDisplayName</key>          <string>$APP_NAME</string>
  <key>CFBundleIdentifier</key>           <string>$BUNDLE_ID</string>
  <key>CFBundleExecutable</key>           <string>$BIN_NAME</string>
  <key>CFBundleIconFile</key>             <string>$APP_NAME</string>
  <key>CFBundlePackageType</key>          <string>APPL</string>
  <key>CFBundleShortVersionString</key>   <string>$VERSION</string>
  <key>CFBundleVersion</key>              <string>$VERSION</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>LSMinimumSystemVersion</key>       <string>11.0</string>
  <key>LSApplicationCategoryType</key>    <string>public.app-category.developer-tools</string>
  <key>NSHighResolutionCapable</key>      <true/>
  <key>NSSupportsAutomaticGraphicsSwitching</key><true/>
  <key>NSHumanReadableCopyright</key>     <string>Quarry — a database manager written in Rust</string>
</dict>
</plist>
PLIST
plutil -lint "$APP/Contents/Info.plist" >/dev/null

# ---------------------------------------------------------------- sign
step "Signing"
if [[ -n "${SIGN_ID:-}" ]]; then
  codesign --force --deep --options runtime --timestamp --sign "$SIGN_ID" "$APP"
else
  codesign --force --deep --sign - "$APP"
fi
codesign --verify --deep --strict "$APP"

# ---------------------------------------------------------------- dmg
DMG="$DIST/$APP_NAME-$VERSION-$ARCH.dmg"
step "Creating $(basename "$DMG")"
STAGE="$(mktemp -d)"
cp -R "$APP" "$STAGE/"
ln -s /Applications "$STAGE/Applications"
rm -f "$DMG"
hdiutil create -volname "$APP_NAME" -srcfolder "$STAGE" -ov -format UDZO "$DMG" >/dev/null
rm -rf "$STAGE"

step "Done"
du -sh "$APP" "$DMG" | sed 's/^/  /'
