#!/usr/bin/env bash
# Build a single-file Linux AppImage for Jigit.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
VERSION="${1:-$(sed -n 's/^version = "\(.*\)"/\1/p' "$ROOT/Cargo.toml" | head -n1)}"
RAW_ARCH="${2:-$(uname -m)}"
case "$RAW_ARCH" in
  x86_64|amd64)
    ARCH="x86_64"
    ;;
  aarch64|arm64)
    ARCH="aarch64"
    ;;
  *)
    echo "Unsupported architecture for AppImage: $RAW_ARCH" >&2
    exit 1
    ;;
esac

BIN="${JIGIT_BIN:-$ROOT/target/release/jigit}"
DIST="${JIGIT_DIST_DIR:-$ROOT/dist}"
APPDIR="$DIST/Jigit.AppDir"
if [[ ! -x "$BIN" ]]; then
  echo "$BIN not found; run: cargo build --release" >&2
  exit 1
fi

rm -rf "$APPDIR"
mkdir -p "$APPDIR/usr/bin" "$APPDIR/usr/share/applications" "$DIST"
install -m755 "$BIN" "$APPDIR/usr/bin/jigit"
install -Dm644 "$ROOT/assets/jigit.desktop" "$APPDIR/jigit.desktop"
install -Dm644 "$ROOT/assets/jigit.desktop" "$APPDIR/usr/share/applications/jigit.desktop"
install -Dm644 "$ROOT/assets/icons/256x256/apps/jigit.png" "$APPDIR/jigit.png"
for size in 32 48 64 128 256; do
  install -Dm644 "$ROOT/assets/icons/${size}x${size}/apps/jigit.png" \
    "$APPDIR/usr/share/icons/hicolor/${size}x${size}/apps/jigit.png"
done
install -Dm644 "$ROOT/assets/icons/scalable/apps/jigit.svg" \
  "$APPDIR/usr/share/icons/hicolor/scalable/apps/jigit.svg"

cat > "$APPDIR/AppRun" <<'APPRUN'
#!/bin/sh
HERE="$(dirname "$(readlink -f "$0")")"
export PATH="$HERE/usr/bin:$PATH"
exec "$HERE/usr/bin/jigit" "$@"
APPRUN
chmod +x "$APPDIR/AppRun"

TOOL="${APPIMAGETOOL:-}"
if [[ -z "$TOOL" ]]; then
  TOOL="$DIST/appimagetool"
  if [[ ! -x "$TOOL" ]]; then
    URL="https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-${ARCH}.AppImage"
    echo "Downloading appimagetool from $URL"
    curl -fsSL "$URL" -o "$TOOL"
    chmod +x "$TOOL"
  fi
fi

OUT="$DIST/Jigit-${VERSION}-${ARCH}.AppImage"
rm -f "$OUT"
ARCH="$ARCH" "$TOOL" --appimage-extract-and-run -n "$APPDIR" "$OUT"
(
  cd "$DIST"
  sha256sum "$(basename "$OUT")" > SHA256SUMS
)
echo "Created $OUT"
echo "Checksums: $DIST/SHA256SUMS"
