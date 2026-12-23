#!/usr/bin/env bash
# Cuts the environment down to the names below, so that a test, build script or session
# that prints its environment does not put the caller's credentials into a log.
# scripts/gate.sh and scripts/godot-session.sh source it as their first command, and end
# with 2 if it fails; it is never run by itself. Why these names, and what the cut does
# not do: docs/adr/0002-rust-workspace-determinism-and-ci-installs.md, D14
names="$(compgen -e)" || return
for name in $names; do
    case "$name" in
        HOME | PATH | TMPDIR | CARGO_HOME | RUSTUP_HOME | PWD | OLDPWD | SHLVL) ;;
        *) unset -v "$name" || return ;;
    esac
done
unset -v name names
