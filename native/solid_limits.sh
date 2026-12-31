#!/bin/sh
# The 20 x 10 x 6 box has volume 1200 and two opposite faces of area 200.
set -eu
mesh=$1
box=$2
dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT

check() {
    # Expected error (empty for success), total volume, body volume,
    # bottom area and top area.
    echo "Checking volumes $2, $3 and areas $4, $5"
    sides="plane 60 0 0 0 0 10 6 plane 60 20 0 0 20 10 6"
    sides="$sides plane 120 0 0 0 20 0 6 plane 120 0 10 0 20 10 6"
    status=0
    "$mesh" --check-solids 1 6 "$2" "6 $3 0 0 0 20 10 6" \
        "$sides plane $4 0 0 0 20 10 0 plane $5 0 0 6 20 10 6" "$box" \
        >"$dir/out" 2>"$dir/err" || status=$?
    if [ -z "$1" ]; then
        test "$status" = 0
        cmp "$dir/reference" "$dir/out"
    else
        test "$status" = 1
        test ! -s "$dir/out"
        test "$(cat "$dir/err")" = "$1"
    fi
}

"$mesh" --check-solids 1 6 "$box" >"$dir/reference"
test -s "$dir/reference"
volume="Converted volume disagrees with the saved solid."
area="Converted face disagrees with saved area."

# Both signs, just inside (9 ppm) and outside (11 ppm) the 10 ppm limit.
check "" 1200.0108 1199.9892 200.0018 199.9982
check "" 1199.9892 1200.0108 199.9982 200.0018
for bad in 1200.0132 1199.9868; do
    check "$volume" "$bad" 1200 200 200
    check "$volume" 1200 "$bad" 200 200
done
# Equal and opposite errors cancel in the total area.
check "$area" 1200 1200 200.0022 199.9978
check "$area" 1200 1200 199.9978 200.0022
# Also reject a mismatch in the very last record, without partial output.
check "$area" 1200 1200 200 200.0022
