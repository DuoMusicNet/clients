#!/bin/bash
# Genera target/release/DuoMusic.app. La firma es local (ad hoc): sirve para este
# equipo; para distribuir hace falta una identidad de Apple y notarización.
set -euo pipefail
cd "$(dirname "$0")/.."
unset CARGO_TARGET_DIR
cargo build --locked --release
bundle_id=net.duomusic.desktop.community
if [ -n "${DUOMUSIC_PRIVATE_PREVIEW:-}" ]; then bundle_id=net.duomusic.desktop.community.preview; fi
VERSION=$(awk -F'"' '/^version/ {print $2; exit}' Cargo.toml)
APP=target/release/DuoMusic.app
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp target/release/duomusic-desktop "$APP/Contents/MacOS/DuoMusic"

ICONSET=$(mktemp -d)/DuoMusic.iconset
mkdir -p "$ICONSET"
for s in 16 32 128 256 512; do
  sips -z $s $s assets/logo.png --out "$ICONSET/icon_${s}x${s}.png" >/dev/null
  sips -z $((s * 2)) $((s * 2)) assets/logo.png --out "$ICONSET/icon_${s}x${s}@2x.png" >/dev/null
done
iconutil -c icns "$ICONSET" -o "$APP/Contents/Resources/DuoMusic.icns"

cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleName</key><string>DuoMusic</string>
  <key>CFBundleDisplayName</key><string>DuoMusic</string>
  <key>CFBundleIdentifier</key><string>$bundle_id</string>
  <key>CFBundleExecutable</key><string>DuoMusic</string>
  <key>CFBundleIconFile</key><string>DuoMusic</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>${VERSION}</string>
  <key>CFBundleVersion</key><string>${VERSION}</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>LSApplicationCategoryType</key><string>public.app-category.music</string>
</dict></plist>
PLIST
codesign --force --deep --sign - "$APP"
echo "$APP"
