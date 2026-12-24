#!/usr/bin/env bash
# A13 and rule 3: the core never depends on Godot, directly or through another
# crate, on any platform or with any feature. Rule 4: nothing the core ships
# uses a crate for random numbers, whose output changes between versions or
# runs; proptest, a dev-dependency, does. The bans never see a registry crate's
# code, and a helper crate opens ways around the gate's searches, so what the
# core ships depends directly on the crates listed here and on no other.
# Compares crate names and sources, never the core's own path.
# The gate runs this with its environment cut; this does not cut it (ADR 0002, D14).
set -euo pipefail

cd "$(dirname "$0")/.."

# The pins of ADR 0002, D2, that milestone 1 gives the core. A new one lands in
# a PR of its own first (docs/verification.md, "Changing a gate step or its
# configuration").
allowed="libm serde serde_json toml"

# <edge kinds> <awk condition> [cargo tree argument...]: the crates in the core's
# tree that match. One that is not from crates.io shows its source.
crates() {
    local tree edges="$1" condition="$2"
    shift 2
    tree="$(cargo tree --locked -p palimpsest-core -e "$edges" --target all --all-features --prefix none "$@")" || {
        echo "check-core-deps: cargo tree failed, so nothing was checked" >&2
        return 1
    }
    # The marks for a proc macro and for a repeated crate are not a source.
    awk -v allowed=" $allowed " '{ sub(/ \(proc-macro\)/, ""); sub(/ \(\*\)$/, "") } '"$condition" <<<"$tree" | sort -u
}

godot="$(crates normal,build,dev 'tolower($1) ~ /godot|gdext/')"
random="$(crates normal,build 'tolower($1) ~ /^(rand(_.*)?|getrandom|fastrand)$/')"
# Line 1 is the core itself. A crate from crates.io is a name and a version only.
direct="$(crates normal,build 'NR > 1 && (!index(allowed, " " $1 " ") || NF != 2)' --depth 1)"

if [ -n "$godot" ]; then
    echo "check-core-deps: the core depends on Godot (rule 3):" >&2
    echo "$godot" >&2
fi
if [ -n "$random" ]; then
    echo "check-core-deps: the core depends on a crate for random numbers (rule 4):" >&2
    echo "$random" >&2
fi
if [ -n "$direct" ]; then
    echo "check-core-deps: the core may depend directly only on these crates, from crates.io: $allowed (rule 4). Not allowed:" >&2
    echo "$direct" >&2
fi
[ -z "$godot$random$direct" ] || exit 1
echo "check-core-deps: no Godot crate, no crate for random numbers, and no direct dependency that is not on the list"
