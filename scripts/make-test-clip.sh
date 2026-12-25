#!/bin/bash
# Makes a short test clip with ffmpeg: H.264 video, two audio tracks (English 440 Hz,
# German 880 Hz), an embedded English SRT subtitle, plus an external Hungarian .srt next to it
# (picked up by mpv's sub-auto). Usage: scripts/make-test-clip.sh [OUT_DIR]
set -euo pipefail
OUT="${1:-target/testclip}"
mkdir -p "$OUT"
cat > "$OUT/embedded.srt" <<SRT
1
00:00:00,000 --> 00:00:05,000
Embedded English subtitle
SRT
cat > "$OUT/clip.hu.srt" <<SRT
1
00:00:00,000 --> 00:00:05,000
Külső magyar felirat (external)
SRT
ffmpeg -hide_banner -loglevel error -y \
  -f lavfi -i "testsrc2=size=640x360:rate=25:duration=5" \
  -f lavfi -i "sine=frequency=440:duration=5" \
  -f lavfi -i "sine=frequency=880:duration=5" \
  -i "$OUT/embedded.srt" \
  -map 0:v -map 1:a -map 2:a -map 3:s \
  -c:v libx264 -pix_fmt yuv420p -c:a aac -c:s srt \
  -metadata:s:a:0 language=eng -metadata:s:a:0 title="English" \
  -metadata:s:a:1 language=ger -metadata:s:a:1 title="German" \
  -metadata:s:s:0 language=eng \
  "$OUT/clip.mkv"
echo "$OUT/clip.mkv"
