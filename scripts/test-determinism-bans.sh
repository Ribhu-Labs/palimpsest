#!/usr/bin/env bash
# Self-test for scripts/core-bans.sh and scripts/clippy/clippy.toml, run by the
# gate. Clippy ignores a misspelled method path without a word, so a ban counts
# only once it has been seen to fire. Runs the gate's bans command on a scratch
# crate, and fails unless clippy reports every entry of clippy.toml, refuses an
# #[allow] of each forbidden lint, and accepts what clippy.toml prescribes.
set -euo pipefail

cd "$(dirname "$0")/.."
conf="$PWD/scripts/clippy"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

# Every string in the file, comments left out, is a path.
if ! entries="$(sed 's/#.*//' "$conf/clippy.toml" | grep -oE "[\"'][^\"']+[\"']" | tr -d "\"'")"; then
    echo "test-determinism-bans: clippy.toml bans nothing" >&2
    exit 1
fi

mkdir "$tmp/src"
# The same crate name, so that the command below is the gate's own.
printf '[package]\nname = "palimpsest-core"\nedition = "2024"\n[workspace]\n' > "$tmp/Cargo.toml"
{
    echo '#![allow(deprecated)]'
    n=0
    while IFS= read -r entry; do
        n=$((n + 1))
        case "${entry##*::}" in  # a type starts with a capital, a method does not
            [A-Z]*) echo "pub use $entry as T$n;" ;;
            *) echo "pub fn f$n() { let _ = $entry; }" ;;
        esac
    done <<<"$entries"
} > "$tmp/src/lib.rs"
cargo generate-lockfile --quiet --manifest-path "$tmp/Cargo.toml"

bans() { scripts/core-bans.sh --manifest-path "$tmp/Cargo.toml" --target-dir "$tmp/target" 2>&1; }

if out="$(bans)"; then
    echo "test-determinism-bans: clippy accepted a crate that uses every banned path" >&2
    exit 1
fi
if grep -q '^error\[E' <<<"$out"; then
    echo "$out" >&2
    echo "test-determinism-bans: the scratch crate does not compile, so a path in clippy.toml is wrong" >&2
    exit 1
fi

failed=0
while IFS= read -r entry; do
    if ! grep -qE "^error: use of a disallowed (method|type) \`$entry\`" <<<"$out"; then
        echo "test-determinism-bans: $entry is in clippy.toml but its ban does not fire" >&2
        failed=1
    fi
done <<<"$entries"
if [ "$failed" -ne 0 ]; then
    echo "$out" >&2
    exit 1
fi

# Without -F, every use above is still an error, but an #[allow] turns it off.
cat > "$tmp/src/lib.rs" <<'EOF'
#[allow(clippy::disallowed_methods)]
pub fn method(x: f64) -> f64 { x.sin() }
#[allow(clippy::disallowed_types)]
pub fn ty() -> std::collections::HashMap<u8, u8> { Default::default() }
#[allow(unsafe_code)]
pub fn foreign() { unsafe {} }
EOF
out="$(bans)" || true
for lint in clippy::disallowed_methods clippy::disallowed_types unsafe_code; do
    if ! grep -q "^error\[E0453\]: allow($lint) incompatible with previous forbid" <<<"$out"; then
        echo "$out" >&2
        echo "test-determinism-bans: $lint is not forbidden, so an #[allow] turns it off" >&2
        exit 1
    fi
done

cat > "$tmp/src/lib.rs" <<'EOF'
pub fn min(a: f64, b: f64) -> f64 { if a < b { a } else { b } }
pub fn max(a: f64, b: f64) -> f64 { if a > b { a } else { b } }
pub fn clamp(x: f64, lo: f64, hi: f64) -> f64 { if x < lo { lo } else if x > hi { hi } else { x } }
pub fn clamp01(x: f64) -> f64 { if x < 0.0 { 0.0 } else if x > 1.0 { 1.0 } else { x } }
EOF
if ! out="$(bans)"; then
    echo "$out" >&2
    echo "test-determinism-bans: the bans refuse a comparison that clippy.toml prescribes" >&2
    exit 1
fi
echo "test-determinism-bans: all $(wc -l <<<"$entries") bans fire"
