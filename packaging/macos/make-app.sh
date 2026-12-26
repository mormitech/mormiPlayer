#!/bin/bash
# Builds target/release/mormiPlayer.app with libmpv, FFmpeg and every other non-system library
# they need copied into Contents/Frameworks, so users install nothing.
#
# Run from the repo root after `cargo build --release`. Needs libmpv from Homebrew
# (`brew install mpv`) on the build machine only; LIBMPV overrides the source library.
set -euo pipefail
VERSION="${VERSION:-$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)}"
APP="target/release/mormiPlayer.app"
LIBMPV="${LIBMPV:-$(brew --prefix mpv)/lib/libmpv.2.dylib}"
BREW="$(brew --prefix)"

rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources" "$APP/Contents/Frameworks"
cp target/release/mormiplayer "$APP/Contents/MacOS/mormiplayer"
FW="$APP/Contents/Frameworks"

# --- copy libmpv and its dependency tree -------------------------------------------------
# Every library outside /usr/lib and /System is copied flat into Frameworks and every
# reference to it is rewritten to @loader_path/<name>.
deps_of() { otool -L "$1" | tail -n +2 | awk '{print $1}'; }

# where a reference like @rpath/libfoo.dylib or @loader_path/libfoo.dylib lives
resolve() { # $1 = reference, $2 = file that references it
  local ref="$1" from="$2" name
  case "$ref" in
    /usr/lib/*|/System/*) return 1 ;;
    /*) [ -f "$ref" ] && { echo "$ref"; return 0; } ;;
  esac
  name="$(basename "$ref")"
  for d in "$(dirname "$from")" "$BREW/lib" "$BREW/opt/"*/lib; do
    [ -f "$d/$name" ] && { echo "$d/$name"; return 0; }
  done
  echo "warning: cannot find $ref (needed by $from)" >&2
  return 1
}

declare -a QUEUE=("$LIBMPV")
SEEN=" "
while [ ${#QUEUE[@]} -gt 0 ]; do
  src="${QUEUE[0]}"; QUEUE=("${QUEUE[@]:1}")
  name="$(basename "$src")"
  case "$SEEN" in *" $name "*) continue ;; esac
  SEEN="$SEEN$name "
  real="$(python3 -c 'import os,sys;print(os.path.realpath(sys.argv[1]))' "$src")"
  cp -f "$real" "$FW/$name"
  chmod u+w "$FW/$name"
  for ref in $(deps_of "$real"); do
    [ "$(basename "$ref")" = "$name" ] && continue # its own id line
    if path="$(resolve "$ref" "$real")"; then
      QUEUE+=("$path")
      install_name_tool -change "$ref" "@loader_path/$(basename "$ref")" "$FW/$name" 2>/dev/null
    fi
  done
  install_name_tool -id "@loader_path/$name" "$FW/$name" 2>/dev/null
  # drop absolute rpaths into the build machine
  for rp in $(otool -l "$FW/$name" | awk '/LC_RPATH/{f=1} f&&/path /{print $2; f=0}'); do
    install_name_tool -delete_rpath "$rp" "$FW/$name" 2>/dev/null || true
  done
done

# anything still pointing outside the bundle is a packaging bug
bad=0
for f in "$FW"/*.dylib; do
  if deps_of "$f" | grep -Ev '^(@loader_path/|/usr/lib/|/System/)' ; then
    echo "error: $f still links outside the bundle" >&2; bad=1
  fi
done
[ $bad = 0 ] || exit 1

# --- Info.plist ----------------------------------------------------------------------------
cp packaging/icon/mormiplayer.icns "$APP/Contents/Resources/mormiplayer.icns"
# the document types Finder offers mormiPlayer for (Open With, double-click once chosen as
# the default), one entry per kind, from packaging/formats.tsv
doc_type() { # $1 = kind, $2 = name, $3 = content types
  echo "    <dict>"
  echo "      <key>CFBundleTypeName</key><string>$2</string>"
  echo "      <key>CFBundleTypeRole</key><string>Viewer</string>"
  echo "      <key>LSHandlerRank</key><string>Alternate</string>"
  echo "      <key>LSItemContentTypes</key><array>"
  for t in $3; do echo "        <string>$t</string>"; done
  echo "      </array>"
  echo "      <key>CFBundleTypeExtensions</key><array>"
  awk -F'\t' -v k="$1" '!/^#/ && $2==k {print "        <string>"$1"</string>"}' packaging/formats.tsv
  echo "      </array>"
  echo "    </dict>"
}
cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleName</key><string>mormiPlayer</string>
  <key>CFBundleDisplayName</key><string>mormiPlayer</string>
  <key>CFBundleIdentifier</key><string>com.mormitech.mormiplayer</string>
  <key>CFBundleExecutable</key><string>mormiplayer</string>
  <key>CFBundleIconFile</key><string>mormiplayer</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$VERSION</string>
  <key>CFBundleVersion</key><string>$VERSION</string>
  <key>LSMinimumSystemVersion</key><string>12.0</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.entertainment</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>CFBundleDocumentTypes</key><array>
$(doc_type video Video "public.movie public.video public.mpeg-4 com.apple.quicktime-movie")
$(doc_type audio Audio "public.audio public.mp3 public.mpeg-4-audio")
$(doc_type playlist Playlist "public.m3u-playlist public.playlist")
  </array>
</dict></plist>
PLIST
plutil -lint "$APP/Contents/Info.plist" >/dev/null

# install_name_tool invalidates signatures; arm64 refuses unsigned code, so sign ad hoc
codesign --force --sign - "$FW"/*.dylib >/dev/null 2>&1
codesign --force --sign - "$APP" >/dev/null 2>&1
echo "Built $APP ($(du -sh "$APP" | cut -f1), $(ls "$FW" | wc -l | tr -d ' ') libraries)"
