#!/usr/bin/env bash
# Self-test for scripts/godot-session.sh, run by the gate with the pinned Godot: each case
# of `expect` differs in one thing from a session that passes, and must fail with its own
# reason and no other. Those of `passes` must pass, and those of `stops` must end before
# the runner does anything. Those of `takes` source the runner for its functions. The sessions
# are in godot/tests/judge/.
set -euo pipefail

cd "$(dirname "$0")/.."
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
# Stand-ins: a cargo that writes down its arguments and fails, and a Godot of another version.
old_godot="$tmp/old/.cache/palimpsest/godot/godot"
mkdir -p "$tmp/home" "$tmp/bin" "${old_godot%/*}"
printf '#!/bin/sh\necho "$*" >"%s"\nexit 101\n' "$tmp/cargo-arguments" >"$tmp/bin/cargo"
printf '#!/bin/sh\necho 4.7.stable.official\n' >"$old_godot"
chmod +x "$tmp/bin/cargo" "$old_godot"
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
HOME="$tmp/old" expect "$missing" "another version of Godot" res://tests/judge/no_sign.gd
expect_no_run "another version of Godot"
expect "res://tests/session_none.gd is no file of the project" "a path that is no file" res://tests/session_none.gd
expect_no_run "a path that is no file"
expect "res://../scripts/gate.sh is no file of the project" "a path out of the project" res://../scripts/gate.sh
expect "give it the res:// path of one session script" "no path"
expect "give it the res:// path of one session script" "two paths" res://tests/judge/no_sign.gd res://tests/judge/no_sign.gd

PATH="$tmp/bin:$PATH" expect "the library does not build" "a library that does not build" res://tests/judge/no_sign.gd
expect_no_run "a library that does not build"
arguments="$(<"$tmp/cargo-arguments")"
if [ "$arguments" = "build --locked --target aarch64-unknown-linux-gnu --target-dir target -p palimpsest-godot" ]; then
    echo "ok: the build puts the library where Godot loads it from"
else
    echo "FAIL: the build puts the library where Godot loads it from (cargo's arguments: $arguments)" >&2
    failed=1
fi

expect "the session printed the line SESSION-OK 0 times, not once" "a session without the line" res://tests/judge/no_sign.gd
expect "the session printed the line SESSION-OK 2 times, not once" "a session with the line twice" res://tests/judge/twice.gd
expect "the session logged an error" "a script error in a frame, and then the line" res://tests/judge/late_error.gd
expect "the session logged an error" "an error that is not of a script, and then the line" res://tests/judge/plain_error.gd
expect "the session logged an error" "an error that does not start its line, and then the line" res://tests/judge/error_in_line.gd
expect "the session logged an error" "a text that is no UTF-8, and then the line" res://tests/judge/unicode_error.gd
expect "the session exited with 3" "a session with the line that exits with 3" res://tests/judge/bad_exit.gd
expect "the session exited with 60" "a session that exits with 60 because its frames are 1/60 s long" res://tests/judge/frame_rate.gd

# <case> <session> <message>: Godot does not load the session, for this warning and for no
# other error of the script (ADR 0015, D8). Each session breaks one setting of
# godot/project.godot, and passes without it.
refuses() {
    expect "the session exited with 1" "$1" "$2"
    if [ "$(grep -a 'Parse Error: ' <<<"$out")" = "SCRIPT ERROR: Parse Error: $3 (Warning treated as error.)" ]; then
        echo "ok: $1, and Godot says so"
    else
        echo "$out" >&2
        echo "FAIL: $1, and Godot says so (expected: $3)" >&2
        failed=1
    fi
}
refuses "a call through a Variant" res://tests/judge/variant_call.gd 'The method "wait()" is not present on the inferred type "Variant" (but may be present on a subtype).'
refuses "an argument that is a Variant" res://tests/judge/variant_argument.gd 'The argument 1 of the function "wait()" requires the subtype "int" but the supertype "Variant" was provided.'
refuses "a float for an int" res://tests/judge/float_argument.gd 'Narrowing conversion (float is converted to int and loses precision).'
refuses "a game in a variable with no static type" res://tests/judge/untyped_variable.gd 'Variable "core" has no static type.'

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
# It then looks for clean-env.sh in this directory, which has none.
stops "a runner that bash finds through PATH" env PATH="$PWD/scripts:$PATH" bash godot-session.sh

# Another script that takes the runner's functions, as scripts/release.sh does. There is no
# clean-env.sh beside it, so a runner that cuts there again ends it. Its engine prints a file.
cat >"$tmp/scripts/other.sh" <<'SH'
own() { :; }
before="$-$PWD"
. "$(dirname "$0")/godot-session.sh"
[ "$before" = "$-$PWD$(trap -p)" ] && declare -F own >/dev/null || { echo "other: more than definitions ran"; exit 1; }
run="$(dirname "$0")"
binary="$run/engine"
judge export
signed export
SH
printf '#!/bin/sh\ncat "$HOME/says"\n' >"$tmp/scripts/engine"
chmod +x "$tmp/scripts/engine"
# <case> <what the engine prints> <the reason, or empty if it is to pass>
takes() {
    local rc=0 want=0
    [ -z "$3" ] || want=1
    echo "$2" >"$tmp/scripts/says"
    out="$(bash "$tmp/scripts/other.sh" 2>&1)" || rc=$?
    if [ "$rc" -eq "$want" ] && [ "$out" = "$2${3:+$'\n'other: $3}" ]; then
        echo "ok: $1"
    else
        echo "$out" >&2
        echo "FAIL: $1 (exit code $rc, expected $want and the reason: $3)" >&2
        failed=1
    fi
}
takes "a script that takes the functions, and an error in the log" $'progress ERROR: x\nSESSION-OK' "the export logged an error"
takes "a script that takes the functions, and the line twice" $'SESSION-OK\nSESSION-OK' "the export printed the line SESSION-OK 2 times, not once"
takes "a script that takes the functions, and a good log" SESSION-OK ""

exit "$failed"
