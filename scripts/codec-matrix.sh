#!/bin/bash
# Encodes a 2-second clip in each codec/container from the brief with ffmpeg and plays each one
# with `mormiplayer --smoke-test`. Usage: scripts/codec-matrix.sh [PLAYER_BINARY]
set -uo pipefail
BIN="${1:-target/release/mormiplayer}"
OUT=target/codecs; mkdir -p "$OUT"
SRC=(-f lavfi -i "testsrc2=size=320x240:rate=25:duration=2" -f lavfi -i "sine=frequency=440:duration=2")
fail=0
run() { # name, file, ffmpeg args...
  local name="$1" file="$OUT/$2"; shift 2
  if ! ffmpeg -hide_banner -loglevel error -y "${SRC[@]}" "$@" "$file" 2>/dev/null; then
    printf '%-26s %s\n' "$name" "SKIP (this ffmpeg cannot encode it)"; return
  fi
  local res; res="$("$BIN" --smoke-test 1.2 "$file" 2>/dev/null)"
  if echo "$res" | grep -q '"ok": true'; then
    printf '%-26s ok   %s\n' "$name" "$(echo "$res" | grep '"video_codec"' | cut -d'"' -f4)"
  else
    printf '%-26s FAIL\n' "$name"; fail=1
  fi
}
run "H.264 / MP4"           h264.mp4  -c:v libx264 -pix_fmt yuv420p -c:a aac
run "HEVC / MKV"            hevc.mkv  -c:v libx265 -pix_fmt yuv420p -c:a aac -x265-params log-level=none
run "MPEG-4 ASP (Xvid) / AVI" xvid.avi -c:v mpeg4 -vtag XVID -c:a libmp3lame
run "MPEG-2 / TS"           mpeg2.ts  -c:v mpeg2video -c:a mp2
run "MPEG-1 / MPG"          mpeg1.mpg -c:v mpeg1video -c:a mp2
run "H.263 / 3GP"           h263.3gp  -c:v h263 -s 352x288 -c:a aac -ar 8000 -ac 1
run "VP8 / WebM"            vp8.webm  -c:v libvpx -c:a libopus
run "VP9 / WebM"            vp9.webm  -c:v libvpx-vp9 -c:a libopus
run "AV1 / MKV"             av1.mkv   -c:v libsvtav1 -c:a libopus
run "Theora / OGG"          theora.ogg -c:v libtheora -c:a flac
run "FLV1 / FLV"            flv1.flv  -c:v flv1 -c:a libmp3lame -ar 44100
run "ProRes / MOV"          prores.mov -c:v prores_ks -c:a pcm_s16le
exit $fail
