#!/usr/bin/env bash
# The merge gate. One script, so what the implementer ran and what the
# review team ran cannot drift (teamflow workflow rules).
#
# Every step runs even after an earlier one fails: a reviewer wants the whole
# picture, not the first thing that broke. Exits non-zero if any step failed.
#
# Add your project's checks in the marked section below, one `step` each.

# Unsets the caller's functions, and its variables that are not on a list (ADR 0002, D14).
. "$(dirname "$0")/clean-env.sh" || exit 2
set -uo pipefail

cd "$(dirname "$0")/.."

results=()
failed=0

step() {
    local name="$1"
    shift
    printf '\n\033[1m── %s ─────────────────────────────\033[0m\n' "$name"
    if "$@"; then
        results+=("$name|pass")
    else
        results+=("$name|FAIL")
        failed=1
    fi
}

# The scripts are the runbook, so a broken one is a broken process. Matched by
# shebang, not by *.sh, so extensionless scripts are not silently skipped.
shell_syntax() {
    local rc=0 f
    for f in scripts/*; do
        [ -f "$f" ] || continue
        case "$(head -1 "$f")" in
            '#!'*sh*) bash -n "$f" || { echo "gate: $f does not parse" >&2; rc=1; } ;;
        esac
    done
    return "$rc"
}
step "shell scripts parse" shell_syntax

# -- project checks: add lint, type-check, tests, coverage here ---------------
# CI's base gate keeps the other checks honest, so it is checked too.
step "base gate self-test" scripts/test-base-gate.sh

# Rust. scripts/ci-install.sh puts everything these steps need under $HOME; they
# never reach the network. Why each step is as it is:
# docs/adr/0002-rust-workspace-determinism-and-ci-installs.md
export PATH="$PATH:$HOME/.cargo/bin" CARGO_NET_OFFLINE=true RUSTUP_AUTO_INSTALL=0 PROPTEST_CASES=512 PROPTEST_RNG_SEED=20261222

# A cargo config can take the lint flags away from clippy, and not only through an
# [env] table: build.rustflags can too. The gate sets what it needs itself.
no_cargo_dir() {
    [ ! -e .cargo ] || { echo "gate: the repository may not have a .cargo directory: its cargo config can change what the checks below run" >&2; return 1; }
}
step "no .cargo directory" no_cargo_dir

# A build script can see that clippy is running and set a cfg that hides code, and
# it can take the lint flags away from its own crate. cargo says which crates have
# one: --no-deps lists the crates of the workspace and no other.
no_build_script() {
    local meta
    meta="$(cargo metadata --no-deps --format-version 1 --locked)" || { echo "gate: cargo metadata failed, so no crate was checked for a build script" >&2; return 1; }
    [[ $meta != *'"custom-build"'* ]] || {
        echo "gate: no crate of the workspace may have a build script: it can take clippy's lint flags away or hide code from clippy (ADR 0002, D13). cargo lists:" >&2
        grep -oP '"kind":\["custom-build"\][^}]*"src_path":"\K[^"]*' <<<"$meta" >&2 ||
            echo 'no build script target, but its output holds "custom-build" in another string' >&2
        return 1
    }
}
step "no build script in the workspace (rules 4 and 11)" no_build_script

step "format" cargo fmt --all --check
# Lint levels go after `--`, never in RUSTFLAGS: a set RUSTFLAGS replaces the
# flags that the x86_64 step links with. manual_clamp asks for the `clamp` that
# the core may not use on floats.
step "clippy" cargo clippy --workspace --all-targets --locked -- -D warnings -A clippy::manual_clamp
# Clippy sees only the code that its profile and target compile, so all four.
step "core bans, dev (rule 4)" scripts/core-bans.sh
step "core bans, release (rule 4)" scripts/core-bans.sh --release
step "core bans, dev, x86_64 (rule 4)" scripts/core-bans.sh --target x86_64-unknown-linux-gnu
step "core bans, release, x86_64 (rule 4)" scripts/core-bans.sh --release --target x86_64-unknown-linux-gnu
step "core bans self-test" scripts/test-determinism-bans.sh

# Code under cfg(not(clippy)) is code that clippy never sees. This fails on any
# `clippy` that does not start a lint's name (`clippy::...`), comments included:
# in every .rs file that git tracks or does not ignore, because #[path] can pull
# any of them into the core, and in every file under crates/core. It does not
# catch a macro that builds the cfg from the two halves of `clippy::x`, or a file
# outside crates/core that is not .rs and comes in through include! or #[path].
no_bare_clippy() {
    local rc=0 word='\bclippy\b(?!\s*::)'
    git grep -nP "$word" -- '*.rs' || rc=$?
    # On its own, --untracked skips a committed file that an ignore rule covers.
    [ "$rc" -ne 1 ] || { rc=0; git grep -nP --untracked "$word" -- '*.rs' || rc=$?; }
    [ "$rc" -ne 1 ] || { rc=0; grep -rnP "$word" crates/core || rc=$?; }
    # 1 is "no match"; more is a search that could not run, which is not a pass.
    [ "$rc" -eq 1 ] || { echo "gate: a Rust file or crates/core names clippy outside a lint name, or could not be searched" >&2; return 1; }
}
step "no bare clippy in Rust code (rule 4)" no_bare_clippy

step "core dependencies (A13, rules 3 and 4)" scripts/check-core-deps.sh

# cargo passes a test binary that exits 0 and ran nothing, and a cargo config can
# bring that about in many ways. So a test step passes only if every test binary
# that cargo ran reported its result, and a test passed. A doc test does not count:
# rustdoc calls it passed when its runner only exits 0.
cargo_tests() {
    cargo test --color never --locked "$@" 2>&1 | awk '
        { print }
        /^ +(Running|Doc-tests) / { silent += waiting; waiting = /^ +Running / }
        waiting && /^test result: ok\. / { waiting = 0; passed += $4 }
        END {
            if (silent + waiting == 0 && passed > 0) exit 0
            print "gate: a test binary reported no passing result, or no test passed"
            exit 1
        }'
}

# The target and runner set here override those of a cargo config. The runner has
# to be a program: `nice -n 0` runs the test binary unchanged. Its path is absolute,
# because an [env] table in a cargo config can change the PATH that cargo finds it by.
native_tests() {
    CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_RUNNER="/usr/bin/nice -n 0" \
        cargo_tests --target aarch64-unknown-linux-gnu "$@"
}
step "test steps self-test" scripts/test-gate-tests.sh
step "tests" native_tests --workspace -- --include-ignored
# By name, so that a target that no longer builds or exists fails here.
step "acceptance tests of the core" native_tests -p palimpsest-core --test acceptance -- --include-ignored
step "browser test of the editors" native_tests -p palimpsest-editors --test browser -- --include-ignored
step "acceptance tests of the editors" native_tests -p palimpsest-editors --test acceptance -- --include-ignored
step "acceptance tests of the narrator provider" native_tests -p palimpsest-narrator-http --test acceptance -- --include-ignored

# The linker and runner are set here, because the repository may have no .cargo
# directory.
x86_64_tests() {
    local x86="$HOME/.cache/palimpsest/x86_64" lib
    lib="$x86/usr/x86_64-linux-gnu/lib"
    CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER=rust-lld \
    CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUSTFLAGS="-Clinker-flavor=ld.lld -Clink-arg=--sysroot=$x86 -Clink-arg=-L$lib -Clink-arg=$lib/Scrt1.o -Clink-arg=$lib/crti.o -Clink-arg=$lib/crtn.o -Clink-arg=--dynamic-linker=/lib/ld-linux-x86-64.so.2" \
    CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUNNER="$x86/usr/bin/qemu-x86_64-static -L $x86/usr/x86_64-linux-gnu" \
        cargo_tests --target x86_64-unknown-linux-gnu "$@"
}
step "determinism and acceptance tests of the core on x86_64" x86_64_tests --release -p palimpsest-core --test determinism --test acceptance -- --include-ignored
# What the release package ships (ADR 0017): this profile on this architecture.
step "determinism and acceptance tests of the core, release" native_tests --release -p palimpsest-core --test determinism --test acceptance -- --include-ignored

# The client in a headless Godot. A session passes only if the runner exits with 0 and its
# output has the line SESSION-OK once: a runner that ran nothing prints none.
client_session() {
    scripts/godot-session.sh "$1" 2>&1 | awk '{ print } $0 == "SESSION-OK" { ok++ } END { exit ok != 1 }'
}
# <files of a glob>: each is a session. A glob with no match arrives as its own text, which is no file.
client_sessions() {
    local s n=0 rc=0
    for s in "$@"; do
        [ -f "$s" ] || continue
        n=$((n + 1))
        echo "gate: running $s"
        client_session "res://${s#godot/}" || { echo "gate: $s did not pass" >&2; rc=1; }
    done
    [ "$n" -gt 0 ] || { echo "gate: no $*, so no session ran" >&2; return 1; }
    return "$rc"
}
step "client session runner self-test" scripts/test-godot-session.sh
step "client sessions" client_sessions godot/tests/session_*.gd
step "acceptance session of the client" client_sessions godot/tests/acceptance/*.gd

# -- summary: paste this table into the PR body / review ----------------------

printf '\n\033[1m── gate summary ─────────────────────────────\033[0m\n\n'
echo '| check | result |'
echo '| :--- | :--- |'
for row in "${results[@]}"; do
    echo "| ${row%%|*} | ${row#*|} |"
done
echo

if [ "$failed" -ne 0 ]; then
    echo "gate: FAILED — do not open a PR, do not merge." >&2
    exit 1
fi
echo "gate: green."
