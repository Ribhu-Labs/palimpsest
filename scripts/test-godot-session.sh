#!/usr/bin/env bash
# Self-test for scripts/godot-session.sh, run by the gate with the pinned Godot: each case
# differs in one thing from a session that passes, and must fail with its own reason and
# no other. What the red sessions do is in godot/tests/judge/.
set -euo pipefail

cd "$(dirname "$0")/.."
empty="$(mktemp -d)"
trap 'rm -rf "$empty"' EXIT
failed=0

# <reason> <case> [argument of the runner...]
expect() {
    local reason="godot-session: $1" name="$2" rc=0
    shift 2
    out="$(scripts/godot-session.sh "$@" 2>&1)" || rc=$?
    if [ "$rc" -ne 0 ] && [ "$(grep -a '^godot-session: ' <<<"$out")" = "$reason" ]; then
        echo "ok: $name"
    else
        echo "$out" >&2
        echo "FAIL: $name (exit code $rc, expected the reason: $reason)" >&2
        failed=1
    fi
}

# <case>: the last run printed its reason and nothing else, so cargo did not start.
expect_no_build() {
    if [[ $out != *$'\n'* ]]; then
        echo "ok: $1, before the build"
    else
        echo "$out" >&2
        echo "FAIL: $1: something ran first" >&2
        failed=1
    fi
}

missing="Godot 4.8-stable is not installed; run scripts/ci-install.sh"
HOME="$empty" expect "$missing" "no Godot" res://tests/judge/no_sign.gd
expect_no_build "no Godot"
expect "res://tests/session_none.gd is no file of the project" "a path that is no file" res://tests/session_none.gd
expect_no_build "a path that is no file"
expect "res://../scripts/gate.sh is no file of the project" "a path out of the project" res://../scripts/gate.sh
expect "give it the res:// path of one session script" "no path"
expect "give it the res:// path of one session script" "two paths" res://tests/judge/no_sign.gd res://tests/judge/no_sign.gd

expect "the session printed the line SESSION-OK 0 times, not once" "a session without the line" res://tests/judge/no_sign.gd
expect "the session printed the line SESSION-OK 2 times, not once" "a session with the line twice" res://tests/judge/twice.gd
expect "the session logged an error" "a script error in a frame, and then the line" res://tests/judge/late_error.gd
expect "the session exited with 3" "a session with the line that exits with 3" res://tests/judge/bad_exit.gd

# A run waits for the lock before it builds, so here it runs into the limit of 5 s.
exec 8>godot/.godot/session.lock
flock 8
rc=0
out="$(timeout 5 scripts/godot-session.sh res://tests/judge/no_sign.gd 2>&1)" || rc=$?
exec 8>&-
if [ "$rc" -eq 124 ]; then
    echo "ok: a second run in the same worktree waits"
else
    echo "$out" >&2
    echo "FAIL: a second run in the same worktree did not wait (exit code $rc)" >&2
    failed=1
fi

exit "$failed"
