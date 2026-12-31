# The client on a Mac

**Nobody has run the commands of this document on a Mac as they stand.** Whoever does first reports
what happened: see [The first run](#the-first-run). Steps like them did run on 2026-12-24, on an M4
Pro with macOS 26, at commit 576fec7, by the owner's report: with the library in `target/debug/`, the
client's sessions passed headless, and in a window the client took keys that a script sent. "Seen on
a Mac" below means that report.

## What it is for

With it a person or an agent on a Mac can build the binding, open the client, run the core's
acceptance and determinism tests, and check a piece ([pieces.md](pieces.md) has how to make one and
send it here).

It needs a Mac with Apple silicon and macOS 13 or later, the network, and a clone of this repository
from the Forgejo forge (see [pieces.md](pieces.md#send-it), "Send it"). Keep the clone outside a
folder that a service syncs, such as iCloud Drive: `target/` grows to gigabytes (seen on a Mac). If
yours is in one, make a second clone outside it and work there. Do not make `target` a link: git
does not ignore a link of that name, and CI fails a PR that commits one.

An agent that is to play the client or use the Godot editor follows the skill
[mac-client](../.claude/skills/mac-client/SKILL.md).

The words used here are in [CONTEXT.md](../CONTEXT.md).

## Build and open the client

First, once, and wait until its dialog is done:

```sh
xcode-select --install
```

If it says that the tools are installed already, go on.

With Homebrew's `rustup` (`brew install rustup`), run this in each new terminal, because Homebrew
does not put it on the `PATH`, and leave out the block after it:

```sh
export PATH="/opt/homebrew/opt/rustup/bin:$PATH"
```

If there is no `rustup` yet:

```sh
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --default-toolchain none
. "$HOME/.cargo/env"
```

With `-y` the installer changes the start files of your shell without asking (not run on a Mac).

With Homebrew's Godot (`brew install --cask godot`):

```sh
GODOT="$(command -v godot)"
"$GODOT" --version
```

If that does not start with `4.8.stable.official`, because Homebrew moves on to newer versions, or if
you have no Homebrew, use the archive:

```sh
curl -fL -o /tmp/godot.zip https://github.com/godotengine/godot/releases/download/4.8-stable/Godot_v4.8-stable_macos.arm64.zip
echo "dfeed8673bc0795672fd895cec7ec0b0a7fe11185b1bff75cfe9883af6f1868a  /tmp/godot.zip" | shasum -a 256 -c -
```

Only if that said OK:

```sh
mkdir -p "$HOME/Applications/godot-4.8"
unzip -q /tmp/godot.zip -d "$HOME/Applications/godot-4.8"
GODOT="$HOME/Applications/godot-4.8/Godot.app/Contents/MacOS/Godot"
```

Then, with either Godot, in the clone:

```sh
rustup toolchain install
cargo build --locked --target aarch64-apple-darwin --target-dir target -p palimpsest-godot
mkdir -p godot/.godot
echo res://palimpsest.gdextension > godot/.godot/extension_list.cfg
"$GODOT" --headless --path godot --import
"$GODOT" --path godot
```

The skill [mac-client](../.claude/skills/mac-client/SKILL.md) has the same build and import commands
for its copy. Change both together, and the block under [After a change](#after-a-change).

The line with `extension_list.cfg` is not optional: without it the first import can crash
(read: Godot issue 111645, reported on macOS too).

The last line opens the client. [README.md](../README.md), "Open the client", has the keys and the
pad's controls. On an Apple keyboard F5 and F9 may need Fn held down (not tried). The commands below
use `GODOT` too: in a new terminal, set it again with the one of the two lines above that you used.

This is the debug library, which this Godot loads. The same `cargo build` with `--release` makes the
one for an exported game (not run on a Mac). No script here exports on a Mac: the release package is for Linux
arm64 ([ADR 0017](adr/0017-release-package.md), D2).

## After a change

Get the change with `git pull` and close Godot. Then build and open again:

```sh
cargo build --locked --target aarch64-apple-darwin --target-dir target -p palimpsest-godot
"$GODOT" --headless --path godot --import
"$GODOT" --path godot
```

Close Godot before you build: on macOS it can fail to load a rebuilt library while it is open
(read: Godot issues 112202 and 120617).

## The editors on your save

After you have saved with F5, in the clone (not run on a Mac):

```sh
cargo run -p palimpsest-editors -- --setting settings/demo/setting.toml \
  --saves "$HOME/Library/Application Support/Godot/app_userdata/palimpsest/saves"
```

The path has a space, so it stands in quotes, with `$HOME`: the shell expands no `~` there.
[README.md](../README.md#run-the-editors), "Run the editors", says what the editors show.

## Run one session by hand

```sh
run="$(mktemp -d)"
HOME="$run" "$GODOT" --headless --path godot --fixed-fps 60 --script res://tests/session_smoke.gd > "$run/session.log" 2>&1; echo "exit $?"
grep -cx SESSION-OK "$run/session.log"
grep -E 'ERROR:|Error loading extension|leaked at exit|Unicode parsing error' "$run/session.log"
```

It passed if the exit is 0, the count is 1 and the last command prints nothing. Nothing limits
its time. The `HOME` of its own keeps the player's saves out of it (read in Godot's source), so
run the whole block each time.

With `res://tests/session_pieces.gd` in place of `session_smoke.gd` it checks the pieces, and
`cat "$run/session.log"` shows which kinds have a file ([pieces.md](pieces.md) says how to read that).
For a picture of all pieces side by side, run that session in a window (not run on a Mac):

```sh
run="$(mktemp -d)"
HOME="$run" "$GODOT" --path godot --fixed-fps 60 --write-movie "$run/row.png" --script res://tests/session_pieces.gd > "$run/session.log" 2>&1; echo "exit $?"
ls "$run"/row*.png | tail -n 1
```

Godot writes a numbered picture of each frame. The last one, which the last line names, shows the row.

## Check the core on this machine

```sh
cargo test --locked -p palimpsest-core --test determinism --test acceptance -- --include-ignored
cargo test --locked --release -p palimpsest-core --test determinism -- --include-ignored
```

Do not test the whole workspace: some tests fail on a Mac for reasons of the platform (seen on a Mac
at 576fec7). The browser tests of the editors want the Linux browser, and
`a_record_file_whose_name_is_not_utf_8_is_reported` in `crates/core/tests/packs.rs` makes a file
name that macOS refuses. Those of `crates/narrator-http` use `/proc` and the address
127.0.0.2 as Linux has them, and those of `crates/godot` use `/proc` (read, not run on a Mac).

**CI does not check macOS.** It has no macOS runner, so a green gate says nothing about macOS.
The gate runs the core on Linux only: all of its tests on aarch64, and the test targets
`determinism` and `acceptance` also on x86_64, under qemu.

These two commands run the core's acceptance tests, and compare what the core computes with stored
values, among them the hashes of the gate's A1 test. So their pass is evidence for this machine and
this commit, and is no gate. Report a failure in an Issue, with the output, and never change a line
under `golden/`. A test of the target `determinism` that fails is a bug under rule 4 of
[AGENTS.md](../AGENTS.md). One that fails only in `acceptance` can be about something else.

## Pieces

How a piece is ordered, made, checked, sent, changed and removed is in [pieces.md](pieces.md). Its part
[Send it](pieces.md#send-it) also has the rules on the clone, the login and the name and address of
your commits.

## The first run

Only somebody on the Mac can see these. Report them in a new Issue on the forge, with the commit
(`git rev-parse HEAD`) and the output of `sw_vers` and `uname -m`:

- whether each block above ran as written, and if not, which line failed and what it printed;
- whether the library loaded with no dialog from macOS;
- whether the import ended without a crash;
- whether `ls "$run/Library/Application Support/Godot/app_userdata"` lists `palimpsest` after the
  session block;
- whether the window draws, the keys work, and F5 and F9 save and load;
- whether [the editors on your save](#the-editors-on-your-save) list `demo.jsonl` under "Saves";
- whether a game controller, if there is one, walks, looks, jumps, takes, drops, waits, saves, loads,
  asks for news and uses the anomaly, and whether it opens and closes the travel panel, moves the mark
  there and goes to the marked place, each with the control that
  [README.md](../README.md#open-the-client), "Open the client", names;
- whether the controller does nothing while another program is in front: save once with F5 first;
  then, with another program in front, press Start there and look whether the line `Saved` has
  changed;
- whether the skill `mac-client` ran as written;
- whether the last picture of `session_pieces.gd` shows the post and every piece side by side, on the
  ground, in light and with nothing hidden;
- the two results of [Check the core on this machine](#check-the-core-on-this-machine).

## Troubles known from reading

Nobody here has seen these. The numbers are Godot's issues.

- Start the client from the terminal, not with the editor's play button (126563).
- If the window hangs at the start, add `--rendering-method gl_compatibility` (123481).
- macOS puts a library that arrives by browser or AirDrop in quarantine. So build it, do not copy
  it.
- The save and the logs are in `~/Library/Application Support/Godot/app_userdata/palimpsest/`:
  `saves/demo.jsonl` and `logs/godot.log`.
