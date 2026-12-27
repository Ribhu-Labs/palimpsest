#!/usr/bin/env bash
# The one place where CI installs toolchains. The workflow runs it before the
# gate. A developer runs it before the first gate, and again whenever Cargo.lock,
# rust-toolchain.toml or this script changes: the gate itself is offline. Pin each
# install to an exact version, and check a download's SHA-256 (AGENTS.md, rule 11).
#
# For aarch64 Linux only. Needs no root and is safe to run again. Run as root on
# Debian 12, as CI is assumed to do, it also installs system packages, for which it
# has no SHA-256 (ADR 0014, D8). The paths it installs to carry no version, because
# main's gate can run after a PR's copy of this script
# (docs/adr/0002-rust-workspace-determinism-and-ci-installs.md, 0014 for the browser,
# 0015 for Godot and 0017 for its export template).
set -euo pipefail

cd "$(dirname "$0")/.."

# So that the CI log shows the image.
cat /etc/os-release
id
uname -m

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

# CI's image is assumed to be node:24-bookworm, which lacks libraries that the browser
# links against. The date pins every version. Elsewhere this script installs no system
# package, and names what is missing.
if [ "$(id -u)" = 0 ] && [ "$(. /etc/os-release && echo "$ID ${VERSION_ID:-}")" = "debian 12" ]; then
    day=20261215T000000Z
    printf 'deb [check-valid-until=no] http://snapshot.debian.org/archive/%s/%s %s main\n' \
        debian $day bookworm debian-security $day bookworm-security >"$tmp/snap.list"
    apt=(apt-get -qq -o Dir::Etc::sourcelist="$tmp/snap.list" -o Dir::Etc::sourceparts=-)
    "${apt[@]}" update
    DEBIAN_FRONTEND=noninteractive "${apt[@]}" install -y --no-install-recommends unzip \
        libasound2 libatk1.0-0 libatspi2.0-0 libdbus-1-3 libexpat1 libgbm1 libglib2.0-0 libnspr4 \
        libnss3 libx11-6 libxcb1 libxcomposite1 libxdamage1 libxext6 libxfixes3 libxkbcommon0 libxrandr2
fi

for tool in curl sha256sum dpkg-deb cc flock unzip python3; do
    command -v "$tool" >/dev/null || { echo "ci-install: $tool is missing; install it first" >&2; exit 1; }
done

fetch() {  # fetch <url> <sha256> <file> [range of bytes]
    curl -fsSL --proto '=https' --proto-redir '=https' --retry 3 ${4:+--range "$4"} -o "$3" "$1"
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

# Every worktree of this user shares the directories below, so another
# worktree's gate may be using them now.
cache="$HOME/.cache/palimpsest"
mkdir -p "$cache"
exec 9>"$cache/x86_64.lock"  # for all of them, held until this script exits
flock 9

# install_dir <directory> <stamp> <function that fills the directory given to it>
install_dir() {
    [ "$(cat "$1/.installed" 2>/dev/null)" != "$2" ] || return 0
    rm -rf "$1.new" "$1.old"
    mkdir "$1.new"
    "$3" "$1.new"
    echo "$2" >"$1.new/.installed"
    # shortcut: two renames, so for an instant the path is missing; use
    # `mv --exchange` once CI's image has coreutils 9.5.
    if [ -e "$1" ]; then mv -T "$1" "$1.old"; fi
    mv -T "$1.new" "$1"
    rm -rf "$1.old"
}
trap 'rm -rf "$tmp" "$cache"/*.new' EXIT

# What the gate's x86_64 step links against and runs under.
snap=https://snapshot.debian.org/archive/debian/20261222T083242Z/pool/main
debs="\
q/qemu/qemu-user-static_7.2+dfsg-7+deb12u18+b3_arm64.deb e420c417c12b42ca774795b62888d5388da0e08c1ef263dea1490e5ce4e32a0b
c/cross-toolchain-base/libc6-amd64-cross_2.36-8cross1_all.deb e410f3d2da35bccf757976d38e6a309d4d94d25c0dfde565a9662e3f75951b2c
c/cross-toolchain-base/libc6-dev-amd64-cross_2.36-8cross1_all.deb 197b497ed91056e6c4093b0972296199260424f24943d7108a8124cc7de750d6
g/gcc-12-cross/libgcc-s1-amd64-cross_12.2.0-14cross1_all.deb b432ba4cfc37d81fc9efe03da3c706eaa64859513f496397c56d11c08262994f"
x86_64() {
    local path sha
    while read -r path sha; do
        fetch "$snap/$path" "$sha" "$tmp/x.deb"
        dpkg-deb -x "$tmp/x.deb" "$1"
    done <<<"$debs"
    ln -s libgcc_s.so.1 "$1/usr/x86_64-linux-gnu/lib/libgcc_s.so"
}
# If how a directory is filled changes but no pin does, change its stamp as well.
install_dir "$cache/x86_64" "$snap
$debs" x86_64

# The engine that the client runs in. AGENTS.md pins it. Beside it, for scripts/release.sh:
# the export template of the same release, and the engine's copyright notices. The template is
# one member of an archive of 1.35 GB, so only its bytes are fetched, and they are raw deflate
# (ADR 0017).
godot_release=https://github.com/godotengine/godot/releases/download/4.8-stable
godot_zip="$godot_release/Godot_v4.8-stable_linux.arm64.zip"
godot_sha=0d9b5588338eec74d190e0b48f2c5667a67dbfc6571be2ef1372a1363fdda8eb
template_bytes=761864453-790257140
template_deflate_sha=486ff8c6475fa8fcdaf0f69cff7d03d50ed41343d5fbeb20ca32f37536e73589
template_sha=db7d7d06119746bfc039cf647f54cf751326271d172c1a9c668e74eaac99d15b
notices=https://raw.githubusercontent.com/godotengine/godot/4.8-stable/COPYRIGHT.txt
notices_sha=6acd88cfabbcdca0e435cb90b2f90145e06bdd84231b63a420a9ee3585f1a07a
godot() {
    fetch "$godot_zip" "$godot_sha" "$tmp/x.zip"
    unzip -q "$tmp/x.zip" -d "$1"
    mv "$1/Godot_v4.8-stable_linux.arm64" "$1/godot"
    fetch "$godot_release/Godot_v4.8-stable_export_templates.tpz" "$template_deflate_sha" "$tmp/x.deflate" "$template_bytes"
    python3 -I -c 'import sys,zlib;sys.stdout.buffer.write(zlib.decompress(open(sys.argv[1],"rb").read(),-15))' \
        "$tmp/x.deflate" >"$1/linux_release.arm64"
    echo "$template_sha  $1/linux_release.arm64" | sha256sum -c -
    chmod +x "$1/linux_release.arm64"
    fetch "$notices" "$notices_sha" "$1/COPYRIGHT.txt"
}
install_dir "$cache/godot" "$godot_zip $godot_sha
$template_sha
$notices_sha" godot

# The browser of the editors' test, and the driver that the test speaks to. The
# publisher gives no hash: these were computed after a download (ADR 0014).
chrome=https://storage.googleapis.com/chrome-for-testing-public/159.0.8154.112/linux-arm64
zips="\
chrome-headless-shell-linux-arm64.zip c9133d3f2ab193c266b6b5611e65d30813c8168896e15d00440df4030757bd00
chromedriver-linux-arm64.zip 2e8fe68aceaf8dbcb2333ea7340f94e7c1804cbab17cb425b14da5dba5ddf8af"
browser() {
    local zip sha
    while read -r zip sha; do
        fetch "$chrome/$zip" "$sha" "$tmp/x.zip"
        unzip -q "$tmp/x.zip" -d "$1"
    done <<<"$zips"
}
install_dir "$cache/chrome" "$chrome
$zips" browser
missing="$(ldd "$cache"/chrome/*/chrome-headless-shell "$cache"/chrome/*/chromedriver | awk '/not found/ { print $1 }' | sort -u)"
if [ -n "$missing" ]; then
    echo "ci-install: the browser needs these libraries; install the packages that have them:" >&2
    echo "$missing" >&2
    exit 1
fi
