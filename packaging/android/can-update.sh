#!/bin/bash
# Whether Android takes an app for a newer version of another:
#   can-update.sh OLD.apk NEW.apk
# They need the same name and keys, and the new one the higher number.
set -euo pipefail

tools=$(ls -d "$ANDROID_HOME"/build-tools/* | sort -V | tail -1)
name() { "$tools/aapt2" dump badging "$1" | sed -n "s/^package: name='\([^']*\)'.*/\1/p"; }
number() { "$tools/aapt2" dump badging "$1" | sed -n "s/^package: .*versionCode='\([0-9]*\)'.*/\1/p"; }
keys() { "$tools/apksigner" lineage --in "$1" --print-certs 2> /dev/null | grep 'SHA-256 digest'; }

fail() {
    echo "::error::$(basename "$2") can't replace $(basename "$1"): $3"
    exit 1
}
[ "$(name "$1")" = "$(name "$2")" ] || fail "$@" "it has another name"
[ "$(number "$1")" -lt "$(number "$2")" ] || fail "$@" "$(number "$2") isn't after $(number "$1")"
[ "$(keys "$1")" = "$(keys "$2")" ] || fail "$@" "it has other keys"
echo "::notice::$(basename "$2") can replace $(basename "$1")"
