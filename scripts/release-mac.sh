#!/bin/bash
# Finishes a release: builds the macOS package on this Mac from the tagged commit, checks that it
# plays, adds it and its checksum to the draft release CI made (Windows and Linux), and
# publishes the release.
#
#   scripts/release-mac.sh v0.9.0
set -euo pipefail
TAG="${1:?usage: scripts/release-mac.sh vX.Y.Z}"
cd "$(dirname "$0")/.."
REPO=mormitech/mormiPlayer

[ -z "$(git status --porcelain --untracked-files=no)" ] || { echo "the working tree has changes"; exit 1; }
[ "$(git rev-parse HEAD)" = "$(git rev-parse "$TAG^{commit}")" ] || { echo "HEAD is not $TAG"; exit 1; }
[ "v$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)" = "$TAG" ] || { echo "Cargo.toml is not $TAG"; exit 1; }
gh release view "$TAG" --repo "$REPO" --json isDraft -q .isDraft | grep -qx true || { echo "$TAG is not a draft release (has CI finished?)"; exit 1; }

# cgo-style link fix: build against Xcode's SDK
export SDKROOT="$(xcrun --sdk macosx --show-sdk-path)"
# libmpv from mpv's main branch: its render API has the gpu-next renderer (Dolby Vision, HDR)
export LIBMPV="${LIBMPV:-$HOME/.local/mpv-head/lib/libmpv.2.dylib}"
[ -f "$LIBMPV" ] || { echo "no $LIBMPV: run scripts/build-libmpv-mac.sh first"; exit 1; }
packaging/macos/make-app.sh

OUT="$(mktemp -d)"
trap 'rm -rf "$OUT"' EXIT
ZIP="$OUT/mormiPlayer-macos-arm64.zip"
(cd target/release && ditto -c -k --keepParent mormiPlayer.app "$ZIP")

# the packaged app must play the test clip with its own libmpv
scripts/smoke-test.sh target/release/mormiPlayer.app/Contents/MacOS/mormiplayer >/dev/null
grep -q '"ok": true' target/smoke.json || { cat target/smoke.json; exit 1; }
grep -Eq 'mormiPlayer.app/Contents/(MacOS/../)?Frameworks/libmpv' target/smoke.json || { echo "the app did not use its bundled libmpv"; exit 1; }

gh release download "$TAG" --repo "$REPO" -p SHA256SUMS.txt -D "$OUT"
grep -v 'mormiPlayer-macos-arm64.zip' "$OUT/SHA256SUMS.txt" > "$OUT/sums" || true
(cd "$OUT" && shasum -a 256 mormiPlayer-macos-arm64.zip) >> "$OUT/sums"
sort -k2 "$OUT/sums" > "$OUT/SHA256SUMS.txt"
cat "$OUT/SHA256SUMS.txt"

gh release upload "$TAG" --repo "$REPO" --clobber "$ZIP" "$OUT/SHA256SUMS.txt"
gh release edit "$TAG" --repo "$REPO" --draft=false --latest
gh release view "$TAG" --repo "$REPO" --json url,assets -q '.url, (.assets[].name)'
