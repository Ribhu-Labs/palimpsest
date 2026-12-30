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
# not there does not run. Unlike scripts/gate.sh, it sources .env. It fails if
# the base checkout is still in the tree it judges. The base checkout's .git
# holds refs whose names look like golden data and acceptance tests. The change
# starts as a copy of the base branch, in a git repository that ignores .env and
# .base, so a case that commits one of them adds it itself.
setup() {
    rm -rf "$r"
    mkdir -p "$r/.base/scripts" "$r/.base/core/src" "$r/.base/core/tests/acceptance" "$r/.base/golden"
    mkdir -p "$r/.base/.git/refs/heads/golden" "$r/.base/.git/refs/heads/fix/tests/acceptance"
    echo 0a1b > "$r/.base/.git/refs/heads/golden/old"
    cat > "$r/.base/scripts/gate.sh" <<'EOF'
#!/usr/bin/env bash
if [ -f .env ]; then . ./.env; fi
[ ! -e .base ] || exit 1
for e in */tests/acceptance/expected; do
    [ ! -e "$e" ] || cmp -s "${e%/tests/*}/src/value" "$e" || exit 1
done
EOF
    chmod +x "$r/.base/scripts/gate.sh"
    echo 42 > "$r/.base/core/src/value"
    echo 42 > "$r/.base/core/tests/acceptance/expected"
    echo 'terrain v1 0a1b' > "$r/.base/golden/hashes"
    cp -a "$r/.base/scripts" "$r/.base/core" "$r/.base/golden" "$r/"
    git -C "$r" init -q
    printf '.env\n.base\n' > "$r/.git/info/exclude"
}

# [ci=<value of CI>] expect <exit code> <case> [<text the error output must contain>]
expect() {
    local out got
    # The change as CI checks it out: in git's index. A path that a case added
    # and then removed from the tree stays there.
    [ ! -d "$r/.git" ] || git -C "$r" add --ignore-removal .
    out="$(cd "$r" && CI="${ci-true}" "$base_gate" .base 2>&1 >/dev/null)"
    got=$?
    if [ "$got" -eq "$1" ] && { [ -z "${3:-}" ] || grep -qF -- "$3" <<<"$out"; }; then
        echo "ok: $2"
    else
        echo "FAIL: $2 (exit $got, expected $1) ${out}" >&2
        failed=1
    fi
}

# <case>: the change's own gate passes, and then the base gate, as in CI.
lands() {
    rm -rf "$tmp/base"
    mv "$r/.base" "$tmp/base"
    if ! (cd "$r" && scripts/gate.sh) >/dev/null 2>&1; then
        echo "FAIL: $1 (its own gate fails)" >&2
        failed=1
    fi
    mv "$tmp/base" "$r/.base"
    expect 0 "$1"
}

# <commands>: runs them in the base branch and in the change.
in_both() {
    (cd "$r/.base" && eval "$1")
    (cd "$r" && eval "$1")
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
mkdir "$r/.base/core/golden" "$r/core/golden"
echo 'rivers v1 0a1b' > "$r/.base/core/golden/hashes"
echo 'rivers v1 ffff' > "$r/core/golden/hashes"
expect 1 "a line changed in a nested golden/ directory fails" "core/golden/hashes changed"

# diff compares a file with a NUL byte as binary, and prints no lines for it.
setup
mkdir "$r/.base/golden/saves" "$r/golden/saves"
printf 'save\0v1\n' > "$r/.base/golden/saves/v1"
printf 'save\0v2\n' > "$r/golden/saves/v1"
expect 1 "a binary golden file changed fails" "golden/saves/v1 changed"

# On a file this size and this repetitive, diff without -d gives up on the
# smallest difference and reports kept lines as lost.
setup
x=1
for ((i = 0; i < 30000; i++)); do
    ((x = (x * 1103515245 + 12345) % 2147483648, y = x >> 16))
    echo "$((y % 3))" >&3
    ((y & 8)) || echo "$((y % 3))"
done > "$r/.base/golden/large" 3> "$r/golden/large"
expect 0 "lines added throughout a large golden file pass"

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

# find lists the two crates in no fixed order, so each is broken in turn.
for broken in core client; do
    setup
    cp -a "$r/.base/core" "$r/.base/client"
    cp -a "$r/core" "$r/client"
    echo 41 > "$r/$broken/src/value"
    echo 41 > "$r/$broken/tests/acceptance/expected"
    expect 1 "two crates with acceptance tests, $broken broken and its test edited, fails"
done

setup
echo 41 > "$r/core/src/value"
echo 41 > "$r/core/tests/acceptance/expected"
echo 'exit 0' > "$r/.env"
expect 1 "broken code with a .env that ends the gate fails" "not committed"

# The change's own gate, here one that sources .env, runs first, and .env can delete itself.
setup
echo 'rm .env' > "$r/.env"
git -C "$r" add -f .env && rm "$r/.env"
expect 1 "a committed .env that is gone from the tree fails" "a new branch without that commit"

setup
touch "$r/core/.env"
git -C "$r" add -f core/.env
expect 1 "a committed .env in a directory fails" "core/.env"

# With core.quotePath on, git writes a path with a byte above 127 in quotes, so its line ends with .env".
setup
git -C "$r" config core.quotePath true
mkdir "$r/core/"$'caf\303\251'
touch "$r/core/"$'caf\303\251/.env'
git -C "$r" add -f core
expect 1 "a committed .env in a directory whose name git quotes fails" '/.env"'

# Without this locale the next two cases run in C, where grep reads a line with a byte above 127 as text.
if [ "$(LC_ALL=C.UTF-8 locale charmap 2>/dev/null)" != UTF-8 ]; then
    echo "FAIL: C.UTF-8 is not a UTF-8 locale of this host, so the next two cases do not test what they say" >&2
    failed=1
fi

# With core.quotePath off, git writes a byte above 127 as it is, and in a UTF-8
# locale grep prints no match from a line with a byte that is not valid UTF-8.
setup
git -C "$r" config core.quotePath false
mkdir "$r/core/"$'bad\377'
touch "$r/core/"$'bad\377/.env'
git -C "$r" add -f core
LC_ALL=C.UTF-8 expect 1 "a committed .env in a directory whose name is not valid UTF-8 fails" 'bad\377/.env"'

setup
git -C "$r" config core.quotePath false
mkdir "$r/core/"$'bad\377'
ln -s ../src/value "$r/core/"$'bad\377/link'
git -C "$r" add -f core
LC_ALL=C.UTF-8 expect 1 "a committed symlink in a directory whose name is not valid UTF-8 fails" 'bad\377/link"'

setup
touch "$r/core/a.env" "$r/core/.env.local"
git -C "$r" add -f core
expect 0 "a committed a.env and .env.local in a directory pass"

# CI puts the base checkout in .base, inside the tree the change controls. A
# symlink into it makes the base gate compare the base branch with itself.
for link in scripts scripts/gate.sh golden golden/hashes core/tests/acceptance core/tests/acceptance/expected; do
    setup
    echo 41 > "$r/core/src/value"
    rm -rf "${r:?}/$link"
    ln -sr "$r/.base/$link" "$r/$link"
    expect 1 "broken code with $link a symlink into the base checkout fails" "symlink"
done

# find does not follow a symlink it is given as its start.
setup
echo 41 > "$r/core/src/value"
echo 41 > "$r/core/tests/acceptance/expected"
echo 'terrain v1 ffff' > "$r/golden/hashes"
mv "$r/.base" "$r/elsewhere"
ln -s elsewhere "$r/.base"
git -C "$r" add -f .base
expect 1 "broken code with .base a symlink fails" "symlink"

setup
ln -s elsewhere "$r/link"
git -C "$r" add link && rm "$r/link"
expect 1 "a committed symlink that is gone from the tree fails" "symlink"

setup
rm -rf "$r/.git"
expect 2 "a change whose git index cannot be read fails" "git index"

# docs/verification.md, "Changing an acceptance test on main": the first PR
# removes the old test, the second changes the code and adds the new test.
setup
rm -rf "$r/core/tests"
lands "an acceptance test removed from working code passes"

setup
rm -rf "$r/.base/core/tests"
echo 43 > "$r/core/src/value"
echo 43 > "$r/core/tests/acceptance/expected"
lands "code changed with a new test, once the old one is off the base branch, passes"

# The same section: main keeps another acceptance test in the directory, and a file
# outside it needs the test that changes, as a session that extends one does.
outside() {
    setup
    in_both 'echo other > core/tests/acceptance/other; touch core/tests/outside
        echo "[ ! -e core/tests/outside ] || [ -f core/tests/acceptance/expected ] || { echo outside lacks its test >&2; exit 1; }" >> scripts/gate.sh'
}

outside
rm "$r/core/tests/acceptance/expected" "$r/core/tests/outside"
lands "a test that an outside file needs, first PR: the test and the file go, passes"

# <commands>: the base branch after the first PR, and a second PR, to which the commands add.
second() {
    outside
    in_both 'rm core/tests/acceptance/expected core/tests/outside'
    echo 43 > "$r/core/src/value"
    echo 43 > "$r/core/tests/acceptance/expected"
    (cd "$r" && eval "$1")
}

second 'touch core/tests/outside'
expect 1 "a test that an outside file needs, the file back in the second PR fails" "outside lacks its test"

second ''
lands "a test that an outside file needs, second PR: the code and the new test come, passes"

outside
in_both 'echo 43 > core/src/value; echo 43 > core/tests/acceptance/expected; rm core/tests/outside'
touch "$r/core/tests/outside"
lands "a test that an outside file needs, third PR: the file comes back, passes"

# docs/verification.md, "Changing a gate step or its configuration": a licence
# list that has to grow before the code can use a new licence.
licences() {
    setup
    in_both 'echo MIT > scripts/allowed; echo MIT > core/licence
        echo "grep -qxFf scripts/allowed core/licence || exit 1" >> scripts/gate.sh'
}

licences
echo Zlib >> "$r/scripts/allowed"
echo Zlib > "$r/core/licence"
expect 1 "a check loosened together with the code that needs it fails"

licences
echo Zlib >> "$r/scripts/allowed"
lands "loosening a check, first PR: only the check changes, passes"

licences
in_both 'echo Zlib >> scripts/allowed'
echo Zlib > "$r/core/licence"
lands "loosening a check, second PR: the code uses it, passes"

# The same section: a gate step names a crate, and the crate is renamed.
old='grep -qx ok tool/status || exit 1'
either='if [ -d kit ]; then c=kit; else c=tool; fi; grep -qx ok "$c/status" || exit 1'
new='grep -qx ok kit/status || exit 1'
# <crate on base> <step on base> <crate in the change> <step in the change>
rename() {
    setup
    mkdir "$r/.base/$1" "$r/$3"
    echo ok > "$r/.base/$1/status"
    echo ok > "$r/$3/status"
    echo "$2" >> "$r/.base/scripts/gate.sh"
    echo "$4" >> "$r/scripts/gate.sh"
}

rename tool "$old" kit "$new"
expect 1 "a crate renamed together with its gate step fails"

rename tool "$old" tool "$either"
lands "renaming a crate, first PR: the step accepts both names, passes"

rename tool "$either" kit "$either"
lands "renaming a crate, second PR: the crate is renamed, passes"

rename kit "$either" kit "$new"
lands "renaming a crate, third PR: the step accepts only the new name, passes"

setup
echo 'new check' > "$r/core/tests/acceptance/new"
echo 'echo one more step' >> "$r/scripts/gate.sh"
expect 0 "a new acceptance test and a new gate step pass"

setup
rm -rf "$r/core"
expect 1 "removing the home of acceptance tests fails" "is gone"

setup
rm -rf "$r/.base"
expect 2 "a missing base checkout fails" "no base branch checkout"

# A file where the tests' parent directory was: the restore cannot succeed.
setup
echo 41 > "$r/core/src/value"
rm -rf "$r/core/tests"
touch "$r/core/tests"
expect 2 "broken code whose acceptance tests cannot be put back fails" "could not restore"

setup
ci='' expect 2 "outside CI it refuses" "CI only"

exit "$failed"
