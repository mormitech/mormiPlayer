#!/bin/bash
# End-to-end check of Help > Check for Updates > Download and Install: copies the given package
# (mormiPlayer.app on macOS, the mormiPlayer folder elsewhere) to a temporary folder, lets that copy
# download the newest GitHub release, check its SHA-256 and install itself, then waits until the
# copy has turned into that release and the helper has started it again.
# Usage: scripts/update-test.sh PACKAGE
set -euo pipefail
# a time limit where `timeout` exists (macOS has none)
limit() { if command -v timeout >/dev/null; then timeout "$@"; else shift; "$@"; fi; }
PKG="$1"
WORK="$(mktemp -d)"
cp -R "$PKG" "$WORK/"
APP="$WORK/$(basename "$PKG")"
case "$(uname -s)" in
  Darwin) EXE="$APP/Contents/MacOS/mormiplayer" ;;
  MINGW*|MSYS*|CYGWIN*) EXE="$APP/mormiplayer.exe" ;;
  *) EXE="$APP/mormiplayer" ;;
esac
WANT="$(curl -fsSL https://api.github.com/repos/mormitech/mormiPlayer/releases/latest | sed -n 's/.*"tag_name": *"v\([^"]*\)".*/\1/p' | head -1)"
echo "copy: $("$EXE" --version | cat); newest release: $WANT"
# into a file, not a pipe: on Windows the restarted player inherits the pipe and keeps it open
limit 60 "$EXE" --update-test > "$WORK/update-test.out" 2>&1 || { cat "$WORK/update-test.out"; exit 1; }
cat "$WORK/update-test.out"
echo "helper started: $(date)"
for _ in $(seq 1 120); do
  sleep 1
  # the helper removes its staging folder once the copy is done; until then the program is not
  # started (on Windows a half-copied exe can stop on a system error box that waits forever)
  ls -d "$WORK"/.mormiplayer-update-* >/dev/null 2>&1 && continue
  HAVE="$(limit 10 "$EXE" --version 2>/dev/null | cat || true)"
  if [ "$HAVE" = "mormiPlayer $WANT" ]; then
    echo "updated: $HAVE"
    sleep 3
    # the helper starts the new version: stop it again (with another copy of the player already
    # running, the new one hands over to it and quits, so it is not seen)
    if command -v pgrep >/dev/null; then
      pids="$(pgrep -f "$(basename "$WORK")/" || true)"
      [ -n "$pids" ] && echo "restarted: yes" && kill $pids || echo "restarted: not seen"
    else
      taskkill //F //IM mormiplayer.exe >/dev/null 2>&1 && echo "restarted: yes" || echo "restarted: not seen"
    fi
    exit 0
  fi
done
echo "the copy did not turn into $WANT (still: ${HAVE:-unknown})"
# the Windows helper's log
for l in "${TEMP:-/tmp}/mormiplayer-update.log" "${TMP:-/tmp}/mormiplayer-update.log"; do [ -f "$l" ] && cat "$l" && break; done
ls -la "$WORK" "$APP" | head -40
exit 1
