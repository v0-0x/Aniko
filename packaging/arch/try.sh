#!/bin/bash
# Installs the package on an Arch that has nothing for it yet, and uses Sabiko
# like a user would, on a screen that isn't there:
#   packaging/arch/try.sh PACKAGE FOLDER
# It opens its window, plays a video, is installed anew while it runs like an
# update does, and ends with its window. FOLDER gets pictures and what it said.
# As root, on a computer that's only for this.
set -uo pipefail

package=$1 to=$2
mkdir -p "$to"
to=$(cd "$to" && pwd)
export DISPLAY=:77 LIBGL_ALWAYS_SOFTWARE=1

picture() { import -window root "$to/$1.png" || echo "::notice::no picture of $1"; }
runs() { pgrep -x sabiko >/dev/null; }
fail() {
    echo "::error::$1"
    picture failed
    tail -40 "$to/log.txt" | cut -c1-600 | sed 's/^/::notice::/'
    exit 1
}
memory() {
    echo "::notice::memory $1: $(($(ps -o rss= -C sabiko | head -1) / 1024)) MB"
}
start() {
    runuser -u tester -- env HOME=/home/tester XDG_RUNTIME_DIR=/home/tester/run dbus-run-session sabiko "$@"
}
packages() {
    pacman "$@" --noconfirm >pacman.txt 2>&1 || {
        tail -20 pacman.txt | sed 's/^/::error::/'
        exit 1
    }
}

packages -Syu --needed
packages -U "$package"
! ldd /usr/bin/sabiko | grep "not found" || fail "Libraries are missing"
# What only this needs, after the package brought all that Sabiko needs.
packages -S --needed xorg-server-xvfb openbox xdotool imagemagick mesa ffmpeg

useradd -m tester
install -d -o tester -m 700 /home/tester/run
video="/home/tester/Sabiko test 01.mkv"
printf '1\n00:00:00,500 --> 00:00:50,000\nSubtitles are here\n' >subtitles.srt
ffmpeg -v error -y -f lavfi -i testsrc2=size=1280x720:rate=24 -f lavfi -i sine=440 -i subtitles.srt \
    -t 50 -c:v libx264 -pix_fmt yuv420p -c:a aac -c:s srt "$video"
Xvfb :77 -screen 0 1280x800x24 +extension GLX >/dev/null 2>&1 &
sleep 2
# It's what closes windows.
openbox >/dev/null 2>&1 &
sleep 1

start >"$to/log.txt" 2>&1 &
for _ in $(seq 30); do
    sleep 1
    window=$(xdotool search --name '^Sabiko$' | head -1)
    [ -n "$window" ] && break
done
[ -n "$window" ] || fail "Sabiko opened no window"
sleep 6
runs || fail "Sabiko ended by itself"
picture window
memory "with a window"

# The one that runs gets it.
start "$video" >>"$to/log.txt" 2>&1
sleep 8
picture video
sleep 3
picture later
runs || fail "Sabiko ended when it played a video"
memory "with a video"
changed=$(compare -metric AE "$to/video.png" "$to/later.png" null: 2>&1 | cut -d' ' -f1)
echo "::notice::points that changed in three seconds: $changed"
awk -v changed="$changed" 'BEGIN { exit !(changed > 50000) }' || fail "The video doesn't play"

packages -U "$package"
sleep 1
runs || fail "Sabiko ended when it was updated"

xdotool windowquit "$window"
for _ in $(seq 15); do
    runs || {
        echo "::notice::It was installed, opened, played a video, was updated and ended"
        exit 0
    }
    sleep 1
done
fail "Sabiko didn't end with its window"
