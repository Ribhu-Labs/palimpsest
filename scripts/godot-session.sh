#!/usr/bin/env bash
# Runs one session script of the client in a headless Godot, with the library built from
# this tree: scripts/godot-session.sh res://tests/session_smoke.gd
# It exits with 0 only if the session passed. Else it prints one line that says which rule it
# broke, or, if it cannot cut its environment, it ends with 2 before it judges anything
# (ADR 0002, D14). No option and no variable of its own changes what runs or how it is judged.
# Why each step is as it is: docs/adr/0015-godot-binding-and-headless-tests.md
# scripts/release.sh sources this file for its functions, so that a log has one judge (ADR 0017).
# Then nothing but definitions runs.

# Unsets the caller's functions, and its variables that are not on a list (ADR 0002, D14).
# A file that a script sources has a second entry in BASH_SOURCE. $0 would not tell: it has no path if
# bash found this file in PATH. Nor would a trial return: a function of the caller could stand in for it.
[[ ${#BASH_SOURCE[@]} -gt 1 ]] || . "$(dirname "$0")/clean-env.sh" || exit 2

fail() {
    echo "$(basename "$0" .sh): $1" >&2
    exit 1
}

# Godot writes settings, caches and logs into the home directory, which other worktrees
# share. So it gets $run, a directory that the script made.
godot() {
    HOME="$run" XDG_DATA_HOME="$run/data" XDG_CONFIG_HOME="$run/config" XDG_CACHE_HOME="$run/cache" \
        timeout 120 "$binary" "$@"
}

# judge <name of the run> <Godot's arguments...>: runs it, prints its log and judges it.
judge() {
    local what="$1" log="$run/$1.log" rc=0
    shift
    godot --headless "$@" >"$log" 2>&1 || rc=$?
    cat "$log"
    [ "$rc" -ne 124 ] || fail "the $what did not end within 120 s"
    [ "$rc" -eq 0 ] || fail "the $what exited with $rc"
    ! grep -qaE 'ERROR:|Error loading extension|leaked at exit|Unicode parsing error' "$log" ||
        fail "the $what logged an error"
}

# signed <name of the run>: its log has the line of a session that passed.
signed() {
    local signs
    signs="$(grep -acx SESSION-OK "$run/$1.log")" || true
    [ "$signs" -eq 1 ] || fail "the $1 printed the line SESSION-OK $signs times, not once"
}

[[ ${#BASH_SOURCE[@]} -eq 1 ]] || return 0
set -euo pipefail

cd "$(dirname "$0")/.."

[ "$#" -eq 1 ] || fail "give it the res:// path of one session script"
[[ $1 == res://* && $1 != *..* && -f godot/${1#res://} ]] || fail "$1 is no file of the project"

run="$(mktemp -d)"
trap 'rm -rf "$run"' EXIT
binary="$HOME/.cache/palimpsest/godot/godot"
[[ "$(godot --version 2>/dev/null)" == 4.8.stable.official* ]] ||
    fail "Godot 4.8-stable is not installed; run scripts/ci-install.sh"

# Godot keeps the state of the project in this directory, so one run at a time.
mkdir -p godot/.godot
exec 9>godot/.godot/session.lock
flock 9

# The two --target options win over the environment and any cargo config. Without them the
# library could go elsewhere, and Godot would load an older one.
export PATH="$PATH:$HOME/.cargo/bin" CARGO_NET_OFFLINE=true RUSTUP_AUTO_INSTALL=0
cargo build --locked --target aarch64-unknown-linux-gnu --target-dir target -p palimpsest-godot ||
    fail "the library does not build"

# An import crashes if it has to find the extension itself, even if the project was imported
# before (ADR 0015, D4).
echo res://palimpsest.gdextension >godot/.godot/extension_list.cfg
judge import --path godot --import
judge session --path godot --fixed-fps 60 --script "$1"
signed session
