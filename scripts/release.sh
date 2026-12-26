#!/usr/bin/env bash
# Builds the release package of HEAD for Linux arm64, checks it, and leaves the archive and
# its checksum in dist/: ./scripts/release.sh
# It publishes nothing and downloads nothing; run scripts/ci-install.sh first. Why each step is
# as it is, and what the check does not show: docs/adr/0017-release-package.md

# Unsets the caller's functions, and its variables that are not on a list (ADR 0002, D14).
. "$(dirname "$0")/clean-env.sh" || exit 2
set -euo pipefail

cd "$(dirname "$0")/.."
# For fail, godot, judge and signed.
. scripts/godot-session.sh

[ "$#" -eq 0 ] || fail "it takes no argument: it packs the last commit"

root="$PWD"
installed="$HOME/.cache/palimpsest/godot"
triple=aarch64-unknown-linux-gnu
editors=
# With no symlink in it, because that is how it would get into a file of the package.
run="$(realpath "$(mktemp -d)")"
trap '[ -z "$editors" ] || kill "$editors" || true; rm -rf "$run"' EXIT

# The package is made from a clone, so that no uncommitted file of the worktree gets in.
src="$run/src"
commit="$(git rev-parse HEAD)"
git clone -q "$root" "$src"
[ "$(git -C "$src" rev-parse HEAD)" = "$commit" ] || fail "the clone is not at $commit"
version="$(<"$src/VERSION")"
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || fail "VERSION does not hold one version"
name="palimpsest-$version-linux-arm64"
rm -f "dist/$name.tar.gz" "dist/$name.tar.gz.sha256"

# What needs no build comes before the gate, which takes minutes.
[ -s "$installed/linux_release.arm64" ] && [ -s "$installed/COPYRIGHT.txt" ] ||
    fail "the export template or Godot's notices are not installed; run scripts/ci-install.sh"
! grep -qaF -- "$HOME" "$installed/linux_release.arm64" ||
    fail "Godot's template holds the text $HOME, so the search for the builder's paths would find it; run this as another user"
cd "$src"
pieces="$(find packs -path '*/pieces/*' -name '*.json' -exec grep -LE '"inputs": *"none"' {} +)" || true
[ -z "$pieces" ] || fail "these pieces have inputs other than \"none\", so their licences have to go into the package: $pieces"

scripts/gate.sh || fail "the gate is red"

# The export takes the release library, and the Godot that makes it loads the debug one.
export PATH="$PATH:$HOME/.cargo/bin" CARGO_NET_OFFLINE=true RUSTUP_AUTO_INSTALL=0
cargo build --locked --target "$triple" --target-dir target -p palimpsest-godot
RUSTFLAGS="--remap-path-prefix=$HOME=/home --remap-path-prefix=$run=/build" \
    cargo build --locked --release --target "$triple" --target-dir target -p palimpsest-godot -p palimpsest-editors

package="$run/package/$name"
mkdir -p "$package/licenses" "$run/data/godot/export_templates/4.8.stable" godot/.godot
ln -s "$installed/linux_release.arm64" "$run/data/godot/export_templates/4.8.stable/"
binary="$installed/godot"
# Without it an export of a project that was never imported can crash (ADR 0015, D4).
echo res://palimpsest.gdextension >godot/.godot/extension_list.cfg
judge export --path godot --export-release linux-arm64 "$package/palimpsest.arm64"
for file in palimpsest.arm64 palimpsest.pck libpalimpsest_godot.so; do
    [ -s "$package/$file" ] || fail "the export made no $file"
done

# All that ran since could write here. In the two directories left out cargo and Godot keep their own.
changed="$(git status --porcelain --ignored --untracked-files=all -- . ':!target' ':!godot/.godot' | cut -c4-)"
[ -z "$changed" ] || fail "files in the clone are no longer those of the commit: ${changed//$'\n'/, }"

cp "target/$triple/release/palimpsest-editors" packaging/README.md packaging/COPYRIGHT docs/milestone-*-playtest.md "$package/"
cp -r packs settings "$package/"
printf '%s\n' "version: $version" "commit: $commit" "godot: $(godot --version)" "rustc: $(rustc --version)" "target: $triple" >"$package/BUILD"

# The licences of what is linked in (ADR 0017, D8).
cp packaging/licenses/MPL-2.0.txt "$package/licenses/"
cp "$installed/COPYRIGHT.txt" "$package/licenses/GODOT_COPYRIGHT.txt"
cp "$(rustc --print sysroot)/share/doc/rust/COPYRIGHT-library.html" "$package/licenses/RUST-STD-COPYRIGHT.html"
sources="$package/licenses/MPL-SOURCES.txt"
cat >"$sources" <<'TXT'
The game's library holds these crates under the Mozilla Public License 2.0, unmodified. The
licence is in MPL-2.0.txt. Their source is at these addresses:

TXT
declare -A directories
while IFS= read -r directory; do
    directories[${directory##*/}]="$directory"
done < <(cargo metadata --locked --offline --format-version 1 | grep -oP '"manifest_path":"\K[^"]*(?=/Cargo\.toml")')
crates="$(cargo tree --locked --offline -e normal,no-proc-macro --target "$triple" -p palimpsest-godot -p palimpsest-editors --prefix none --format '{p}|{l}' | sed 's/ (\*)$//' | sort -u)"
[ -n "$crates" ] || fail "cargo lists no crate"
while IFS='|' read -r crate licence; do
    # An empty line stands between two trees, and a crate of this repository has its path.
    [[ -n $crate && $crate != *" ($src/"* ]] || continue
    [ "$licence" != MPL-2.0 ] || echo "https://crates.io/crates/${crate/ v//}" >>"$sources"
    directory="${directories[${crate/ v/-}]:-}"
    [ -n "$directory" ] || fail "cargo does not say where $crate is"
    texts=()
    while IFS= read -r -d '' text; do
        texts+=("$text")
    done < <(find "$directory" -maxdepth 1 -type f \( -iname 'license*' -o -iname 'copying*' -o -iname 'notice*' -o -iname 'unlicense*' \) -print0)
    if [ "${#texts[@]}" -gt 0 ]; then
        mkdir "$package/licenses/${crate/ v/-}"
        cp "${texts[@]}" "$package/licenses/${crate/ v/-}/"
    else
        [ "$licence" = MPL-2.0 ] || fail "$crate ($licence) has no licence file"
    fi
done <<<"$crates"
cat >>"$sources" <<'TXT'

Those crates come from https://github.com/godot-rust/gdext. The source of the engine, which has
other licences (GODOT_COPYRIGHT.txt), is at https://github.com/godotengine/godot/tree/4.8-stable
TXT

# grep prints the names of such files. 1 is "none", and more is a search that could not run.
rc=0
grep -rlaF -e "$HOME" -e "$run" "$package" || rc=$?
[ "$rc" -eq 1 ] || fail "the package holds a path of the builder, or could not be searched"
[ -z "$(find "$package" \( -name override.cfg -o -name .git \) -print)" ] || fail "the package holds an override.cfg or a .git"

# Without these options the archive names the builder.
tar --owner=0 --group=0 --numeric-owner -C "$run/package" -czf "$run/$name.tar.gz" "$name"
(cd "$run" && sha256sum "$name.tar.gz" >"$name.tar.gz.sha256")

# The check, on a copy that comes out of the archive.
mkdir "$run/check"
tar -xzf "$run/$name.tar.gz" -C "$run/check"
copy="$run/check/$name"
# The narrator of the demo can be a real one, so nothing starts beside this file.
narrator="$copy/settings/demo/narrator.toml"
git show "$commit:settings/demo/narrator.toml" | cmp - "$narrator" || fail "the archive does not hold the narrator.toml of the commit"
rm "$narrator"
[ ! -e "$narrator" ] || fail "narrator.toml is still beside the game"
# An export template takes no session by argument.
cat >"$copy/override.cfg" <<'CFG'
[application]

run/main_loop_type="PackageSession"
run/flush_stdout_on_print=true
CFG
cd "$run"
binary="$copy/palimpsest.arm64"
judge session --fixed-fps 60
signed session

cd "$copy"
exec 8< <(HOME="$run" exec ./palimpsest-editors --setting settings/demo/setting.toml --port 0)
editors=$!
read -r -t 10 -u 8 address || fail "the editors printed no address"
page="$(curl -q -sS --max-time 10 -w '%{http_code}' "$address")" || fail "the editors do not answer"
# With the closing quote: another pack's name starts with the same letters.
[[ $page == *'href="/pack?id=demo"'*200 ]] || fail "the editors do not show the demo's packs"

mkdir -p "$root/dist"
mv "$run/$name.tar.gz" "$run/$name.tar.gz.sha256" "$root/dist/" || {
    rm -f "$root/dist/$name.tar.gz" "$root/dist/$name.tar.gz.sha256"
    fail "the archive could not be moved to dist/"
}

cat <<TXT

Checked: the gate at this commit; the export; a session of the packaged game, headless, in a
copy without settings/demo/narrator.toml; the editors of that copy; that no file holds a path of
the builder; the licence files.
Not checked: a window on a real display and GPU; the game beside narrator.toml, and any consult;
any other system.

archive:  $root/dist/$name.tar.gz
checksum: $root/dist/$name.tar.gz.sha256
size:     $(stat -c %s "$root/dist/$name.tar.gz") bytes
SHA-256:  $(cut -d ' ' -f 1 "$root/dist/$name.tar.gz.sha256")
needs:    $(grep -aohE 'GLIBC_2\.[0-9]+' "$copy/palimpsest.arm64" "$copy/libpalimpsest_godot.so" "$copy/palimpsest-editors" | sort -Vu | tail -1) or later
version:  $version
commit:   $commit
tag:      v$version, which nobody has created
TXT
