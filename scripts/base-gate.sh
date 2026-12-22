#!/usr/bin/env bash
# Runs the base branch's checks against a change, so that broken code does not
# pass just because the change edited scripts/ or an acceptance test. What it
# does not cover is in docs/verification.md, "Keep the checks honest".
#
# CI runs the base branch's copy of this script from the repository root, with
# the base branch checked out at $1. It:
#   - fails if a file under a golden/ directory was deleted, or lost or changed
#     a line: golden data is append-only;
#   - fails if the change has a .env: scripts/gate.sh sources it;
#   - fails if the change commits a symlink: one that points into the base
#     checkout would have the base branch compared with itself;
#   - if the change touched scripts/ or any tests/acceptance/ directory, puts
#     back the base branch's versions of them and runs the base branch's gate
#     against the change.
# It rewrites the working tree, so it runs in CI only.
set -uo pipefail

base="${1:?usage: scripts/base-gate.sh <base branch checkout>}"
if [ "${CI:-}" != true ]; then
    echo "base-gate: CI only: it replaces scripts/ and the acceptance tests in this tree. docs/verification.md says how to reproduce a failure." >&2
    exit 2
fi
if [ ! -f "$base/scripts/gate.sh" ]; then
    echo "base-gate: no base branch checkout at $base; run from the repository root" >&2
    exit 2
fi

# What the change commits comes from git's index, not from the tree: the change's
# own gate ran first, and may have removed a file or a link it had used.
if ! index="$(git ls-files -s)"; then
    echo "base-gate: cannot read the change's git index" >&2
    exit 2
fi

fail=0

if links="$(grep '^120000 ' <<<"$index")"; then
    echo "base-gate: the change commits a symlink, which can redirect a check; commit the file itself:" >&2
    echo "$links" >&2
    fail=1
fi

if [ -f .env ] || grep -q $'\t\\.env$' <<<"$index"; then
    echo "base-gate: the change has a .env, which scripts/gate.sh would source; remove it" >&2
    fail=1
fi

while IFS= read -r -d '' f; do
    rel="${f#"$base"/}"
    if [ ! -f "$rel" ]; then
        echo "base-gate: golden file $rel was deleted; golden data is append-only" >&2
        fail=1
    # Not `diff | grep -q`: under pipefail that takes diff's exit status.
    elif grep -q '^<' < <(diff -ad "$f" "$rel"); then
        echo "base-gate: golden file $rel changed or lost a line; golden data is append-only" >&2
        fail=1
    fi
done < <(find "$base" -path "$base/.git" -prune -o -type f -path '*/golden/*' -print0)

same=1
diff -rq "$base/scripts" scripts >/dev/null 2>&1 || same=0
acceptance=()
while IFS= read -r -d '' d; do
    rel="${d#"$base"/}"
    acceptance+=("$rel")
    home="$(dirname "$(dirname "$rel")")"
    if [ ! -d "$home" ]; then
        echo "base-gate: $home, which holds the acceptance tests $rel, is gone" >&2
        fail=1
    fi
    diff -rq "$d" "$rel" >/dev/null 2>&1 || same=0
done < <(find "$base" -path "$base/.git" -prune -o -type d -path '*/tests/acceptance' -print0)

[ "$fail" -eq 0 ] || exit 1

if [ "$same" -eq 1 ]; then
    echo "base-gate: scripts/ and the acceptance tests match the base branch, and the gate already ran them"
    exit 0
fi

for rel in scripts "${acceptance[@]}"; do
    { rm -rf "$rel" && mkdir -p "$(dirname "$rel")" && cp -a "$base/$rel" "$rel"; } || {
        echo "base-gate: could not restore $rel from the base branch" >&2
        exit 2
    }
done
rm -rf "$base"
echo "base-gate: running the base branch's gate and acceptance tests against this change"
exec scripts/gate.sh
