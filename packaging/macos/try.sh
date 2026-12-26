#!/bin/bash
# Opens Sabiko.app like a user would, to see that it works on this Mac:
#   packaging/macos/try.sh SABIKO_APP VIDEO FOLDER
# It opens its window, plays VIDEO and ends with its window. Told to keep
# running, it goes on without one, comes back and quits.
# FOLDER gets pictures of the screen and what Sabiko said.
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
# How many windows there should be now. Nothing is wrong when nobody may look.
expect_windows() {
    local count
    count=$(windows)
    echo "::notice::windows $2: $count"
    [[ ! $count =~ ^[0-9]+$ || $count == "$1" ]] || fail "$count windows $2, not $1"
}
close_window() {
    ask 'tell application "System Events" to keystroke "w" using command down'
}
memory() {
    echo "::notice::memory $1: $(($(ps -o rss= -p "$(pgrep -f "$program" | head -1)") / 1024)) MB"
}
ends() {
    for _ in $(seq 15); do
        runs || return 0
        sleep 1
    done
    return 1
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
expect_windows 1 "after it was opened"
memory "with a window"

open -a "$app" "$video" || fail "Sabiko couldn't be given a video"
sleep 8
runs || fail "Sabiko ended when it played a video"
picture video
memory "with a video"
grep -iE "couldn't|can't|failed|mpv" "$to/log.txt" | head -5 | cut -c1-300 | sed 's/^/::notice::it said: /'

# As long as it isn't to keep running, it's done without its window.
close_window
ends || fail "Sabiko didn't end with its window"

sqlite3 "$data/sabiko.db" \
    "insert or replace into kv (key, value) values ('settings', '{\"desktop\": {\"keepRunning\": true}}')" ||
    fail "Sabiko's settings couldn't be written"
start "$app" || fail "Sabiko couldn't be opened again"
sleep 8
runs || fail "Sabiko ended when it was to keep running"
for time in first second; do
    close_window
    sleep 5
    runs || fail "Sabiko ended with its window, the $time time"
    picture "closed-$time"
    expect_windows 0 "after it was closed the $time time"
    memory "without a window, the $time time"
    # What a click in the Dock does, too.
    open "$app"
    sleep 6
    runs || fail "Sabiko ended when it came back the $time time"
    picture "back-$time"
    expect_windows 1 "after it came back the $time time"
    memory "with a window again, the $time time"
done

ask 'tell application id "app.sabiko.desktop" to quit'
ends || fail "Sabiko didn't quit when it was asked to"
echo "::notice::Sabiko opened, played, came back and quit"
