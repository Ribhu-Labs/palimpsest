#!/usr/bin/env bash
# Self-test for five parts of scripts/gate.sh, run by the gate: no test step may
# pass when the tests did not run or leave out an ignored one, or when only a test target
# that it names fails, a .cargo directory
# fails the gate, and so does a build script of a workspace crate, with a message that
# says why, or a cargo that fails when asked for one. Neither of the two steps of sessions may
# pass when one of its sessions did not say that it passed, or when it has none.
# Runs the real gate on three scratch crates, with the other
# scripts replaced by empty ones, but for scripts/clean-env.sh, which is the real one, and
# the session runner, which has a stand-in, and reads the results of those steps from
# the summary. The tests still run when the .cargo step or the build script step fails, so
# each step is judged on its own. The fifth part is what of the caller's environment
# reaches cargo.
#
# At the end: self-test for scripts/release.sh, on a scratch repository and with stand-ins for
# the gate, cargo, rustc, Godot, the game, the editors and curl, and for the pins of
# scripts/ci-install.sh. ADR 0017, "Not pinned", lists rules of it that no case here holds.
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

# <body of all integration tests>: resets the crates, the sessions and their runner, and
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
    mkdir -p "$r/godot/tests/acceptance"
    : > "$r/godot/tests/session_a.gd"
    : > "$r/godot/tests/acceptance/a12_client_session.gd"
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

# The steps of the gate that the cases judge, and in `named` those that name a test target.
named=('acceptance tests of the core' 'browser test of the editors' 'acceptance tests of the editors'
    'acceptance tests of the narrator provider' 'determinism and acceptance tests of the core on x86_64'
    'determinism and acceptance tests of the core, release')
steps=('no .cargo directory' 'no build script in the workspace (rules 4 and 11)' tests "${named[@]}"
    'client sessions' 'acceptance session of the client')

# <word> <list...>: the word is in the list.
has() {
    local x
    for x in "${@:2}"; do
        [ "$x" != "$1" ] || return 0
    done
    return 1
}

# [<step that failed>...]: the summary of the last gate run has each of `steps` once, these as
# failed and the others as passed. Prints what does not hold.
judge() {
    local step want got rc=0
    for step; do
        has "$step" "${steps[@]}" || { echo "no judged step is called $step"; rc=1; }
    done
    for step in "${steps[@]}"; do
        want=pass
        ! has "$step" "$@" || want=FAIL
        got="$(awk -F ' *[|] *' -v step="$step" '$2 == step { printf "%s ", $3 }' <<<"$out")"
        [ "$got" = "$want " ] || { echo "$step: got ${got:-no row }(expected $want)"; rc=1; }
    done
    return "$rc"
}

# <case> [<step that must fail>...]: runs the gate and judges its summary.
expect() {
    local wrong
    out="$("$r/scripts/gate.sh" 2>&1)" || true
    if wrong="$(judge "${@:2}")"; then
        echo "ok: $1"
    else
        echo "$out" >&2
        echo "FAIL: $1 (${wrong//$'\n'/; })" >&2
        failed=1
    fi
}

# <case> [<step>...]: `judge` does not take these steps for the last gate run.
refuses() {
    if judge "${@:2}" >/dev/null; then
        echo "FAIL: $1" >&2
        failed=1
    else
        echo "ok: $1"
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
expect "tests that pass"

# `judge` itself, on that run, in which each of `steps` passed.
refuses "a name that is no step is refused" 'no such step'
refuses "a step that is named and passed is refused" tests
out="${out/| tests | pass |/| tests | FAIL |}" refuses "a step that failed and is not named is refused"
out="${out/| tests | pass |/}" refuses "a summary that lacks a step is refused"
out="$out"$'\n| tests | pass |' refuses "a summary with a step twice is refused"

# cargo still reads the old file name.
setup "$passing"
printf '[env]\nCLIPPY_ARGS = { value = "", force = true }\n' | config config
expect "tests that pass, with clippy's arguments replaced in .cargo/config" 'no .cargo directory'

setup "$failing"
expect "tests that fail" tests "${named[@]}"

# Without --include-ignored cargo leaves the second test out, and passes for the first.
setup "$passing
#[test] #[ignore] fn u() { panic!() }"
expect "tests that pass, with an ignored one that fails" tests "${named[@]}"

setup "$failing"
config <<'TOML'
[target.aarch64-unknown-linux-gnu]
runner = "true"
[target.x86_64-unknown-linux-gnu]
runner = "true"
TOML
expect "tests that fail, with a runner that runs nothing" 'no .cargo directory' tests "${named[@]}"

setup "$failing"
printf '[env]\nQEMU_VERSION = "1"\n' | config
expect "tests that fail, with qemu told to print its version" 'no .cargo directory' tests "${named[@]}"

setup "$failing"
printf '[env]\nPATH = { value = "%s", force = true }\n' "$tmp/bin:$PATH:$HOME/.cargo/bin" | config
expect "tests that fail, with another nice first on the PATH" 'no .cargo directory' tests "${named[@]}"

setup "$failing"
printf '[target.aarch64-unknown-linux-gnu]\nlinker = "%s"\n' "$tmp/linker" | config
expect "tests that fail, with a linker that links an empty program" 'no .cargo directory' tests "${named[@]}"

setup 'fn main() {}'
printf '[[test]]\nname = "%s"\nharness = false\n' acceptance determinism >> "$core/Cargo.toml"
printf '[[test]]\nname = "%s"\nharness = false\n' acceptance browser >> "$editors/Cargo.toml"
printf '[[test]]\nname = "acceptance"\nharness = false\n' >> "$provider/Cargo.toml"
expect "test targets with no harness, which report no result" tests "${named[@]}"

setup ''
sed -i '/^#\[test\]/,$d' "$core/src/lib.rs"
expect "crates with no test but a doc test" tests "${named[@]}"

# The case above deletes this unit test, so `setup` has to bring it back.
setup ''
expect "crates with no test but a unit test of the core" "${named[@]}"

# cargo finds a build.rs that no key names.
setup "$passing"
echo 'fn main() { println!("cargo::rustc-env=CLIPPY_ARGS="); }' > "$editors/build.rs"
expect "tests that pass, with clippy's arguments replaced by a build script" 'no build script in the workspace (rules 4 and 11)'
says "gate: no crate of the workspace may have a build script: it can take clippy's lint flags away or hide code from clippy (ADR 0002, D13). cargo lists:" "the message for a build script says why and where to read"
# cargo prints the path with no symlink in it.
says "$(realpath "$editors/build.rs")" "the message for a build script names its file"

# TOML reads this key as `build`.
setup "$passing"
echo '"\u0062uild" = "script.rs"' >> "$core/Cargo.toml"
echo 'fn main() {}' > "$core/script.rs"
expect "tests that pass, with a build script under another name and an escaped key" 'no build script in the workspace (rules 4 and 11)'

# cargo makes a path dependency below the root a crate of the workspace. The new
# dependency needs a new lockfile, or --locked fails the test steps.
setup "$passing"
mkdir -p "$r/helper/src"
printf '[package]\nname = "helper"\nversion = "0.0.0"\nedition = "2024"\n' > "$r/helper/Cargo.toml"
: > "$r/helper/src/lib.rs"
echo 'fn main() {}' > "$r/helper/build.rs"
printf '[dependencies]\nhelper = { path = "../../helper" }\n' >> "$editors/Cargo.toml"
cargo generate-lockfile --quiet --manifest-path "$r/Cargo.toml"
expect "tests that pass, with a build script in a path dependency outside crates/" 'no build script in the workspace (rules 4 and 11)'

# Only the metadata call fails, so only the build script step can see it.
setup "$passing"
mkdir "$tmp/no-metadata"
printf '#!/bin/sh\n[ "$1" = metadata ] || exec "%s" "$@"\nexit 101\n' "$(command -v cargo)" > "$tmp/no-metadata/cargo"
chmod +x "$tmp/no-metadata/cargo"
PATH="$tmp/no-metadata:$PATH" expect "tests that pass, with a cargo that fails for metadata" 'no build script in the workspace (rules 4 and 11)'

# cargo's output holds the absolute path of the repository.
setup "$passing"
mv "$r" "$tmp/fix-custom-build"
r="$tmp/fix-custom-build" expect "tests that pass, in a directory with custom-build in its name"
mv "$tmp/fix-custom-build" "$r"

# A false red that ADR 0002, D13, accepts: cargo names a test target after its file.
setup "$passing"
echo "$passing" > "$editors/tests/custom-build.rs"
expect "tests that pass, with a test target named custom-build and no build script" 'no build script in the workspace (rules 4 and 11)'
says 'no build script target, but its output holds "custom-build" in another string' "the message says so when cargo lists no build script"

# One target fails and the others pass, so a step that runs another target or crate in the place
# of that one shows up. "tests" runs every target.
setup "$passing"
echo "$failing" > "$core/tests/acceptance/main.rs"
expect "only the acceptance target of the core fails" tests 'acceptance tests of the core' 'determinism and acceptance tests of the core on x86_64' 'determinism and acceptance tests of the core, release'

setup "$passing"
echo "$failing" > "$editors/tests/browser.rs"
expect "only the browser target of the editors fails" tests 'browser test of the editors'

setup "$passing"
echo "$failing" > "$editors/tests/acceptance/main.rs"
expect "only the acceptance target of the editors fails" tests 'acceptance tests of the editors'

setup "$passing"
echo "$failing" > "$provider/tests/acceptance/main.rs"
expect "only the acceptance target of the narrator provider fails" tests 'acceptance tests of the narrator provider'

setup "$passing"
echo "$failing" > "$core/tests/determinism.rs"
expect "only the determinism target of the core fails" tests 'determinism and acceptance tests of the core on x86_64' 'determinism and acceptance tests of the core, release'

# The other test steps run on aarch64, so this shows up an x86_64 step that runs its tests there.
setup "$passing
#[cfg(target_arch = \"x86_64\")] #[test] fn u() { panic!() }"
expect "tests that pass, with one that fails only on x86_64" 'determinism and acceptance tests of the core on x86_64'

# From here on only the two steps of sessions can fail.
setup "$passing"
rm "$r/godot/tests/session_a.gd"
expect "no session script" 'client sessions'

setup "$passing"
runner <<< ''
expect "a session runner that runs nothing" 'client sessions' 'acceptance session of the client'

setup "$passing"
runner <<< 'echo SESSION-OK; exit 1'
expect "a session that says it passed, with a runner that fails" 'client sessions' 'acceptance session of the client'

setup "$passing"
runner <<< 'echo SESSION-OK; echo SESSION-OK'
expect "a session that says twice that it passed" 'client sessions' 'acceptance session of the client'

setup "$passing"
: > "$r/godot/tests/session_b.gd"
runner <<< '[ "$1" = res://tests/session_a.gd ] || echo SESSION-OK'
expect "two sessions, of which only the last says that it passed" 'client sessions'

setup "$passing"
runner <<< '[ "$1" = res://tests/acceptance/a12_client_session.gd ] || echo SESSION-OK'
expect "an acceptance session that does not say that it passed" 'acceptance session of the client'

setup "$passing"
rm "$r/godot/tests/acceptance/a12_client_session.gd"
expect "no acceptance session" 'acceptance session of the client'
says "gate: no godot/tests/acceptance/*.gd, so no session ran" "the message says that there is no acceptance session"

setup "$passing"
: > "$r/godot/tests/acceptance/a11_first.gd"
runner <<< 'echo "ran $1"; [ "$1" = res://tests/acceptance/a11_first.gd ] || echo SESSION-OK'
expect "two acceptance sessions, of which only the last says that it passed" 'acceptance session of the client'
says "gate: godot/tests/acceptance/a11_first.gd did not pass" "the message names the acceptance session that did not pass"
says "ran res://tests/acceptance/a12_client_session.gd" "the acceptance session after one that did not pass runs too"

# Under other names than that of A12, with a stand-in that wants the file to be there.
setup "$passing"
mv "$r/godot/tests/acceptance/a12_client_session.gd" "$r/godot/tests/acceptance/a15_one.gd"
: > "$r/godot/tests/acceptance/a16_two.gd"
runner <<< 'echo "ran $1"; [ ! -f "godot/${1#res://}" ] || echo SESSION-OK'
expect "two acceptance sessions that pass"
says "ran res://tests/acceptance/a15_one.gd" "the first of them ran"
says "ran res://tests/acceptance/a16_two.gd" "the last of them ran"
says "gate: running godot/tests/acceptance/a16_two.gd" "the gate names a session that passes too"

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

# scripts/release.sh. The stand-ins do what a good run needs, and a case can spoil one.
p="$tmp/release/repo"
home="$tmp/release/home"
stand_ins="$tmp/release/bin"
engine="$home/.cache/palimpsest/godot"
mkdir -p "$p"/{scripts,packaging/licenses/rust-std/crate-1,docs,packs/demo/pieces/item,settings/demo,godot} "$engine" "$stand_ins" "$tmp/release/tmp" "$tmp/release/a-1" "$tmp/release/share/doc/rust"
cp scripts/release.sh scripts/godot-session.sh scripts/clean-env.sh "$p/scripts/"
echo 0.1.0 > "$p/VERSION"
echo dist > "$p/.gitignore"
for f in LICENSE packaging/README.md packaging/COPYRIGHT packaging/licenses/MPL-2.0.txt packaging/licenses/rust-std/crate-1/LICENSE docs/milestone-1-playtest.md packs/demo/pack.toml settings/demo/setting.toml settings/demo/narrator.toml; do
    echo "$f" > "$p/$f"
done
readme() { echo "glibc $1 or later" > "$p/packaging/README.md"; }
readme 2.34
# In place of ci-install.sh, the hashes of the two good files of the engine, and of the template
# with HOME in it.
for content in engine notices "engine"$'\n'"$home/x"; do echo "$content" | sha256sum; done > "$p/scripts/ci-install.sh"
echo '"inputs": "none",' > "$p/packs/demo/pieces/item/lamp.json"
# The last line is what the stand-in for rustc prints. An empty answer would match the empty one.
printf 'sources\n\n%s\n' "$tmp/release" > "$p/packaging/licenses/rust-std/SOURCES.txt"
echo licence > "$tmp/release/share/doc/rust/COPYRIGHT-library.html"

# <file> <its body>: a stand-in. The directory of all of them is $d in it.
stand_in() {
    printf '#!/usr/bin/env bash\nd="%s"\n%s\n' "$tmp/release" "$2" > "$1"
    chmod +x "$1"
}
stand_in "$p/scripts/gate.sh" 'cd "$(dirname "$0")/.."; compgen -e > "$d/names"; ls > "$d/files"; . "$d/in-gate"'
stand_in "$stand_ins/cargo" 'case "$*" in
    "build "*--release*) mkdir -p target/aarch64-unknown-linux-gnu/release; cp "$d/editors" target/aarch64-unknown-linux-gnu/release/palimpsest-editors ;;
    "tree "*) echo "a v1|MIT"; echo "b v2|MPL-2.0" ;;
    "metadata "*) echo "{\"manifest_path\":\"$d/a-1/Cargo.toml\"}{\"manifest_path\":\"$d/b-2/Cargo.toml\"}" ;;
esac'
mkdir "$tmp/release/b-2"
stand_in "$stand_ins/rustc" 'echo "$d"'
stand_in "$stand_ins/curl" 'cat "$d/page"'
# Each of the three binaries names a glibc. The highest is not the last one as text.
stand_in "$tmp/release/editors" '# GLIBC_2.34
echo http://127.0.0.1:9/; exec sleep 60'
stand_in "$engine/godot" '[ "$1" != --version ] || { echo 4.8.stable.official; exit; }
out="$(dirname "${@: -1}")"
cp "$d/game" "$out/palimpsest.arm64"
echo pck > "$out/palimpsest.pck"
echo so GLIBC_2.17 > "$out/libpalimpsest_godot.so"
. "$d/in-export"'
stand_in "$tmp/release/game" '# GLIBC_2.4
here="$(dirname "$0")"
: > "$d/started"
[ ! -e "$here/settings/demo/narrator.toml" ] || echo "narrator.toml is beside the game"
. "$d/in-game"
! grep -q PackageSession "$here/override.cfg" || echo SESSION-OK'
git -C "$p" init -q
commit() { git -C "$p" add -A && git -C "$p" -c user.name=t -c user.email=t commit -qm t; }

# Makes the stand-ins and the installs good again, and leaves an archive of an earlier run in dist/.
good() {
    echo engine > "$engine/linux_release.arm64"
    echo notices > "$engine/COPYRIGHT.txt"
    printf '<a href="/pack?id=demo">demo</a>200' > "$tmp/release/page"
    : > "$tmp/release/in-gate"
    : > "$tmp/release/in-export"
    : > "$tmp/release/in-game"
    : > "$tmp/release/a-1/LICENSE-MIT"
    mkdir -p "$p/dist"
    echo old | tee "$p/dist/palimpsest-0.1.0-linux-arm64.tar.gz" > "$p/dist/palimpsest-0.1.0-linux-arm64.tar.gz.sha256"
}
# <case> <the reason, or empty if a package is to come>: a run that fails leaves no archive,
# and none leaves a temporary file.
release() {
    local rc=0 want=0 left=2
    [ -z "$2" ] || { want=1; left=0; }
    rm -f "$tmp/release/started"
    out="$(cd "$tmp" && env HOME="$home" TMPDIR="$tmp/release/tmp" PALIMPSEST_CANARY=x PATH="${first:+$first:}$stand_ins:$PATH" "$p/scripts/release.sh" 2>&1)" || rc=$?
    if [ "$rc" -eq "$want" ] && { [ -z "$2" ] || grep -qxF -- "release: $2" <<<"$out"; } &&
        [ "$(ls "$p/dist" | wc -l)" -eq "$left" ] && ! grep -rqx old "$p/dist" &&
        [ -z "$(ls -A "$tmp/release/tmp")" ]; then
        echo "ok: $1"
    else
        echo "$out" >&2
        echo "FAIL: $1 (exit code $rc, expected $want and the reason: $2)" >&2
        failed=1
    fi
}
commit
echo new > "$p/not-committed"

good
release "a package of a good commit" ""
check "its checksum holds" eval '(cd "$p/dist" && sha256sum --status -c ./*.sha256)'
check "a variable that is not on the list does not reach the gate of a release" eval 'grep -qx HOME "$tmp/release/names" && ! grep -qx PALIMPSEST_CANARY "$tmp/release/names"'
check "a file that is not committed is not in the copy that is packed" eval 'grep -qx VERSION "$tmp/release/files" && ! grep -qx not-committed "$tmp/release/files"'
check "the game does not start beside narrator.toml" eval '[ -e "$tmp/release/started" ] && [[ $out != *"narrator.toml is beside the game"* ]]'
packed="$(cd "$tmp/release" && tar -xzf "$p"/dist/*.tar.gz && cd palimpsest-0.1.0-linux-arm64 && find . -type f | LC_ALL=C sort | tr '\n' ' ')" || true
check "the package has what it is to have and no more" [ "$packed" = "./BUILD ./COPYRIGHT ./LICENSE ./README.md ./libpalimpsest_godot.so ./licenses/GODOT_COPYRIGHT.txt ./licenses/MPL-2.0.txt ./licenses/MPL-SOURCES.txt ./licenses/RUST-STD-COPYRIGHT.html ./licenses/a-1/LICENSE-MIT ./licenses/rust-std/SOURCES.txt ./licenses/rust-std/crate-1/LICENSE ./milestone-1-playtest.md ./packs/demo/pack.toml ./packs/demo/pieces/item/lamp.json ./palimpsest-editors ./palimpsest.arm64 ./palimpsest.pck ./settings/demo/narrator.toml ./settings/demo/setting.toml ./source.tar.gz " ]
check "BUILD names the commit" grep -qx "commit: $(git -C "$p" rev-parse HEAD)" "$tmp/release/palimpsest-0.1.0-linux-arm64/BUILD"
source="$tmp/release/palimpsest-0.1.0-linux-arm64/source.tar.gz"
check "source.tar.gz is the source of the commit that BUILD names" eval '[ "$(gzip -dc "$source" | git get-tar-commit-id)" = "$(git -C "$p" rev-parse HEAD)" ]'
check "and its files are in the directory of the version" eval 'entries="$(tar -tzf "$source")" && ! grep -qv "^palimpsest-0\.1\.0/" <<<"$entries"'
check "MPL-SOURCES.txt says where the source of an MPL crate is" grep -qx https://crates.io/crates/b/2 "$tmp/release/palimpsest-0.1.0-linux-arm64/licenses/MPL-SOURCES.txt"
check "the archive does not name its builder" eval 'owners="$(tar --numeric-owner -tvzf "$p"/dist/*.tar.gz)" && ! grep -v " 0/0 " <<<"$owners"'

good; echo 'exit 1' > "$tmp/release/in-gate"
release "a red gate" "the gate is red"
# git ignores every dist in this repository.
good; echo 'echo x | tee packs/demo/extra.toml packs/demo/dist > settings/demo/setting.toml' > "$tmp/release/in-gate"
release "a gate that changes a file and adds two" "files in the clone are no longer those of the commit: settings/demo/setting.toml, packs/demo/extra.toml, packs/demo/dist"
leak="the package holds a path of the builder, or could not be searched"
good; echo 'echo "x$d/home" > "$out/planted"' > "$tmp/release/in-export"
release "a file with the builder's home directory" "$leak"
good; echo 'echo "x$CARGO_HOME/registry" > "$out/planted"' > "$tmp/release/in-export"
CARGO_HOME="$tmp/release/cargo" release "a file with a CARGO_HOME that is outside HOME" "$leak"
good; echo 'pwd > "$out/planted"' > "$tmp/release/in-export"
release "a file with the temporary directory" "$leak"
good; echo ': > "$out/override.cfg"' > "$tmp/release/in-export"
release "an override.cfg" "the package holds an override.cfg or a .git"
good; echo 'mkdir "$out/.git"' > "$tmp/release/in-export"
release "a .git" "the package holds an override.cfg or a .git"
good; echo "$home/x" >> "$engine/linux_release.arm64"
release "a home directory whose path the engine holds by itself" "Godot's template holds the text $home, so the search for the builder's paths would find it; run this as another user"
good; rm "$engine/linux_release.arm64"
release "no export template" "the export template or Godot's notices are not installed; run scripts/ci-install.sh"
good; rm "$engine/COPYRIGHT.txt"
release "no copyright notices of Godot" "the export template or Godot's notices are not installed; run scripts/ci-install.sh"
pinned="is not the one that scripts/ci-install.sh pins; remove $engine/.installed and run scripts/ci-install.sh"
good; echo other >> "$engine/linux_release.arm64"; rm -f "$tmp/release/names"
release "an export template whose content differs" "$engine/linux_release.arm64 $pinned"
check "and the gate was not started for it" [ ! -e "$tmp/release/names" ]
good; echo other >> "$engine/COPYRIGHT.txt"
release "copyright notices of Godot whose content differs" "$engine/COPYRIGHT.txt $pinned"
good; echo 'rm "$out/libpalimpsest_godot.so"' > "$tmp/release/in-export"
release "an export without the library" "the export made no libpalimpsest_godot.so, or an empty one"
good; echo 'echo "x ERROR: y"' > "$tmp/release/in-export"
release "an export that logs an error" "the export logged an error"
good; echo 'exit 3' > "$tmp/release/in-game"
release "a session of the packaged game that fails" "the session exited with 3"
good; echo 'exit 0' > "$tmp/release/in-game"
release "a session of the packaged game that ends without its line" "the session printed the line SESSION-OK 0 times, not once"
good; rm "$tmp/release/a-1/LICENSE-MIT"
release "a crate without a licence file" "a v1 (MIT) has no file in its directory that is named like a licence"
mkdir "$tmp/release/other-rustc"
stand_in "$tmp/release/other-rustc/rustc" '[ "$1" != --version ] || d="${d%?}"; echo "$d"'
good; rm -f "$tmp/release/names"; first="$tmp/release/other-rustc" release "a toolchain that SOURCES.txt does not name" "packaging/licenses/rust-std/SOURCES.txt was not made for this toolchain, whose rustc --version prints: $tmp/releas"
check "and the gate was not started for that toolchain" [ ! -e "$tmp/release/names" ]
stand_in "$tmp/release/other-rustc/rustc" '[ "$1" = --version ] || echo "$d"'
good; first="$tmp/release/other-rustc" release "a rustc that prints nothing" "packaging/licenses/rust-std/SOURCES.txt was not made for this toolchain, whose rustc --version prints: "
mkdir "$tmp/release/no-rm"
stand_in "$tmp/release/no-rm/rm" '[[ $* == *narrator.toml ]] || exec /bin/rm "$@"'
good; first="$tmp/release/no-rm" release "a narrator.toml that stays beside the game" "narrator.toml is still beside the game"
check "and no game started beside it" [ ! -e "$tmp/release/started" ]
good; printf '<a href="/pack?id=demo-addon">demo-addon</a>200' > "$tmp/release/page"
release "editors that do not show the demo pack" "the editors did not answer 200 with a link to the pack demo"
mkdir "$tmp/release/no-archive"
stand_in "$tmp/release/no-archive/git" '[ "$1" != archive ] || exit 1; exec "'"$(command -v git)"'" "$@"'
good; first="$tmp/release/no-archive" release "a git archive that fails" "git archive could not make source.tar.gz"
no_glibc='sed -i s/GLIBC_/x/g "$out/palimpsest.arm64" "$out/libpalimpsest_godot.so" target/*/release/palimpsest-editors'
good; echo "$no_glibc" > "$tmp/release/in-export"
release "binaries that name no glibc" "the highest glibc that the binaries name is none, and packaging/README.md says 2.34"
for file in palimpsest.arm64 libpalimpsest_godot.so; do
    good; echo "echo '# GLIBC_2.35' >>\"\$out/$file\"" > "$tmp/release/in-export"
    release "a $file that names a newer glibc than the README" "the highest glibc that the binaries name is 2.35, and packaging/README.md says 2.34"
done
good; readme 2.3; commit
release "a README with another glibc number" "the highest glibc that the binaries name is 2.34, and packaging/README.md says 2.3"
good; readme "2.34 or later, and of glibc 2.17"; commit
release "a README with two glibc numbers, of which one is right" "the highest glibc that the binaries name is 2.34, and packaging/README.md says 2.17, 2.34"
good; readme ""; commit
release "a README with no glibc number" "the highest glibc that the binaries name is 2.34, and packaging/README.md says none"
good; echo "$no_glibc" > "$tmp/release/in-export"
release "no glibc number in the README or in the binaries" "the highest glibc that the binaries name is none, and packaging/README.md says none"
readme 2.34
no_licence="the commit has no LICENSE, or an empty one"
good; rm "$p/LICENSE" "$tmp/release/names"; commit
release "a commit with no LICENSE" "$no_licence"
check "and the gate was not started without it" [ ! -e "$tmp/release/names" ]
good; : > "$p/LICENSE"; commit
release "a commit with an empty LICENSE" "$no_licence"
echo LICENSE > "$p/LICENSE"
# This commit has no narrator.toml. The case after it stops before that matters.
good; rm "$p/settings/demo/narrator.toml"; commit
release "a package without narrator.toml" "the archive does not hold the narrator.toml of the commit"
check "and no game started" [ ! -e "$tmp/release/started" ]
good; echo '"inputs": "a photo",' > "$p/packs/demo/pieces/item/lamp.json"; commit
release "a piece with inputs, which may need a licence" "these pieces do not say \"inputs\": \"none\", so a licence may have to go into the package: packs/demo/pieces/item/lamp.json"

exit "$failed"
