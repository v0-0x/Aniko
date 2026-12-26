#!/bin/bash
# Starts only Sabiko's program on the device that adb reaches, and asks it for
# its page:
#   try-program.sh FOLDER_WITH_LIBSABIKO.SO
set -euo pipefail

there=/data/local/tmp/sabiko
adb shell "rm -rf $there; mkdir -p $there/data"
adb push "$1/libsabiko.so" $there/ > /dev/null
adb shell "chmod 755 $there/libsabiko.so"
adb shell "cd $there && HOME=$there TMPDIR=$there SABIKO_DATA_DIR=$there/data ./libsabiko.so serve --port 43311" > said.txt 2>&1 &
program=$!
trap 'kill $program 2> /dev/null || true; rm -f said.txt' EXIT
adb forward tcp:43399 tcp:43311 > /dev/null
for _ in $(seq 30); do
    if curl -fs -m 5 http://127.0.0.1:43399/api/status > /dev/null; then
        echo "::notice::the program runs on Android $(adb shell getprop ro.build.version.release | tr -d '\r')"
        exit 0
    fi
    kill -0 $program 2> /dev/null || break
    sleep 1
done
echo "::error::the program doesn't answer: $(head -c 600 said.txt | tr '\n' ' ')"
exit 1
