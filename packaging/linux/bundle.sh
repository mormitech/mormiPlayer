#!/bin/bash
# Builds target/release/mormiPlayer/ (mormiplayer + lib/ with libmpv, FFmpeg, libass and the
# rest of their libraries) from the distro's libmpv, so users install nothing. Libraries every
# desktop has, and must match the system (glibc, OpenGL/EGL, X11/Wayland, audio servers,
# fontconfig), are left out, as AppImage's excludelist does.
# Run from the repo root after `cargo build --release`; needs libmpv (apt install libmpv-dev)
# and patchelf.
set -euo pipefail
OUT=target/release/mormiPlayer
LIBMPV="${LIBMPV:-$(ldconfig -p | awk '/libmpv\.so\.2 /{print $NF; exit}')}"
[ -n "$LIBMPV" ] || { echo "libmpv.so.2 not found" >&2; exit 1; }
rm -rf "$OUT"; mkdir -p "$OUT/lib"
cp target/release/mormiplayer "$OUT/"
cp packaging/linux/install.sh LICENSE README.md "$OUT/"
cp packaging/icon/mormiplayer-256.png "$OUT/mormiplayer.png"
# the menu entry, with the media types from packaging/formats.tsv for "Open With"
{ cat packaging/linux/mormiplayer.desktop
  printf 'MimeType=%s\n' "$(awk -F'\t' '!/^#/ && NF==3 {print $3}' packaging/formats.tsv | sort -u | tr '\n' ';')"
} > "$OUT/mormiplayer.desktop"
EXCLUDE='^(ld-linux|libc|libm|libdl|libpthread|librt|libresolv|libutil|libgcc_s|libstdc\+\+|libGL|libEGL|libGLX|libGLdispatch|libOpenGL|libgbm|libdrm|libX|libxcb|libwayland|libxkbcommon|libasound|libpulse|libpipewire|libjack|libfontconfig|libfreetype|libexpat|libz|libdbus|libsystemd|libudev|libva|libvdpau|libvulkan)[.-]'
cp -L "$LIBMPV" "$OUT/lib/libmpv.so.2"
ldd "$LIBMPV" | awk '/=> \//{print $3}' | while read -r lib; do
  name="$(basename "$lib")"
  if [[ "$name" =~ $EXCLUDE ]]; then continue; fi
  cp -L "$lib" "$OUT/lib/$name"
done
for f in "$OUT"/lib/*.so*; do patchelf --set-rpath '$ORIGIN' "$f"; done
echo "Built $OUT ($(du -sh "$OUT" | cut -f1), $(ls "$OUT/lib" | wc -l) libraries)"
