#!/usr/bin/env bash
# Self-test for scripts/base-gate.sh, run by the gate. The base gate keeps the
# other checks honest, so it is checked too. Each case builds a base branch and
# a change in a temporary directory, runs the base gate, and checks the result.
set -uo pipefail

base_gate="$(cd "$(dirname "$0")" && pwd)/base-gate.sh"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
r="$tmp/repo"
failed=0

# The base branch has one acceptance test, a gate that runs it, and one golden
# file. Like cargo, the gate passes when the test is missing: a test that is
# not there does not run. The change starts as a copy of the base branch.
setup() {
    rm -rf "$r"
    mkdir -p "$r/.base/scripts" "$r/.base/core/src" "$r/.base/core/tests/acceptance" "$r/.base/golden"
    printf '#!/usr/bin/env bash\n[ ! -e core/tests/acceptance/expected ] || cmp -s core/src/value core/tests/acceptance/expected\n' > "$r/.base/scripts/gate.sh"
    chmod +x "$r/.base/scripts/gate.sh"
    echo 42 > "$r/.base/core/src/value"
    echo 42 > "$r/.base/core/tests/acceptance/expected"
    echo 'terrain v1 0a1b' > "$r/.base/golden/hashes"
    cp -a "$r/.base/scripts" "$r/.base/core" "$r/.base/golden" "$r/"
}

# [ci=<value of CI>] expect <exit code> <case> [<text the error output must contain>]
expect() {
    local out got
    out="$(cd "$r" && CI="${ci-true}" "$base_gate" .base 2>&1 >/dev/null)"
    got=$?
    if [ "$got" -eq "$1" ] && { [ -z "${3:-}" ] || grep -qF -- "$3" <<<"$out"; }; then
        echo "ok: $2"
    else
        echo "FAIL: $2 (exit $got, expected $1) ${out}" >&2
        failed=1
    fi
}

setup
expect 0 "an unchanged change passes"

setup
echo 'terrain v2 9f8e' >> "$r/golden/hashes"
expect 0 "a golden line added passes"

setup
echo 'terrain v1 ffff' > "$r/golden/hashes"
expect 1 "a golden line changed fails" "append-only"

setup
rm "$r/golden/hashes"
expect 1 "a golden file deleted fails" "was deleted"

setup
echo 41 > "$r/core/src/value"
echo 41 > "$r/core/tests/acceptance/expected"
expect 1 "broken code with its acceptance test edited to match fails"

setup
echo 41 > "$r/core/src/value"
rm -rf "$r/core/tests"
expect 1 "broken code with its acceptance tests deleted fails"

setup
echo 41 > "$r/core/src/value"
printf '#!/usr/bin/env bash\nexit 0\n' > "$r/scripts/gate.sh"
expect 1 "broken code with its own gate weakened fails"

setup
echo 'new check' > "$r/core/tests/acceptance/new"
echo 'echo one more step' >> "$r/scripts/gate.sh"
expect 0 "a new acceptance test and a new gate step pass"

setup
rm -rf "$r/core"
expect 1 "removing the home of acceptance tests fails" "is gone"

setup
ci='' expect 2 "outside CI it refuses" "CI only"

exit "$failed"
