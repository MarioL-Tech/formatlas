#!/bin/sh
set -eu
dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
mkfifo "$dir/tab" "$dir/placements"
"$1" --watch --freecad "$dir" <"$dir/tab" &
helper=$!
exec 3>"$dir/tab"
# Opening the second writer waits until the helper starts its import.
# Keep that input blocked: only closing the tab can release the helper.
exec 4>"$dir/placements"
exec 3>&-
status=0
wait "$helper" || status=$?
test "$status" = 1
