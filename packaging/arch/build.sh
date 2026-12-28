#!/bin/bash
# Builds Sabiko from this checkout and installs it: ./packaging/arch/build.sh
#
# It leaves out what makes a release smaller and a little faster, as that takes
# most of the time; --full does it like a release. What was built stays in
# packaging/arch/src, so the next time only what changed is built.
set -euo pipefail

cd "$(dirname "$(realpath "$0")")"
case "${1:-}" in
    '')
        export CARGO_PROFILE_RELEASE_LTO=off CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16
        ;;
    --full) ;;
    *)
        echo "Usage: $0 [--full]" >&2
        exit 1
        ;;
esac
if [ "$(id -u)" = 0 ]; then
    echo "Run it without sudo: it asks for your password when it installs." >&2
    exit 1
fi
# -s gets what's missing to build it, -i installs it.
exec makepkg -sif --nocheck
