#!/bin/sh
# Join rendered scenes into one film: scripts/demo/join.sh <out.mp4> <scene.mp4>...
# Scenes play back to back; the last one fades in over 0.3 s (a change of app).
set -e
out=$1; shift
tmp=$(mktemp -d)
n=$#
i=0; for f in "$@"; do i=$((i+1)); [ $i -lt $n ] && echo "file '$(cd "$(dirname "$f")" && pwd)/$(basename "$f")'"; done > "$tmp/list.txt"
last=$(eval echo \${$n})
ffmpeg -v error -y -f concat -safe 0 -i "$tmp/list.txt" -c copy "$tmp/head.mp4"
off=$(ffprobe -v error -show_entries format=duration -of csv=p=0 "$tmp/head.mp4" | awk '{printf "%.3f", $1 - 0.3}')
ffmpeg -v error -y -i "$tmp/head.mp4" -i "$last" -filter_complex \
  "[0]fps=60,settb=1/60[a];[1]fps=60,settb=1/60[c];[a][c]xfade=transition=fade:duration=0.3:offset=$off,format=yuv420p[v]" \
  -map "[v]" -c:v libx264 -preset slow -crf 20 -movflags +faststart "$out"
rm -rf "$tmp"
