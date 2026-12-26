#!/bin/sh
# A stand-in for ani-cli 5 in Sabiko's tests. It behaves like it where Sabiko
# depends on it: how a query is put together, the menus (skipped for a list
# with one entry), -S, -e, -q, --dub, and how the player is started. Its anime
# come from the "catalogue" file next to it, one per line:
#
#   title <TAB> number of episodes [<TAB> modes there are sources for]

die() {
	printf '\33[2K\r\033[1;31m%s\033[0m\n' "$*" >&2
	exit 1
}

# $1 = prompt. Reads "number<TAB>title" or "number" lines, prints one's number.
choose() {
	_list=$(cat)
	[ "$(printf '%s\n' "$_list" | wc -l)" -eq 1 ] && {
		printf '%s' "$_list" | cut -f 1
		return
	}
	printf '%s\n' "$_list" | tr '\t' ' ' | fzf --reverse --cycle --prompt "$1" | cut -d ' ' -f 1
}

mode=sub quality=best query="" index="" episode=""
while [ $# -gt 0 ]; do
	case "$1" in
		-q) quality=$2; shift ;;
		-S) index=$2; shift ;;
		-e) episode=$2; shift ;;
		--dub) mode=dub ;;
		--exit-after-play) ;;
		-*) die "Unknown option $1" ;;
		*) query="$query $1" ;;
	esac
	shift
done
echo "Checking dependencies..."
case "$query" in *[][{}\&#%?]*) die "Connection error" ;; esac

catalogue="${0%/*}/catalogue"
found=$(cat "$catalogue")
for word in $query; do
	found=$(printf '%s\n' "$found" | grep -i -F -- "$word") || die "No results found!"
done
[ -n "$index" ] || index=$(printf '%s\n' "$found" | cut -f 1 | nl -w 2 | choose "Select anime: ")
index=$(printf '%s' "$index" | tr -d ' ')
[ -n "$index" ] || die "Invalid anime selection"
line=$(printf '%s\n' "$found" | sed -n "${index}p")
title=$(printf '%s' "$line" | cut -f 1)
count=$(printf '%s' "$line" | cut -f 2)
modes=$(printf '%s' "$line" | cut -f 3)

[ -n "$episode" ] || episode=$(seq "$count" | choose "Select episode: ")
[ -n "$episode" ] || die "Invalid episode selection"
seq "$count" | grep -qx "$episode" || die "Invalid episode!"
case " ${modes:-sub dub} " in *" $mode "*) ;; *) die "No sources found for $mode!" ;; esac
[ "$quality" = best ] && quality=1080

"$ANI_CLI_PLAYER" --referrer="https://embed.example/" \
	--sub-file="https://subs.example/$episode.vtt" \
	--force-media-title="$title Episode $episode" \
	"https://cdn.example/$mode/$index/ep$episode/$quality.m3u8"
