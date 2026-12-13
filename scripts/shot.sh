#!/bin/sh
# Screenshot of the app's own window (no keystrokes, nothing else on screen):
#   scripts/shot.sh <out.png> [theme-id] [repo]    e.g. scripts/shot.sh /tmp/a.png cursor-dark ~/.pinchline-sandbox
# Runs target/release/pinchline for ~12 s with a local review of <repo>.
# Other screens: env passes through, e.g. PINCHLINE_KEYS='tab' (Comments), 'tab tab' (Submit),
# PINCHLINE_KEYS='⌘,' (Settings), '?' (keys), 'a' (Ask); SHOT_ARGS=--demo SHOT_START= for the queue.
set -e
out=${1:?out.png}; theme=${2:-fili-dark}; repo=${3:-$HOME/.pinchline-sandbox}
cd "$(dirname "$0")/.."
bin=$(mktemp -d)/winid; swiftc -O -o "$bin" scripts/winid.swift 2>/dev/null
PINCHLINE_PALETTE=$theme PINCHLINE_AGENT_CMD=${SHOT_AGENT:-false} PINCHLINE_START=${SHOT_START-workspace} \
  perl -e 'alarm 12; exec @ARGV' target/release/pinchline ${SHOT_ARGS:-"$repo"} >/dev/null 2>&1 &
sleep 6
id=$("$bin" "$(pgrep -n -x pinchline)")
screencapture -x -o -l "$id" "$out"
wait || true
