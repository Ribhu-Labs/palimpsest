#!/usr/bin/env bash
# A13 and rule 3: the core never depends on Godot, directly or through another
# crate, on any platform or with any feature. Rule 4: nothing the core ships
# uses `rand`, whose output changes between versions; proptest, a
# dev-dependency, does. Compares crate names only, never paths.
set -euo pipefail

cd "$(dirname "$0")/.."

# <edge kinds> <regex>: the crates in the core's tree whose name matches.
crates() {
    local tree
    tree="$(cargo tree --locked -p palimpsest-core -e "$1" --target all --all-features --prefix none)" || {
        echo "check-core-deps: cargo tree failed, so nothing was checked" >&2
        return 1
    }
    awk -v re="$2" 'tolower($1) ~ re { print $1, $2 }' <<<"$tree" | sort -u
}

godot="$(crates normal,build,dev 'godot|gdext')"
rand="$(crates normal,build '^rand(_.*)?$')"

if [ -n "$godot" ]; then
    echo "check-core-deps: the core depends on Godot (rule 3):" >&2
    echo "$godot" >&2
fi
if [ -n "$rand" ]; then
    echo "check-core-deps: the core depends on rand (rule 4):" >&2
    echo "$rand" >&2
fi
[ -z "$godot$rand" ] || exit 1
echo "check-core-deps: no Godot crate and no rand in the core's tree"
