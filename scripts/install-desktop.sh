#!/usr/bin/env bash
# Install the release binary, desktop entry and icons for the current user.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DATA="${XDG_DATA_HOME:-$HOME/.local/share}"
BIN="${XDG_BIN_HOME:-$HOME/.local/bin}"

if [[ ! -x "$ROOT/target/release/jigit" ]]; then
  echo "target/release/jigit not found; run: cargo build --release" >&2
  exit 1
fi

install -Dm755 "$ROOT/target/release/jigit" "$BIN/jigit"
install -Dm644 "$ROOT/assets/jigit.desktop" "$DATA/applications/jigit.desktop"

for size in 32 48 64 128 256; do
  install -Dm644 "$ROOT/assets/icons/${size}x${size}/apps/jigit.png" \
    "$DATA/icons/hicolor/${size}x${size}/apps/jigit.png"
done
install -Dm644 "$ROOT/assets/icons/scalable/apps/jigit.svg" \
  "$DATA/icons/hicolor/scalable/apps/jigit.svg"

if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database "$DATA/applications" >/dev/null 2>&1 || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
  gtk-update-icon-cache -f -t "$DATA/icons/hicolor" >/dev/null 2>&1 || true
fi

echo "Installed $BIN/jigit"
echo "Desktop entry: $DATA/applications/jigit.desktop"
echo "Icons: $DATA/icons/hicolor/{32x32,48x48,64x64,128x128,256x256,scalable}/apps/jigit.*"
