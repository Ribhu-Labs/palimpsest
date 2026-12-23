#!/usr/bin/env bash
# Cuts the environment down to the names below and no function, so that a test, build
# script or session that prints its environment does not put the caller's credentials
# into a log.
# scripts/gate.sh and scripts/godot-session.sh source it as their first command, and end
# with 2 if it fails; it is never run by itself. Why these names, and what the cut does
# not do: docs/adr/0002-rust-workspace-determinism-and-ci-installs.md, D14

# The loops split at IFS, which a BASH_ENV file can have set.
IFS=$' \t\n'
# No script has defined a function yet, so each one here is the caller's. They go first and
# by `builtin`, because one called unset or compgen would run in place of the command.
for name in $(builtin compgen -A function); do
    builtin unset -f "$name" || return
done
names="$(compgen -e)" || return
for name in $names; do
    case "$name" in
        HOME | PATH | TMPDIR | CARGO_HOME | RUSTUP_HOME | PWD | OLDPWD | SHLVL) ;;
        *) unset -v "$name" || return ;;
    esac
done
unset -v name names
