#!/bin/bash
# Runs a command while an emulated device is on, and turns it off after:
#   emulator.sh DEVICE COMMAND [ARGUMENTS]
set -euo pipefail

device=$1
shift
log=$(mktemp)
adb start-server
emulator -accel-check || true
emulator -avd "$device" -no-window -no-audio -no-boot-anim -no-snapshot -no-metrics -gpu swiftshader_indirect -memory 2048 > "$log" 2>&1 &
emulator=$!
end() {
    timeout 10 adb emu kill > /dev/null 2>&1 || true
    # Some don't end when they're asked.
    timeout 20 tail --pid=$emulator -f /dev/null || kill -9 $emulator 2> /dev/null || true
    rm -f "$log"
}
trap end EXIT

ask() {
    timeout 10 adb shell "$@" 2>&1 | tr -d '\r' || true
}
started=$SECONDS
said=
while [ $((SECONDS - started)) -lt 420 ]; do
    booted=$(ask getprop sys.boot_completed)
    [ "$booted" = 1 ] && break
    kill -0 $emulator 2> /dev/null || break
    # How far it is, whenever that changes.
    state="$(adb devices | sed -n 2p) ${booted:-starting}"
    [ "$state" = "$said" ] || echo "$((SECONDS - started)) s: $state"
    said=$state
    sleep 2
done
if [ "${booted:-}" != 1 ]; then
    echo "::error::$device doesn't start"
    tail -40 "$log" | cut -c1-300 | sed 's/^/::notice::/'
    timeout 10 adb logcat -d -t 200 -v brief "*:W" 2>&1 | tail -80 || true
    exit 1
fi
echo "$device is on after $((SECONDS - started)) seconds"
sleep 5
ask input keyevent 82
"$@"
