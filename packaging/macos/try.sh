#!/bin/bash
# Opens Sabiko.app like a user would, to see that it works on this Mac:
#   packaging/macos/try.sh SABIKO_APP VIDEO FOLDER
# It opens its window, plays VIDEO, closes the window, comes back and quits.
# FOLDER gets pictures of the screen and what Sabiko said. Fails when it
# doesn't open or doesn't go on.
set -uo pipefail

app=$(cd "$1" && pwd) video=$2 to=$3
mkdir -p "$to"
to=$(cd "$to" && pwd)
data=$(mktemp -d)
program="$app/Contents/MacOS/sabiko"

picture() { screencapture -x "$to/$1.png" || echo "::notice::no picture of $1"; }
runs() { pgrep -f "$program" >/dev/null; }
fail() {
    echo "::error::$1"
    picture failed
    tail -40 "$to/log.txt" | cut -c1-600 | sed 's/^/::notice::/'
    pkill -f "$program"
    exit 1
}
start() {
    open --env "SABIKO_DATA_DIR=$data" --stdout "$to/log.txt" --stderr "$to/log.txt" "$@"
}
# What's asked of other apps may need a permission nobody can give here.
ask() {
    perl -e 'alarm 20; exec @ARGV' osascript -e "$1" 2>&1
}
windows() {
    ask 'tell application "System Events" to count windows of (first process whose bundle identifier is "app.sabiko.desktop")'
}

: >"$to/log.txt"
start "$app" || fail "Sabiko couldn't be opened"
for _ in $(seq 30); do
    sleep 1
    runs && break
done
sleep 12
runs || fail "Sabiko ended by itself"
picture window
echo "::notice::windows after it was opened: $(windows)"

open -a "$app" "$video" || fail "Sabiko couldn't be given a video"
sleep 8
runs || fail "Sabiko ended when it played a video"
picture video
grep -iE "couldn't|can't|failed|mpv" "$to/log.txt" | head -5 | cut -c1-300 | sed 's/^/::notice::it said: /'

ask 'tell application "System Events" to keystroke "w" using command down'
sleep 5
runs || fail "Sabiko ended with its window"
picture closed
echo "::notice::windows after it was closed: $(windows)"
echo "::notice::memory without a window: $(ps -o rss= -p "$(pgrep -f "$program" | head -1)") KB"

start "$app"
sleep 6
runs || fail "Sabiko ended when it was opened again"
picture again
echo "::notice::windows after it was opened again: $(windows)"

ask 'tell application id "app.sabiko.desktop" to quit'
for _ in $(seq 10); do
    runs || break
    sleep 1
done
if runs; then
    echo "::notice::it didn't quit when it was asked to"
    pkill -f "$program"
fi
echo "::notice::Sabiko opened, played and came back"
