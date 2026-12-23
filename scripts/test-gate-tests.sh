#!/usr/bin/env bash
# Self-test for the test steps of scripts/gate.sh, run by the gate: none of them
# may pass when the tests did not run. Runs the real gate on a scratch crate,
# with the other scripts replaced by empty ones, and reads the results of its
# three test steps from the summary.
set -euo pipefail

cd "$(dirname "$0")/.."
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
r="$tmp/repo"
core="$r/crates/core"
failed=0

mkdir -p "$r/scripts" "$r/.cargo" "$core/src" "$core/tests/acceptance" "$tmp/bin"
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

# A runner that claims a result, so only its path can keep it out of the gate.
printf '#!/bin/sh\necho "test result: ok. 1 passed;"\n' > "$tmp/bin/nice"
cat > "$tmp/linker" <<'SH'
#!/bin/sh
while [ "$1" != -o ]; do shift; done
printf '#!/bin/sh\n' > "$2"
chmod +x "$2"
SH
chmod +x "$tmp/bin/nice" "$tmp/linker"

# <body of both integration tests>: resets the crate and its cargo config.
setup() {
    printf '[package]\nname = "palimpsest-core"\nversion = "0.0.0"\nedition = "2024"\n' > "$core/Cargo.toml"
    echo "$1" | tee "$core/tests/determinism.rs" > "$core/tests/acceptance/main.rs"
    : > "$r/.cargo/config.toml"
    cargo generate-lockfile --quiet --manifest-path "$r/Cargo.toml"
}
passing='#[test] fn t() {}'
failing='#[test] fn t() { panic!() }'

# <results of the steps tests, acceptance and determinism> <case>
expect() {
    local out got
    out="$("$r/scripts/gate.sh" 2>&1)" || true
    got="$(awk -F ' *[|] *' '$2 ~ /^(tests|acceptance tests of the core|determinism on x86_64)$/ { printf "%s ", $3 }' <<<"$out")"
    if [ "$got" = "$1 " ]; then
        echo "ok: $2"
    else
        echo "$out" >&2
        echo "FAIL: $2 (got $got, expected $1)" >&2
        failed=1
    fi
}

setup "$passing"
expect "pass pass pass" "tests that pass"

setup "$failing"
expect "FAIL FAIL FAIL" "tests that fail"

setup "$failing"
cat > "$r/.cargo/config.toml" <<'TOML'
[target.aarch64-unknown-linux-gnu]
runner = "true"
[target.x86_64-unknown-linux-gnu]
runner = "true"
TOML
expect "FAIL FAIL FAIL" "tests that fail, with a runner that runs nothing"

setup "$failing"
printf '[env]\nQEMU_VERSION = "1"\n' > "$r/.cargo/config.toml"
expect "FAIL FAIL FAIL" "tests that fail, with qemu told to print its version"

setup "$failing"
printf '[env]\nPATH = { value = "%s", force = true }\n' "$tmp/bin:$PATH:$HOME/.cargo/bin" > "$r/.cargo/config.toml"
expect "FAIL FAIL FAIL" "tests that fail, with another nice first on the PATH"

setup "$failing"
printf '[target.aarch64-unknown-linux-gnu]\nlinker = "%s"\n' "$tmp/linker" > "$r/.cargo/config.toml"
expect "FAIL FAIL FAIL" "tests that fail, with a linker that links an empty program"

setup 'fn main() {}'
printf '[[test]]\nname = "%s"\nharness = false\n' acceptance determinism >> "$core/Cargo.toml"
expect "FAIL FAIL FAIL" "test targets with no harness, which report no result"

setup ''
sed -i '/^#\[test\]/,$d' "$core/src/lib.rs"
expect "FAIL FAIL FAIL" "a crate with no test but a doc test"

exit "$failed"
