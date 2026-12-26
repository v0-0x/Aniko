#!/bin/bash
# Runs a command while an emulated device is on, and turns it off after:
#   emulator.sh DEVICE COMMAND [ARGUMENTS]
set -euo pipefail

device=$1
shift
log=$(mktemp)
# It would want 7 GB for what's installed.
settings=$ANDROID_AVD_HOME/$device.avd/config.ini
sed -i '/^disk.dataPartition.size/d' "$settings"
echo 'disk.dataPartition.size=2G' >> "$settings"
emulator -avd "$device" -no-window -no-audio -no-boot-anim -no-snapshot -no-metrics -gpu swiftshader_indirect -memory 3072 > "$log" 2>&1 &
emulator=$!
end() {
    adb emu kill > /dev/null 2>&1 || true
    wait $emulator || true
    rm -f "$log"
}
trap end EXIT

for _ in $(seq 120); do
    [ "$(timeout 5 adb shell getprop sys.boot_completed 2> /dev/null | tr -d '\r')" = 1 ] && is_on=1 && break
    kill -0 $emulator 2> /dev/null || break
    sleep 2
done
if [ -z "${is_on:-}" ]; then
    echo "::error::$device doesn't start"
    tail -40 "$log" | cut -c1-300 | sed 's/^/::notice::/'
    exit 1
fi
sleep 5
adb shell input keyevent 82
"$@"
