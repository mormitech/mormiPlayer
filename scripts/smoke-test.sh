#!/bin/bash
# Makes the test clip and plays it with the given player binary; prints the JSON report and
# fails unless the clip loaded, the clock moved and frames were drawn.
# Usage: scripts/smoke-test.sh [PLAYER_BINARY]
set -euo pipefail
BIN="${1:-target/release/mormiplayer}"
CLIP="$(scripts/make-test-clip.sh target/testclip)"
REPORT=target/smoke.json
rm -f "$REPORT"
rc=0
"$BIN" --smoke-test 3 --screenshot target/smoke.png --report "$REPORT" "$CLIP" || rc=$?
if [ -f "$REPORT" ]; then cat "$REPORT"; else echo "no report written (exit code $rc)"; [ "$rc" -ne 0 ] || rc=1; fi
exit "$rc"
