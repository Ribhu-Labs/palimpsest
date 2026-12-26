#!/usr/bin/env bash
# Self-test for five parts of scripts/gate.sh, run by the gate: no test step may
# pass when the tests did not run or leave out an ignored one, a .cargo directory
# fails the gate, and so does a build script of a workspace crate, with a message that
# says why, or a cargo that fails when asked for one. The step of the client sessions may not pass when a session
# did not say that it passed, or when there is none, and that of the acceptance session
# may not when that one did not. Runs the real gate on three scratch crates, with the other
# scripts replaced by empty ones, but for scripts/clean-env.sh, which is the real one, and
# the session runner, which has a stand-in, and reads the results of those steps from
# the summary. The tests still run when the .cargo step or the build script step fails, so
# each step is judged on its own. The fifth part is what of the caller's environment
# reaches cargo.
set -euo pipefail

cd "$(dirname "$0")/.."
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
r="$tmp/repo"
core="$r/crates/core"
editors="$r/crates/editors"
provider="$r/crates/narrator-http"
failed=0

mkdir -p "$r/scripts" "$core/src" "$core/tests/acceptance" "$editors/src" "$editors/tests/acceptance" "$provider/src" "$provider/tests/acceptance" "$tmp/bin"
for f in scripts/*.sh; do
    printf '#!/bin/sh\n' > "$r/$f"
    chmod +x "$r/$f"
done
cp scripts/gate.sh scripts/clean-env.sh "$r/scripts/"
cp rust-toolchain.toml "$r/"
printf '[workspace]\nresolver = "3"\nmembers = ["crates/*"]\n' > "$r/Cargo.toml"
: > "$editors/src/lib.rs"
: > "$provider/src/lib.rs"

# A runner that claims a result, so only its path can keep it out of the gate.
printf '#!/bin/sh\necho "test result: ok. 1 passed;"\n' > "$tmp/bin/nice"
cat > "$tmp/linker" <<'SH'
#!/bin/sh
while [ "$1" != -o ]; do shift; done
printf '#!/bin/sh\n' > "$2"
chmod +x "$2"
SH
chmod +x "$tmp/bin/nice" "$tmp/linker"

# Makes the stand-in for the session runner, from stdin.
runner() {
    { echo '#!/bin/sh'; cat; } > "$r/scripts/godot-session.sh"
}

# <body of all integration tests>: resets the crates, the session and its runner, and
# removes .cargo and what the cases for the build script step add. rustdoc calls a doc
# test passed when its runner only exits 0, so the core has one: it must not count as a
# test that ran.
setup() {
    cat > "$core/src/lib.rs" <<'RS'
//! ```
//! assert_eq!(1 + 1, 2);
//! ```
#[test]
fn unit() {}
RS
    printf '[package]\nname = "palimpsest-core"\nversion = "0.0.0"\nedition = "2024"\n' > "$core/Cargo.toml"
    printf '[package]\nname = "palimpsest-editors"\nversion = "0.0.0"\nedition = "2024"\n' > "$editors/Cargo.toml"
    printf '[package]\nname = "palimpsest-narrator-http"\nversion = "0.0.0"\nedition = "2024"\n' > "$provider/Cargo.toml"
    echo "$1" | tee "$core/tests/determinism.rs" "$core/tests/acceptance/main.rs" \
        "$editors/tests/browser.rs" "$editors/tests/acceptance/main.rs" \
        > "$provider/tests/acceptance/main.rs"
    rm -rf "$r/.cargo" "$r/helper" "$editors/build.rs" "$editors/tests/custom-build.rs" "$core/script.rs" "$r/godot"
    mkdir -p "$r/godot/tests"
    : > "$r/godot/tests/session_a.gd"
    runner <<< 'echo SESSION-OK'
    cargo generate-lockfile --quiet --manifest-path "$r/Cargo.toml"
}
passing='#[test] fn t() {}'
failing='#[test] fn t() { panic!() }'

# [<file name>]: makes it a cargo config of the scratch repository, from stdin.
config() {
    mkdir "$r/.cargo"
    cat > "$r/.cargo/${1:-config.toml}"
}

# <results of the steps .cargo, build script, tests, acceptance of the core, browser,
# acceptance of the editors, acceptance of the narrator provider, determinism, the core in the
# release profile, client sessions and acceptance session> <case>
expect() {
    local got
    out="$("$r/scripts/gate.sh" 2>&1)" || true
    got="$(awk -F ' *[|] *' '$2 ~ /^(no [.]cargo directory|no build script in the workspace [(]rules 4 and 11[)]|tests|acceptance tests of the core|browser test of the editors|acceptance tests of the editors|acceptance tests of the narrator provider|determinism on x86_64|determinism and acceptance tests of the core, release|client sessions|acceptance session of the client)$/ { printf "%s ", $3 }' <<<"$out")"
    if [ "$got" = "$1 " ]; then
        echo "ok: $2"
    else
        echo "$out" >&2
        echo "FAIL: $2 (got $got, expected $1)" >&2
        failed=1
    fi
}

# <text> <case>: the gate run of the last `expect` printed the text, as a whole line.
says() {
    if grep -qxF -- "$1" <<<"$out"; then
        echo "ok: $2"
    else
        echo "FAIL: $2 (the gate did not print: $1)" >&2
        failed=1
    fi
}

setup "$passing"
expect "pass pass pass pass pass pass pass pass pass pass pass" "tests that pass"

# cargo still reads the old file name.
setup "$passing"
printf '[env]\nCLIPPY_ARGS = { value = "", force = true }\n' | config config
expect "FAIL pass pass pass pass pass pass pass pass pass pass" "tests that pass, with clippy's arguments replaced in .cargo/config"

setup "$failing"
expect "pass pass FAIL FAIL FAIL FAIL FAIL FAIL FAIL pass pass" "tests that fail"

# Without --include-ignored cargo leaves the second test out, and passes for the first.
setup "$passing
#[test] #[ignore] fn u() { panic!() }"
expect "pass pass FAIL FAIL FAIL FAIL FAIL FAIL FAIL pass pass" "tests that pass, with an ignored one that fails"

setup "$failing"
config <<'TOML'
[target.aarch64-unknown-linux-gnu]
runner = "true"
[target.x86_64-unknown-linux-gnu]
runner = "true"
TOML
expect "FAIL pass FAIL FAIL FAIL FAIL FAIL FAIL FAIL pass pass" "tests that fail, with a runner that runs nothing"

setup "$failing"
printf '[env]\nQEMU_VERSION = "1"\n' | config
expect "FAIL pass FAIL FAIL FAIL FAIL FAIL FAIL FAIL pass pass" "tests that fail, with qemu told to print its version"

setup "$failing"
printf '[env]\nPATH = { value = "%s", force = true }\n' "$tmp/bin:$PATH:$HOME/.cargo/bin" | config
expect "FAIL pass FAIL FAIL FAIL FAIL FAIL FAIL FAIL pass pass" "tests that fail, with another nice first on the PATH"

setup "$failing"
printf '[target.aarch64-unknown-linux-gnu]\nlinker = "%s"\n' "$tmp/linker" | config
expect "FAIL pass FAIL FAIL FAIL FAIL FAIL FAIL FAIL pass pass" "tests that fail, with a linker that links an empty program"

setup 'fn main() {}'
printf '[[test]]\nname = "%s"\nharness = false\n' acceptance determinism >> "$core/Cargo.toml"
printf '[[test]]\nname = "%s"\nharness = false\n' acceptance browser >> "$editors/Cargo.toml"
printf '[[test]]\nname = "acceptance"\nharness = false\n' >> "$provider/Cargo.toml"
expect "pass pass FAIL FAIL FAIL FAIL FAIL FAIL FAIL pass pass" "test targets with no harness, which report no result"

setup ''
sed -i '/^#\[test\]/,$d' "$core/src/lib.rs"
expect "pass pass FAIL FAIL FAIL FAIL FAIL FAIL FAIL pass pass" "crates with no test but a doc test"

# The case above deletes this unit test, so `setup` has to bring it back.
setup ''
expect "pass pass pass FAIL FAIL FAIL FAIL FAIL FAIL pass pass" "crates with no test but a unit test of the core"

# cargo finds a build.rs that no key names.
setup "$passing"
echo 'fn main() { println!("cargo::rustc-env=CLIPPY_ARGS="); }' > "$editors/build.rs"
expect "pass FAIL pass pass pass pass pass pass pass pass pass" "tests that pass, with clippy's arguments replaced by a build script"
says "gate: no crate of the workspace may have a build script: it can take clippy's lint flags away or hide code from clippy (ADR 0002, D13). cargo lists:" "the message for a build script says why and where to read"
# cargo prints the path with no symlink in it.
says "$(realpath "$editors/build.rs")" "the message for a build script names its file"

# TOML reads this key as `build`.
setup "$passing"
echo '"\u0062uild" = "script.rs"' >> "$core/Cargo.toml"
echo 'fn main() {}' > "$core/script.rs"
expect "pass FAIL pass pass pass pass pass pass pass pass pass" "tests that pass, with a build script under another name and an escaped key"

# cargo makes a path dependency below the root a crate of the workspace. The new
# dependency needs a new lockfile, or --locked fails the test steps.
setup "$passing"
mkdir -p "$r/helper/src"
printf '[package]\nname = "helper"\nversion = "0.0.0"\nedition = "2024"\n' > "$r/helper/Cargo.toml"
: > "$r/helper/src/lib.rs"
echo 'fn main() {}' > "$r/helper/build.rs"
printf '[dependencies]\nhelper = { path = "../../helper" }\n' >> "$editors/Cargo.toml"
cargo generate-lockfile --quiet --manifest-path "$r/Cargo.toml"
expect "pass FAIL pass pass pass pass pass pass pass pass pass" "tests that pass, with a build script in a path dependency outside crates/"

# Only the metadata call fails, so only the build script step can see it.
setup "$passing"
mkdir "$tmp/no-metadata"
printf '#!/bin/sh\n[ "$1" = metadata ] || exec "%s" "$@"\nexit 101\n' "$(command -v cargo)" > "$tmp/no-metadata/cargo"
chmod +x "$tmp/no-metadata/cargo"
PATH="$tmp/no-metadata:$PATH" expect "pass FAIL pass pass pass pass pass pass pass pass pass" "tests that pass, with a cargo that fails for metadata"

# cargo's output holds the absolute path of the repository.
setup "$passing"
mv "$r" "$tmp/fix-custom-build"
r="$tmp/fix-custom-build" expect "pass pass pass pass pass pass pass pass pass pass pass" "tests that pass, in a directory with custom-build in its name"
mv "$tmp/fix-custom-build" "$r"

# A false red that ADR 0002, D13, accepts: cargo names a test target after its file.
setup "$passing"
echo "$passing" > "$editors/tests/custom-build.rs"
expect "pass FAIL pass pass pass pass pass pass pass pass pass" "tests that pass, with a test target named custom-build and no build script"
says 'no build script target, but its output holds "custom-build" in another string' "the message says so when cargo lists no build script"

# From here on only the two steps of sessions can fail.
setup "$passing"
rm "$r/godot/tests/session_a.gd"
expect "pass pass pass pass pass pass pass pass pass FAIL pass" "no session script"

setup "$passing"
runner <<< ''
expect "pass pass pass pass pass pass pass pass pass FAIL FAIL" "a session runner that runs nothing"

setup "$passing"
runner <<< 'echo SESSION-OK; exit 1'
expect "pass pass pass pass pass pass pass pass pass FAIL FAIL" "a session that says it passed, with a runner that fails"

setup "$passing"
runner <<< 'echo SESSION-OK; echo SESSION-OK'
expect "pass pass pass pass pass pass pass pass pass FAIL FAIL" "a session that says twice that it passed"

setup "$passing"
: > "$r/godot/tests/session_b.gd"
runner <<< '[ "$1" = res://tests/session_a.gd ] || echo SESSION-OK'
expect "pass pass pass pass pass pass pass pass pass FAIL pass" "two sessions, of which only the last says that it passed"

setup "$passing"
runner <<< '[ "$1" = res://tests/acceptance/a12_client_session.gd ] || echo SESSION-OK'
expect "pass pass pass pass pass pass pass pass pass pass FAIL" "an acceptance session that does not say that it passed"

# The environment. This cargo writes the names of the variables and functions it was
# given, never a value, and does nothing else.
names="$tmp/names"
mkdir "$tmp/names-only"
printf '#!/usr/bin/env bash\n{ compgen -e; compgen -A function; } >> "%s"\n' "$names" > "$tmp/names-only/cargo"
chmod +x "$tmp/names-only/cargo"

# [variable=value...]: runs the gate with that cargo and these variables, and sets rc and
# out. No case prints out: it can have names of the caller's environment in it.
gate_env() {
    rm -f "$names"
    rc=0
    out="$(env PATH="$tmp/names-only:$PATH" "$@" "$r/scripts/gate.sh" 2>&1)" || rc=$?
}

# <case> <command...>
check() {
    if "${@:2}"; then
        echo "ok: $1"
    else
        echo "FAIL: $1" >&2
        failed=1
    fi
}
absent() { [ -s "$names" ] && ! grep -qx "$1" "$names"; }
stopped() { [ "$rc" -eq 2 ] && [ ! -e "$names" ]; }

setup "$passing"
gate_env PALIMPSEST_CANARY=x TMPDIR="$tmp" CARGO_HOME="$tmp" RUSTUP_HOME="$tmp" OLDPWD="$tmp"
check "a variable that is not on the list does not reach cargo" absent PALIMPSEST_CANARY
# The bash of this cargo sets PWD and SHLVL itself, so those two show only that it ran.
for name in HOME PATH TMPDIR CARGO_HOME RUSTUP_HOME PWD OLDPWD SHLVL; do
    check "$name, which is on the list, reaches cargo" grep -qsx "$name" "$names"
done

# bash hands an exported function on under such a name. One called unset would run in place
# of the command that cuts.
gate_env PALIMPSEST_CANARY=x 'BASH_FUNC_palimpsest_canary%%=() { :; }' 'BASH_FUNC_unset%%=() { :; }'
check "an exported function does not reach cargo" absent palimpsest_canary
check "an exported function called unset does not stop the cut" absent PALIMPSEST_CANARY

# bash does not take IFS from the environment, but it reads this file before the gate.
echo "IFS=$'\n_'" > "$tmp/startup"
gate_env PALIMPSEST_CANARY=x BASH_ENV="$tmp/startup"
check "an IFS that splits names does not stop the cut" absent PALIMPSEST_CANARY
echo 'shopt -s nocasematch' > "$tmp/startup"
gate_env Home=x BASH_ENV="$tmp/startup"
check "a comparison that takes home for HOME does not stop the cut" absent Home

# People keep credentials in this file, and it could be read after the cut.
echo 'PALIMPSEST_CANARY=x' > "$r/.env"
gate_env
check "a variable of a .env does not reach cargo" absent PALIMPSEST_CANARY
rm "$r/.env"

gate_env PALIMPSEST_CANARY=x name=x names=x allowed=x left=x
check "variables called like those of the helper do not stop the gate" absent PALIMPSEST_CANARY

# What the loops leave. bash cannot hold a name with a dot, and hands it on.
gate_env 'palimpsest.canary=x'
check "a gate that cannot cut a name ends with 2 and runs no cargo" stopped
gate_env 'BASH_FUNC_builtin%%=() { :; }'
check "a gate that cannot cut a function ends with 2 and runs no cargo" stopped

# <text of the message> <text of a value>: the gate stopped and printed only the first.
prints_no_value() { stopped && [[ $out == *"$1"* && $out != *"$2"* ]]; }
gate_env $'palimpsest.canary=x\npalimpsest_value=x'
check "a gate that stops prints the name and no line of its value" prints_no_value palimpsest.canary palimpsest_value
# bash drops an entry with no = from the environment, so a stand-in for env has to give one.
mkdir "$tmp/no-name"
printf '#!/bin/sh\nprintf "PATH=x\\0palimpsest_value"\n' > "$tmp/no-name/env"
chmod +x "$tmp/no-name/env"
gate_env PATH="$tmp/no-name:$tmp/names-only:$PATH"
check "a gate that stops at an entry with no name prints none of it" prints_no_value "(no name)" palimpsest_value
printf -v long '%01000d' 0
gate_env $(printf "palimpsest.%s.$long=x " {1..100})
short() { stopped && [ "${#out}" -lt 3000 ]; }
check "a gate that stops at many long names prints little" short

# bash cannot unset SHELLOPTS.
gate_env SHELLOPTS=braceexpand
check "a gate that cannot unset a variable ends with 2 and runs no cargo" stopped

rm "$r/scripts/clean-env.sh"
gate_env
check "a gate without scripts/clean-env.sh ends with 2 and runs no cargo" stopped

exit "$failed"
