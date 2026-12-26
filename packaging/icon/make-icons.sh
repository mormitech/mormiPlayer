#!/bin/bash
# Renders mormiplayer-icon.svg into the files the packages use: the .icns (macOS), the .ico
# (Windows, also the .exe resource), and PNGs (Linux, the window icon). The outputs are kept
# in git, so the build machines need none of these tools. Needs rsvg-convert, iconutil and
# Python with Pillow.
set -euo pipefail
cd "$(dirname "$0")"
TMP="$(mktemp -d)"
SET="$TMP/mormiplayer.iconset"
mkdir -p "$SET"
for s in 16 32 128 256 512; do
  rsvg-convert -w $s -h $s mormiplayer-icon.svg -o "$SET/icon_${s}x${s}.png"
  rsvg-convert -w $((s*2)) -h $((s*2)) mormiplayer-icon.svg -o "$SET/icon_${s}x${s}@2x.png"
done
iconutil -c icns "$SET" -o mormiplayer.icns
cp "$SET/icon_256x256.png" mormiplayer-256.png
cp "$SET/icon_256x256@2x.png" mormiplayer-512.png
for s in 24 48 64; do rsvg-convert -w $s -h $s mormiplayer-icon.svg -o "$TMP/ico_$s.png"; done
python3 - "$SET" "$TMP" <<'PY'
import sys
from PIL import Image
s, t = sys.argv[1], sys.argv[2]
img = Image.open(f"{s}/icon_256x256.png")
img.save("mormiplayer.ico", sizes=[(16,16),(24,24),(32,32),(48,48),(64,64),(128,128),(256,256)])
PY
rm -rf "$TMP"
ls -l mormiplayer.icns mormiplayer.ico mormiplayer-256.png mormiplayer-512.png
