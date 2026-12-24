#!/usr/bin/env bash
# Self-test for scripts/godot-session.sh, run by the gate with the pinned Godot: each case
# of `expect` differs in one thing from a session that passes, and must fail with its own
# reason and no other. Those of `passes` must pass, and those of `stops` must end before
# the runner does anything. The sessions are in godot/tests/judge/.
set -euo pipefail

cd "$(dirname "$0")/.."
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
mkdir "$tmp/home" "$tmp/bin"
printf '#!/bin/sh\nexit 101\n' >"$tmp/bin/cargo"
chmod +x "$tmp/bin/cargo"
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

# <case>: the last run printed its reason and nothing else: no build and no log of Godot.
expect_no_run() {
    if [[ $out != *$'\n'* ]]; then
        echo "ok: $1, and nothing ran"
    else
        echo "$out" >&2
        echo "FAIL: $1, and something ran" >&2
        failed=1
    fi
}

missing="Godot 4.8-stable is not installed; run scripts/ci-install.sh"
HOME="$tmp/home" expect "$missing" "no Godot" res://tests/judge/no_sign.gd
expect_no_run "no Godot"
expect "res://tests/session_none.gd is no file of the project" "a path that is no file" res://tests/session_none.gd
expect_no_run "a path that is no file"
expect "res://../scripts/gate.sh is no file of the project" "a path out of the project" res://../scripts/gate.sh
expect "give it the res:// path of one session script" "no path"
expect "give it the res:// path of one session script" "two paths" res://tests/judge/no_sign.gd res://tests/judge/no_sign.gd

PATH="$tmp/bin:$PATH" expect "the library does not build" "a library that does not build" res://tests/judge/no_sign.gd
expect_no_run "a library that does not build"

expect "the session printed the line SESSION-OK 0 times, not once" "a session without the line" res://tests/judge/no_sign.gd
expect "the session printed the line SESSION-OK 2 times, not once" "a session with the line twice" res://tests/judge/twice.gd
expect "the session logged an error" "a script error in a frame, and then the line" res://tests/judge/late_error.gd
expect "the session logged an error" "an error that is not of a script, and then the line" res://tests/judge/plain_error.gd
expect "the session logged an error" "an error that does not start its line, and then the line" res://tests/judge/error_in_line.gd
expect "the session exited with 3" "a session with the line that exits with 3" res://tests/judge/bad_exit.gd

# <case> <session>
passes() {
    if out="$(scripts/godot-session.sh "$2" 2>&1)"; then
        echo "ok: $1"
    else
        echo "$out" >&2
        echo "FAIL: $1" >&2
        failed=1
    fi
}
passes "a run holds the lock and has a home of its own" res://tests/judge/own_run.gd
PALIMPSEST_CANARY=x passes "a variable that is not on the list does not reach Godot" res://tests/judge/clean_env.gd

# <case> <command...>: a runner given no path. It must end with 2, and not get as far as to
# ask for one.
stops() {
    local name="$1" rc=0
    shift
    out="$("$@" 2>&1)" || rc=$?
    if [ "$rc" -eq 2 ] && [[ $out != *godot-session:* ]]; then
        echo "ok: $name"
    else
        echo "$out" >&2
        echo "FAIL: $name (exit code $rc, expected 2)" >&2
        failed=1
    fi
}
# bash cannot unset SHELLOPTS.
stops "a runner that cannot unset a variable" env SHELLOPTS=braceexpand scripts/godot-session.sh
mkdir "$tmp/scripts"
cp scripts/godot-session.sh "$tmp/scripts/"
stops "a runner without scripts/clean-env.sh" "$tmp/scripts/godot-session.sh"

exit "$failed"
