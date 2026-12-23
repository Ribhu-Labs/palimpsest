#!/usr/bin/env bash
# The one place where CI installs toolchains. The workflow runs it before the
# gate. A developer runs it before the first gate, and again whenever Cargo.lock,
# rust-toolchain.toml or this script changes: the gate itself is offline. Pin each
# install to an exact version, and check a download's SHA-256 (AGENTS.md, rule 11).
#
# For aarch64 Linux only. Needs no root and is safe to run again. The paths it
# installs to carry no version, because main's gate can run after a PR's copy of
# this script (docs/adr/0002-rust-workspace-determinism-and-ci-installs.md).
set -euo pipefail

cd "$(dirname "$0")/.."

# So that the CI log shows the image.
cat /etc/os-release
id
uname -m

for tool in curl sha256sum dpkg-deb cc flock; do
    command -v "$tool" >/dev/null || { echo "ci-install: $tool is missing; install it first" >&2; exit 1; }
done

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

fetch() {  # fetch <url> <sha256> <file>
    curl -fsSL --proto '=https' --proto-redir '=https' --retry 3 -o "$3" "$1"
    echo "$2  $3" | sha256sum -c -
}

# Rust. rust-toolchain.toml pins the version, and rustup checks each component
# against the hash in the channel manifest.
export PATH="$PATH:$HOME/.cargo/bin"
if ! command -v rustup >/dev/null; then
    fetch https://static.rust-lang.org/rustup/archive/1.29.4/aarch64-unknown-linux-gnu/rustup-init \
        62688ed6e38d7331725d3d7d6029811188350be85d74f07f6edf22929a8a9125 "$tmp/rustup-init"
    chmod +x "$tmp/rustup-init"
    "$tmp/rustup-init" -y -q --no-modify-path --profile minimal --default-toolchain none
fi
rustup toolchain install
cargo fetch --locked

# What the gate's x86_64 step links against and runs under. Every worktree of this
# user shares the directory, so another worktree's gate may be using it now.
x86="$HOME/.cache/palimpsest/x86_64"
snap=https://snapshot.debian.org/archive/debian/20261222T083242Z/pool/main
debs="\
q/qemu/qemu-user-static_7.2+dfsg-7+deb12u18+b3_arm64.deb e420c417c12b42ca774795b62888d5388da0e08c1ef263dea1490e5ce4e32a0b
c/cross-toolchain-base/libc6-amd64-cross_2.36-8cross1_all.deb e410f3d2da35bccf757976d38e6a309d4d94d25c0dfde565a9662e3f75951b2c
c/cross-toolchain-base/libc6-dev-amd64-cross_2.36-8cross1_all.deb 197b497ed91056e6c4093b0972296199260424f24943d7108a8124cc7de750d6
g/gcc-12-cross/libgcc-s1-amd64-cross_12.2.0-14cross1_all.deb b432ba4cfc37d81fc9efe03da3c706eaa64859513f496397c56d11c08262994f"
# If how they are unpacked changes but no pin does, change the stamp as well.
stamp="$snap
$debs"

mkdir -p "${x86%/*}"
exec 9>"$x86.lock"  # held until this script exits
flock 9
if [ "$(cat "$x86/.installed" 2>/dev/null)" != "$stamp" ]; then
    trap 'rm -rf "$tmp" "$x86.new"' EXIT
    rm -rf "$x86.new" "$x86.old"
    mkdir "$x86.new"
    while read -r path sha; do
        fetch "$snap/$path" "$sha" "$tmp/x.deb"
        dpkg-deb -x "$tmp/x.deb" "$x86.new"
    done <<<"$debs"
    ln -s libgcc_s.so.1 "$x86.new/usr/x86_64-linux-gnu/lib/libgcc_s.so"
    echo "$stamp" >"$x86.new/.installed"
    # shortcut: two renames, so for an instant the path is missing; use
    # `mv --exchange` once CI's image has coreutils 9.5.
    if [ -e "$x86" ]; then mv -T "$x86" "$x86.old"; fi
    mv -T "$x86.new" "$x86"
    rm -rf "$x86.old"
fi
