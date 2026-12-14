#!/bin/sh
# Record one demo clip: scripts/demo/record.sh <script.txt> <max-seconds> <out-dir> [extra env...]
# Stops when the script logs its end.
# Starts target/release/pinchline in a separate PINCHLINE_HOME ($DEMO_HOME), makes its window
# fullscreen in AeroSpace, records it with the ScreenCaptureKit recorder ($REC) and
# writes clip.mov, script.log (step times) and rec.out (first frame time).
set -e
script=$1; secs=$2; out=$3; shift 3
mkdir -p "$out"; rm -f "$out/script.log"
bin=$(cd "$(dirname "$0")/../.." && pwd)/target/release/pinchline
cd "$DEMO_HOME"  # outside any repository: no "Local changes" row
env PINCHLINE_HOME="$DEMO_HOME" PINCHLINE_AGENT_CMD="$DEMO_AGENT" PINCHLINE_SCRIPT="$script" \
  PINCHLINE_SCRIPT_LOG="$out/script.log" "$@" \
  perl -e "alarm $((secs + 20)); exec @ARGV" "$bin" > "$out/app.err" 2>&1 &
app=$!
for i in $(seq 1 50); do
  wid=$(aerospace list-windows --all --format '%{window-id} %{app-pid}' | awk -v p=$app '$2==p {print $1; exit}')
  [ -n "$wid" ] && break; sleep 0.1
done
aerospace fullscreen --window-id "$wid" on
sleep 0.4
"$REC" "$app" "$secs" "$out/clip.mov" > "$out/rec.out" &
rec=$!
# Stop when the script has played to its end (plus a moment), or the app quit.
while kill -0 $rec 2>/dev/null; do
  if grep -q "	end	" "$out/script.log" 2>/dev/null || ! kill -0 $app 2>/dev/null; then
    sleep 1; kill -TERM $rec 2>/dev/null; break
  fi
  sleep 0.3
done
wait $rec 2>/dev/null || true
kill $app 2>/dev/null || true
