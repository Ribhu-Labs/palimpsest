#!/usr/bin/env bash
# Self-test for scripts/clippy/clippy.toml, run by the gate. Clippy ignores a
# misspelled method path without a word, so a ban counts only once it has been
# seen to fire. Builds a scratch crate with one use of every entry, runs the
# gate's bans command on it, and fails unless clippy reports every entry.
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

if out="$(CLIPPY_CONF_DIR="$conf" cargo clippy --manifest-path "$tmp/Cargo.toml" --target-dir "$tmp/target" \
    -p palimpsest-core --lib --locked -- \
    -D warnings -F clippy::disallowed_methods -F clippy::disallowed_types 2>&1)"; then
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
echo "test-determinism-bans: all $(wc -l <<<"$entries") bans fire"
