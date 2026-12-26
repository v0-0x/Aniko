#!/bin/sh
# Stands in for fzf, rofi and dmenu when Sabiko runs ani-cli: records what the
# menu offers and chooses nothing.
prompt=""
while [ $# -gt 0 ]; do
	case "$1" in
		--prompt | -p) shift; prompt="$1" ;;
		--prompt=*) prompt="${1#--prompt=}" ;;
	esac
	[ $# -gt 0 ] && shift
done
# "Playing episode 1 of <title>... " is the menu shown after playing. It comes
# first: the title in it can be anything.
case "$prompt" in
	*laying*) kind=control ;;
	*nime*) kind=anime ;;
	*pisode*) kind=episodes ;;
	*) kind=other ;;
esac
cat >"${SABIKO_DUMP_DIR:?}/$kind.txt"
exit 1
