#!/usr/bin/env bash
# Build a macOS .app bundle and DMG for Jigit.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
VERSION="${1:-$(sed -n 's/^version = "\(.*\)"/\1/p' "$ROOT/Cargo.toml" | head -n1)}"
TARGET="${2:-$(rustc -vV | awk '/^host:/ { print $2 }')}"
case "$TARGET" in
  aarch64-apple-darwin) DEFAULT_ARCH="aarch64" ;;
  x86_64-apple-darwin) DEFAULT_ARCH="x86_64" ;;
  *) DEFAULT_ARCH="$TARGET" ;;
esac
ARCH="${3:-$DEFAULT_ARCH}"
BIN="${JIGIT_BIN:-$ROOT/target/$TARGET/release/jigit}"
DIST="${JIGIT_DIST_DIR:-$ROOT/dist}"
APP="$DIST/Jigit.app"
STAGE="$DIST/Jigit-dmg-stage"
ICONSET="$DIST/Jigit.iconset"

if [[ ! -x "$BIN" ]]; then
  echo "$BIN not found; run: cargo build --release --target $TARGET" >&2
  exit 1
fi
for tool in sips iconutil hdiutil; do
  if ! command -v "$tool" >/dev/null 2>&1; then
    echo "macOS packaging tool not found: $tool" >&2
    exit 1
  fi
done

rm -rf "$APP" "$STAGE" "$ICONSET"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources" "$ICONSET"
install -m755 "$BIN" "$APP/Contents/MacOS/jigit"

make_icon() {
  local name="$1"
  local size="$2"
  local source="$ROOT/assets/icons/$3"
  sips -z "$size" "$size" "$source" --out "$ICONSET/$name" >/dev/null
}
make_icon icon_16x16.png 16 "32x32/apps/jigit.png"
make_icon icon_16x16@2x.png 32 "32x32/apps/jigit.png"
make_icon icon_32x32.png 32 "32x32/apps/jigit.png"
make_icon icon_32x32@2x.png 64 "64x64/apps/jigit.png"
make_icon icon_128x128.png 128 "128x128/apps/jigit.png"
make_icon icon_128x128@2x.png 256 "256x256/apps/jigit.png"
make_icon icon_256x256.png 256 "256x256/apps/jigit.png"
make_icon icon_256x256@2x.png 512 "256x256/apps/jigit.png"
make_icon icon_512x512.png 512 "256x256/apps/jigit.png"
make_icon icon_512x512@2x.png 1024 "256x256/apps/jigit.png"
iconutil -c icns "$ICONSET" -o "$APP/Contents/Resources/jigit.icns"

cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key>
  <string>en</string>
  <key>CFBundleDisplayName</key>
  <string>Jigit</string>
  <key>CFBundleExecutable</key>
  <string>jigit</string>
  <key>CFBundleIconFile</key>
  <string>jigit.icns</string>
  <key>CFBundleIdentifier</key>
  <string>org.jigit.Jigit</string>
  <key>CFBundleInfoDictionaryVersion</key>
  <string>6.0</string>
  <key>CFBundleName</key>
  <string>Jigit</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleShortVersionString</key>
  <string>${VERSION}</string>
  <key>CFBundleVersion</key>
  <string>${VERSION}</string>
  <key>LSApplicationCategoryType</key>
  <string>public.app-category.developer-tools</string>
  <key>LSMinimumSystemVersion</key>
  <string>11.0</string>
  <key>NSHighResolutionCapable</key>
  <true/>
</dict>
</plist>
PLIST

if command -v codesign >/dev/null 2>&1; then
  codesign --force --deep --sign - "$APP" >/dev/null 2>&1 || true
fi

mkdir -p "$STAGE"
cp -R "$APP" "$STAGE/Jigit.app"
ln -s /Applications "$STAGE/Applications"
OUT="$DIST/Jigit-${VERSION}-${ARCH}.dmg"
rm -f "$OUT"
hdiutil create -volname "Jigit" -srcfolder "$STAGE" -ov -format UDZO "$OUT" >/dev/null
rm -rf "$STAGE" "$ICONSET" "$APP"
echo "Created $OUT"
