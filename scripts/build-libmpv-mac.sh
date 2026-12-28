#!/bin/bash
# Builds libmpv from mpv's main branch into ~/.local/mpv-head, against Homebrew's FFmpeg,
# libplacebo and the rest of mpv's dependencies (`brew install mpv` pulls them in).
# Needed until an mpv release (0.43+) has the gpu-next renderer in the render API, which
# mormiPlayer uses for Dolby Vision and HDR. Usage: scripts/build-libmpv-mac.sh [REF]
set -euo pipefail
REF="${1:-master}"
SRC="$HOME/.local/src/mpv"
PREFIX="$HOME/.local/mpv-head"
export SDKROOT="$(xcrun --sdk macosx --show-sdk-path)"
command -v meson >/dev/null || brew install meson
[ -d "$SRC/.git" ] || git clone https://github.com/mpv-player/mpv.git "$SRC"
git -C "$SRC" fetch --depth 1 origin "$REF"
git -C "$SRC" checkout -q FETCH_HEAD
cd "$SRC"
[ -d build ] || meson setup build --prefix="$PREFIX" -Dlibmpv=true -Dcplayer=false \
    -Dmanpage-build=disabled -Dbuildtype=release
meson compile -C build
meson install -C build
echo "libmpv $(git -C "$SRC" log -1 --format='%h %cs') in $PREFIX/lib/libmpv.2.dylib"
