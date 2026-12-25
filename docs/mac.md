# The client on a Mac, and pieces for it

**Nobody has run the commands of this document on a Mac as they stand.** Whoever does first reports
what happened: see [The first run](#the-first-run). Steps like them did run on 2026-12-24, on an M4
Pro with macOS 26, at commit 576fec7, by the owner's report: with the library in `target/debug/`, the
client's sessions passed headless, and in a window the client took keys that a script sent. "Seen on
a Mac" below means that report.

## What it is for

With it a person or an agent on a Mac can build the binding, open the client, run the core's
acceptance and determinism tests, make a piece and send it here.

It needs a Mac with Apple silicon and macOS 13 or later, the network, and a clone of this
repository from the Forgejo forge (see [Send it](#send-it)). Keep the clone outside a folder that a
service syncs, such as iCloud Drive: `target/` grows to gigabytes (seen on a Mac). If yours is in
one, make a second clone outside it and work there. Do not make `target` a link: git does not ignore
a link of that name, and CI fails a PR that commits one.

An agent that is to play the client or use the Godot editor follows the skill
[mac-client](../.claude/skills/mac-client/SKILL.md).

Read two parts of [VISION.md](../VISION.md) first: "Original work only" and "Visual language:
NASApunk". The words used here are in [CONTEXT.md](../CONTEXT.md).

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

If that starts with `4.8.stable.official`, leave out the archive below and the three lines that
unpack and name it. If not, use the archive, because Homebrew moves on to newer versions.

In the clone:

```sh
rustup toolchain install
curl -fL -o /tmp/godot.zip https://github.com/godotengine/godot/releases/download/4.8-stable/Godot_v4.8-stable_macos.arm64.zip
echo "dfeed8673bc0795672fd895cec7ec0b0a7fe11185b1bff75cfe9883af6f1868a  /tmp/godot.zip" | shasum -a 256 -c -
```

Only if that said OK:

```sh
mkdir -p "$HOME/Applications/godot-4.8"
unzip -q /tmp/godot.zip -d "$HOME/Applications/godot-4.8"
GODOT="$HOME/Applications/godot-4.8/Godot.app/Contents/MacOS/Godot"
cargo build --locked --target aarch64-apple-darwin --target-dir target -p palimpsest-godot
mkdir -p godot/.godot
echo res://palimpsest.gdextension > godot/.godot/extension_list.cfg
"$GODOT" --headless --path godot --import
"$GODOT" --path godot
```

The line with `extension_list.cfg` is not optional: without it the first import can crash
(read: Godot issue 111645, reported on macOS too).

The last line opens the client. [README.md](../README.md), "Open the client", has the keys and the
pad's controls. On an Apple keyboard F5 and F9 may need Fn held down (not tried). The commands below
use `GODOT` too: in a new terminal, set it again with its line above.

This is the debug library, which this Godot loads. The same `cargo build` with `--release` makes the
one for an exported game, and nothing here exports one yet (not run on a Mac).

## After a change

Get the change with `git pull` and close Godot. Then build and open again:

```sh
cargo build --locked --target aarch64-apple-darwin --target-dir target -p palimpsest-godot
"$GODOT" --headless --path godot --import
"$GODOT" --path godot
```

Close Godot before you build: on macOS it can fail to load a rebuilt library while it is open
(read: Godot issues 112202 and 120617).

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

## Check the core on this machine

```sh
cargo test --locked -p palimpsest-core --test determinism --test acceptance -- --include-ignored
cargo test --locked --release -p palimpsest-core --test determinism -- --include-ignored
```

Do not test the whole workspace: some tests fail on a Mac for reasons of the platform (seen on a Mac
at 576fec7). The browser tests of the editors want the Linux browser, and
`a_record_file_whose_name_is_not_utf_8_is_reported` in `crates/core/tests/packs.rs` makes a file
name that macOS refuses.

**CI does not check macOS.** It has no macOS runner, so a green gate says nothing about macOS.
The gate runs the core on Linux only: all of its tests on aarch64, and the test target
`determinism` also on x86_64, under qemu.

These two commands run the core's acceptance tests, and compare what the core computes with stored
values, among them the hashes of the gate's A1 test. So their pass is evidence for this machine and
this commit, and is no gate. Report a failure in an Issue, with the output, and never change a line
under `golden/`. A test of the target `determinism` that fails is a bug under rule 4 of
[AGENTS.md](../AGENTS.md). One that fails only in `acceptance` can be about something else.

## Make a piece

**Where and which name.** `packs/demo/pieces/<ID>.glb`. The ID is the kind of an entity:
`pieces/building/house.glb` is for houses, `pieces/building.glb` for every building that has none
of its own. Small letters, digits and single hyphens, exactly as in this list:

| ID | Shown for |
| --- | --- |
| `site`, or `site/settlement`, `site/ruin`, `site/cave`, `site/wild` | the marker in the middle of a site |
| `building`, or `building/house`, `building/workshop`, `building/store`, `building/ruin`, `building/shelter` | a building |
| `container` | a locker in a building |
| `item`, or `item/cable-spool`, `item/hand-lamp`, `item/patch-kit`, `item/ration-pack`, `item/seal-gauge`, `item/water-flask` | an item |

An item kind is a record of a pack, so a new pack can have more. Residents, the market and ships
have no piece yet: do not make one before this list has it.

Nothing else lies in `pieces/`, no hidden file and no link: look for a `.DS_Store` before you
commit. A wrong name after the slash passes the check, and the piece is then never shown.

**Format.** One binary glTF 2.0 file (`.glb`) with everything in it. Not `.gltf`, `.blend`,
`.fbx`, `.tscn`, `.tres` or any other: some of them can hold a script or start a program. No
extension of glTF (no compression, and materials left at plain colour, metallic and roughness),
no animation, skin, morph target, camera or light. No images: a piece has plain colours only.

**Units and axes.** Metres, +Y up. The front is +Z, as glTF has it. The game turns no piece: the
core reports no direction, so +X is east and +Z is south.

**Origin.** (0, 0, 0) is the entity's place on the ground: the middle of the base. The ground is
not flat, so a building may go down to 0.5 m below it.

**Size.** Inside this box, in metres, transforms of the nodes included. The walls that a player
sees stop nobody: nothing collides.

| Kind | x and z, each from the middle | y | Triangles |
| --- | --- | --- | --- |
| site | 2 | -0.5 to 0.1 | 2,000 |
| building | 4.5 | -0.5 to 6 | 5,000 |
| container | 0.7 | -0.1 to 1.2 | 1,000 |
| item | 0.3 | -0.05 to 0.6 | 500 |

A corner may lie exactly on a limit. The check allows 1 mm more on each side, because a number is
rounded when a node moves it. Do not build into that millimetre.

**A building stays open, with its floor no higher than 0.05 m.** What lies in it is an entity of
its own and has to be seen and reached. It can lie up to 5.5 m from the middle along x and along z,
or wherever a pack or the player puts it, so also outside the piece. Every building has the same
piece size whatever its record says.

**Limits of a file.** 4 MiB, 64 nodes, 16 parts of meshes (primitives), 8 materials. The client
also refuses a file with more than one scene or a node outside of it, more than 64 KiB of JSON, an
accessor with more than 65,536 entries, more than 65,536 corners or `indices` in all, or anything
called `extras`, which Blender writes for custom properties. A mesh is a plain list of whole
triangles: no lines, points, strips or fans, and at least one triangle in a piece. A corner has only
`POSITION`, `NORMAL`, `TANGENT`, `TEXCOORD_0`, `TEXCOORD_1` and `COLOR_0`. Name objects and
materials in plain ASCII.

All pieces of the repository together: 64 MiB. Every version stays in git's history for ever and
goes to the GitHub mirror, so send a piece when it is done, not each try. The numbers are our
judgment, not measured.

**Colours.** The palette of [godot/palette.gd](../godot/palette.gd). glTF wants linear numbers:

| Colour | sRGB | `baseColorFactor` |
| --- | --- | --- |
| warm white | `#F2EFE6` | 0.8879, 0.8632, 0.7913 |
| light grey | `#C9CCCF` | 0.5841, 0.6038, 0.6240 |
| graphite | `#2E3033` | 0.0273, 0.0296, 0.0331 |
| bare metal | `#8A8D91` | 0.2542, 0.2664, 0.2831 |
| safety orange | `#F26A1B` | 0.8879, 0.1441, 0.0110 |
| signal yellow | `#F5C400` | 0.9131, 0.5520, 0.0000 |
| deep blue | `#123A6B` | 0.0060, 0.0423, 0.1470 |
| space black | `#050608` | 0.0015, 0.0018, 0.0024 |

Hulls are white and grey; orange and yellow are accents.

**Original work.** No name, shape, logo or texture from any game, film or product, and none as a
prompt for a tool. No model, texture or font from a library or a shop, also a free one: the vision
wants original work, and it would bring a licence.

**Where it comes from.** Beside each `.glb` a text file of the same name, such as `house.json`,
because no diff shows what is in a `.glb`:

```json
{
  "made": "2026-12-28",
  "tool": "<program and version, and the model that drove it or made the shape>",
  "inputs": "none, or what went in and who made it",
  "terms": "<under which terms the tool gives its output, with a link; they have to let this repository hold and publish it>"
}
```

The file has just these four texts, and none is empty.

No name, account or path of a person in it or in the `.glb`: the mirror carries both. The file
that the piece was made from, such as a `.blend`, stays on the Mac.

**See and check it.** Start the client to see it. If the client refuses the file, it shows the boxes
as before, and the line `Pieces` over the view says why. Then run the session block above with
`res://tests/session_pieces.gd`, which is the check that CI runs too.

**Audio.** Agents may make it, but nothing in the game plays a sound before the audio hooks of
milestone 4, so it has no place, name or format yet. Keep it on the Mac.

## Send it

1. Clone from the Forgejo forge, with the owner's own login.
   [.claude/teamflow.json](../.claude/teamflow.json) has the address of the server, `forgejo_url`;
   the page of this repository there shows the address to clone. Never clone from or push to the
   GitHub mirror. No token goes into a file of the repository. An agent pushes its own branch only,
   never `main`, and merges nothing.

   The mirror also carries the author and the committer of each commit. Before the first one, set in
   the clone what may be public: `git config user.name "<name>"` and
   `git config user.email "<address>"`. Without them git can make both up from the account and the
   name of the computer.
2. Make one branch, `art/<short-name>`, from up-to-date `main`. It adds or changes files under
   `packs/demo/pieces/` and nothing else: no code, no `pack.toml` and no record. Pieces are no
   part of a pack's version. The type `art/` is for pieces only. A commit is named
   `feat(packs): <what it adds>`, with a last line `Refs: #<n>` if there is an Issue. Finder can
   leave a `.DS_Store` beside the pieces, which is no part of the PR:
   `find packs -name .DS_Store -delete` removes it.
3. Open a PR on Forgejo to `main`, with the
   [PR template](../.github/pull_request_template.md) filled in: which pieces, with what they were
   made, the session and the pictures that were looked at on the Mac, and under "Not verified"
   that the gate ran in CI only. If there is no Issue, write "No Issue: a piece under docs/mac.md"
   in place of the line `Closes`. Under "Red/green" write that a piece has no test of its own.
4. The owner then tells the run "review PR #N". The review team reviews it as a PR that the
   implementation team did not open, and merges it. Requests for changes come back to the owner.
   A person sets the goal. Nobody has to approve each piece before its PR (the research team's
   reading of the owner's words, #189).

## The first run

Only somebody on the Mac can see these. Report them in a new Issue on the forge, with the commit
(`git rev-parse HEAD`) and the output of `sw_vers` and `uname -m`:

- whether each block above ran as written, and if not, which line failed and what it printed;
- whether the library loaded with no dialog from macOS;
- whether the import ended without a crash;
- whether `ls "$run/Library/Application Support/Godot/app_userdata"` lists `palimpsest` after the
  session block;
- whether the window draws, the keys work, and F5 and F9 save and load;
- whether a game controller, if there is one, walks, looks, jumps, takes, drops, waits, saves and
  loads;
- whether the controller does nothing while another program is in front: save once with F5 first;
  then, with another program in front, press Start there and look whether the line `Saved` has
  changed;
- whether the skill `mac-client` ran as written;
- the two results of [Check the core on this machine](#check-the-core-on-this-machine).

## Troubles known from reading

Nobody here has seen these. The numbers are Godot's issues.

- Start the client from the terminal, not with the editor's play button (126563).
- If the window hangs at the start, add `--rendering-method gl_compatibility` (123481).
- macOS puts a library that arrives by browser or AirDrop in quarantine. So build it, do not copy
  it.
- The save and the logs are in `~/Library/Application Support/Godot/app_userdata/palimpsest/`:
  `saves/demo.jsonl` and `logs/godot.log`.
