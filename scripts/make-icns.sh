#!/usr/bin/env bash
# Builds icon.icns from a PNG on macOS (uses sips + iconutil, no third-party tools).
set -euo pipefail
in="$1"; out="$2"; tmp="$(mktemp -d)"
mkdir -p "$tmp/icon.iconset"
for s in 16 32 64 128 256 512; do
  sips -z "$s" "$s" "$in" --out "$tmp/icon.iconset/icon_${s}x${s}.png" >/dev/null
  d=$((s*2))
  sips -z "$d" "$d" "$in" --out "$tmp/icon.iconset/icon_${s}x${s}@2x.png" >/dev/null
done
iconutil -c icns "$tmp/icon.iconset" -o "$out"
rm -rf "$tmp"
echo "wrote $out"
