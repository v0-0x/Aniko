#!/bin/sh
# Stands in for mpv when Sabiko runs ani-cli: records its arguments, one per
# line, instead of playing.
for arg in "$@"; do
	printf '%s' "$arg" | tr '\n' ' '
	printf '\n'
done >"${SABIKO_DUMP_DIR:?}/player.txt"
