#!/usr/bin/env bash
# Self-test for three parts of scripts/gate.sh, run by the gate: no test step may
# pass when the tests did not run, a .cargo directory fails the gate, and so does a
# build script of a workspace crate, or a cargo that fails when asked for one. Runs
# the real gate on two scratch crates, with the other scripts replaced by empty
# ones, and reads the results of those six steps from the summary. The tests still
# run when the .cargo step or the build script step fails, so each step is judged on
# its own.
set -euo pipefail

cd "$(dirname "$0")/.."
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
r="$tmp/repo"
core="$r/crates/core"
editors="$r/crates/editors"
failed=0

mkdir -p "$r/scripts" "$core/src" "$core/tests/acceptance" "$editors/src" "$editors/tests" "$tmp/bin"
for f in scripts/*.sh; do
    printf '#!/bin/sh\n' > "$r/$f"
    chmod +x "$r/$f"
done
cp scripts/gate.sh "$r/scripts/gate.sh"
cp rust-toolchain.toml "$r/"
printf '[workspace]\nresolver = "3"\nmembers = ["crates/*"]\n' > "$r/Cargo.toml"
# rustdoc calls a doc test passed when its runner only exits 0, so the crate has
# one: it must not count as a test that ran.
cat > "$core/src/lib.rs" <<'RS'
//! ```
//! assert_eq!(1 + 1, 2);
//! ```
#[test]
fn unit() {}
RS
: > "$editors/src/lib.rs"

# A runner that claims a result, so only its path can keep it out of the gate.
printf '#!/bin/sh\necho "test result: ok. 1 passed;"\n' > "$tmp/bin/nice"
cat > "$tmp/linker" <<'SH'
#!/bin/sh
while [ "$1" != -o ]; do shift; done
printf '#!/bin/sh\n' > "$2"
chmod +x "$2"
SH
chmod +x "$tmp/bin/nice" "$tmp/linker"

# <body of all integration tests>: resets the crates, and removes .cargo and what
# the cases with a build script add.
setup() {
    printf '[package]\nname = "palimpsest-core"\nversion = "0.0.0"\nedition = "2024"\n' > "$core/Cargo.toml"
    printf '[package]\nname = "palimpsest-editors"\nversion = "0.0.0"\nedition = "2024"\n' > "$editors/Cargo.toml"
    echo "$1" | tee "$core/tests/determinism.rs" "$editors/tests/browser.rs" > "$core/tests/acceptance/main.rs"
    rm -rf "$r/.cargo" "$r/helper" "$editors/build.rs" "$core/script.rs"
    cargo generate-lockfile --quiet --manifest-path "$r/Cargo.toml"
}
passing='#[test] fn t() {}'
failing='#[test] fn t() { panic!() }'

# [<file name>]: makes it a cargo config of the scratch repository, from stdin.
config() {
    mkdir "$r/.cargo"
    cat > "$r/.cargo/${1:-config.toml}"
}

# <results of the steps .cargo, build script, tests, acceptance, browser and
# determinism> <case>
expect() {
    local out got
    out="$("$r/scripts/gate.sh" 2>&1)" || true
    got="$(awk -F ' *[|] *' '$2 ~ /^(no [.]cargo directory|no build script in the workspace [(]rules 4 and 11[)]|tests|acceptance tests of the core|browser test of the editors|determinism on x86_64)$/ { printf "%s ", $3 }' <<<"$out")"
    if [ "$got" = "$1 " ]; then
        echo "ok: $2"
    else
        echo "$out" >&2
        echo "FAIL: $2 (got $got, expected $1)" >&2
        failed=1
    fi
}

setup "$passing"
expect "pass pass pass pass pass pass" "tests that pass"

# cargo still reads the old file name.
setup "$passing"
printf '[env]\nCLIPPY_ARGS = { value = "", force = true }\n' | config config
expect "FAIL pass pass pass pass pass" "tests that pass, with clippy's arguments replaced in .cargo/config"

setup "$failing"
expect "pass pass FAIL FAIL FAIL FAIL" "tests that fail"

setup "$failing"
config <<'TOML'
[target.aarch64-unknown-linux-gnu]
runner = "true"
[target.x86_64-unknown-linux-gnu]
runner = "true"
TOML
expect "FAIL pass FAIL FAIL FAIL FAIL" "tests that fail, with a runner that runs nothing"

setup "$failing"
printf '[env]\nQEMU_VERSION = "1"\n' | config
expect "FAIL pass FAIL FAIL FAIL FAIL" "tests that fail, with qemu told to print its version"

setup "$failing"
printf '[env]\nPATH = { value = "%s", force = true }\n' "$tmp/bin:$PATH:$HOME/.cargo/bin" | config
expect "FAIL pass FAIL FAIL FAIL FAIL" "tests that fail, with another nice first on the PATH"

setup "$failing"
printf '[target.aarch64-unknown-linux-gnu]\nlinker = "%s"\n' "$tmp/linker" | config
expect "FAIL pass FAIL FAIL FAIL FAIL" "tests that fail, with a linker that links an empty program"

setup 'fn main() {}'
printf '[[test]]\nname = "%s"\nharness = false\n' acceptance determinism >> "$core/Cargo.toml"
printf '[[test]]\nname = "browser"\nharness = false\n' >> "$editors/Cargo.toml"
expect "pass pass FAIL FAIL FAIL FAIL" "test targets with no harness, which report no result"

setup ''
sed -i '/^#\[test\]/,$d' "$core/src/lib.rs"
expect "pass pass FAIL FAIL FAIL FAIL" "crates with no test but a doc test"

# cargo finds a build.rs that no key names.
setup "$passing"
echo 'fn main() { println!("cargo::rustc-env=CLIPPY_ARGS="); }' > "$editors/build.rs"
expect "pass FAIL pass pass pass pass" "tests that pass, with clippy's arguments replaced by a build script"

# TOML reads this key as `build`.
setup "$passing"
echo '"\u0062uild" = "script.rs"' >> "$core/Cargo.toml"
echo 'fn main() {}' > "$core/script.rs"
expect "pass FAIL pass pass pass pass" "tests that pass, with a build script under another name and an escaped key"

# cargo makes a path dependency below the root a crate of the workspace. The new
# dependency needs a new lockfile, or --locked fails the test steps.
setup "$passing"
mkdir -p "$r/helper/src"
printf '[package]\nname = "helper"\nversion = "0.0.0"\nedition = "2024"\n' > "$r/helper/Cargo.toml"
: > "$r/helper/src/lib.rs"
echo 'fn main() {}' > "$r/helper/build.rs"
printf '[dependencies]\nhelper = { path = "../../helper" }\n' >> "$editors/Cargo.toml"
cargo generate-lockfile --quiet --manifest-path "$r/Cargo.toml"
expect "pass FAIL pass pass pass pass" "tests that pass, with a build script in a path dependency outside crates/"

# Only the metadata call fails, so only the build script step can see it.
setup "$passing"
mkdir "$tmp/no-metadata"
printf '#!/bin/sh\n[ "$1" = metadata ] || exec "%s" "$@"\nexit 101\n' "$(command -v cargo)" > "$tmp/no-metadata/cargo"
chmod +x "$tmp/no-metadata/cargo"
PATH="$tmp/no-metadata:$PATH" expect "pass FAIL pass pass pass pass" "tests that pass, with a cargo that fails for metadata"

exit "$failed"
