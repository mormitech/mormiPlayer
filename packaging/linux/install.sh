#!/bin/bash
# Adds mormiPlayer to this user's desktop: a menu entry, the icon, "Open With" for the media
# types in the entry, and a `mormiplayer` command in ~/.local/bin. Run it from the unpacked
# folder; it links to the folder, so keep the folder where it is.
#   ./install.sh               add it
#   ./install.sh --default     also make it the default player for those types
#   ./install.sh --uninstall   take it all away again
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
DATA="${XDG_DATA_HOME:-$HOME/.local/share}"
APPS="$DATA/applications"
ICON="$DATA/icons/hicolor/256x256/apps"
BIN="$HOME/.local/bin"
if [ "${1:-}" = "--uninstall" ]; then
  rm -f "$APPS/mormiplayer.desktop" "$ICON/mormiplayer.png" "$BIN/mormiplayer"
  update-desktop-database "$APPS" 2>/dev/null || true
  echo "mormiPlayer removed from the desktop (the folder $HERE is left alone)."
  exit 0
fi
mkdir -p "$APPS" "$ICON" "$BIN"
cp "$HERE/mormiplayer.png" "$ICON/mormiplayer.png"
sed "s|^Exec=mormiplayer|Exec=\"$HERE/mormiplayer\"|" "$HERE/mormiplayer.desktop" > "$APPS/mormiplayer.desktop"
ln -sf "$HERE/mormiplayer" "$BIN/mormiplayer"
update-desktop-database "$APPS" 2>/dev/null || true
gtk-update-icon-cache -q "$DATA/icons/hicolor" 2>/dev/null || true
if [ "${1:-}" = "--default" ]; then
  types="$(grep '^MimeType=' "$APPS/mormiplayer.desktop" | cut -d= -f2 | tr ';' ' ')"
  # shellcheck disable=SC2086
  xdg-mime default mormiplayer.desktop $types
  echo "mormiPlayer is now the default player for its media types."
fi
echo "mormiPlayer added to the desktop ($APPS/mormiplayer.desktop)."
