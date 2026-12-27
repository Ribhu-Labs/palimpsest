#!/usr/bin/env bash
# Cuts the environment down to the names below and no function, so that a test, build
# script or session that prints its environment does not put the caller's credentials
# into a log. scripts/gate.sh, scripts/release.sh and, where it is not sourced itself,
# scripts/godot-session.sh source it before anything of their own, and end with 2 if it
# fails; it is never run by itself. Why
# these names, and what the cut does not do: docs/adr/0002-rust-workspace-determinism-and-ci-installs.md, D14
unset -v allowed || return # a variable of the caller stays exported when it is set
allowed='@(HOME|PATH|TMPDIR|CARGO_HOME|RUSTUP_HOME|PWD|OLDPWD|SHLVL)'

# The loops split at IFS, and nocasematch would let `home` pass for HOME. A BASH_ENV file
# can have set both.
IFS=$' \t\n'
shopt -u nocasematch
# No script has defined a function yet, so each one here is the caller's. They go first and
# by `builtin`, because one called unset or compgen would run in place of the command.
for name in $(builtin compgen -A function); do
    builtin unset -f "$name" || return
done
names="$(compgen -e)" || return
for name in $names; do
    [[ $name == $allowed ]] || unset -v "$name" || return
done

# bash does not list every name that it hands on, so this asks a program what it is given.
# It keeps the values in the pipe, cuts each entry down to a printable name of at most 60
# characters, and gives an entry with no name a text to show.
names="$(
    set -o pipefail
    env -0 | LC_ALL=C sed -Ez 's/^[^=]*$//; s/=.*//; s/^$/(no name)/; s/[^[:print:]]/?/g; s/^(.{60}).+/\1.../' | tr '\0' '\n'
)" || return
left=()
while IFS= read -r name; do
    # bash gives every program _, the path of that program.
    [[ $name == $allowed || $name == _ ]] || left+=("$name")
done <<<"$names" || return
if [ "${#left[@]}" -gt 0 ]; then
    echo "clean-env: after the cut a program is still given names that are not on the list; start without them. There are ${#left[@]}, and this shows at most 20:" >&2
    printf '    %s\n' "${left[@]:0:20}" >&2
    return 1
fi
unset -v allowed name names left
