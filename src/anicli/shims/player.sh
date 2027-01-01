#!/bin/sh
# Stands in for mpv when Aniko runs ani-cli: records its arguments, one per
# line, instead of playing.
for arg in "$@"; do
	printf '%s' "$arg" | tr '\n' ' '
	printf '\n'
done >"${ANIKO_DUMP_DIR:?}/player.txt"
