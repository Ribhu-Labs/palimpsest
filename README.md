# palimpsest

A planned single-player role-playing game set in an open universe that will run
on without the player and remember what everyone in it did. It is also planned as
a foundation on which other people build their own settings and mods. See
[VISION.md](VISION.md) for the full design.

## Where things are

- [CONTEXT.md](CONTEXT.md): the glossary, the words that the code and documents use.
- [docs/adr/](docs/adr/): the decisions made so far, and why.
- [docs/mac.md](docs/mac.md): how to build and open the client on a Mac.
- [docs/milestone-1-playtest.md](docs/milestone-1-playtest.md): how a person checks milestone 1 in
  the client and the editors.
- [docs/pieces.md](docs/pieces.md): how a piece, such as the look of a building, is ordered,
  made, checked, sent, changed and removed.
- `art/`: the scripts that make the pieces, `art/<pack>/<ID>.py`.
- [crates/core/](crates/core/): the core, a Rust library with no game engine in it.
- [crates/core/src/command.rs](crates/core/src/command.rs): `Core`, which is one game.
  `Core::new_game` starts it, and `Core::command` and `Core::step` drive it.
  [ADR 0005](docs/adr/0005-core-api-facts-and-state.md) has the rules and the reasons, and
  [ADR 0008](docs/adr/0008-live-level-and-gravity.md) those of the live steps.
  `Core::set_provider` gives the game a provider, and `Core::pump` takes its answers.
- [crates/core/src/narrator.rs](crates/core/src/narrator.rs): the interface to a narrator, what
  the core takes of an answer, and the fallback without one.
  [ADR 0011](docs/adr/0011-narrator-interface.md) has the rules and the reasons.
- [crates/narrator-http/](crates/narrator-http/): the provider for an OpenAI-compatible endpoint.
  Its address and model are set in [settings/demo/narrator.toml](settings/demo/narrator.toml), which
  the client reads when it starts and after a load.
  [ADR 0013](docs/adr/0013-http-narrator-provider.md) has the fields and the reasons.
- [crates/core/src/save.rs](crates/core/src/save.rs): the save of a game. `Core::save` gives
  it as bytes, and `Core::load` makes the same game from them and the setting.
  If a generator or a pack has changed since, it keeps what the player touched and the macro
  state that has changed, and reports what differs.
  [ADR 0006](docs/adr/0006-save-format.md) has the format.
- [crates/editors/](crates/editors/): the editors, a local web app on the core. They
  show packs, merged records, and the mistakes in a setting that does not load, and change
  the fields of a record in a pack. They also preview what a generator makes from a seed, and
  show what is in a save.
- [packs/](packs/): the demo content packs, as examples for your own. `demo` has the
  world; `demo-addon` depends on it, renames one of its sites and adds an item kind.
- [settings/demo/setting.toml](settings/demo/setting.toml): the demo setting, which
  lists both packs.
- [crates/godot/](crates/godot/): the binding, which gives the core to Godot as one class.
- [godot/](godot/): the client, a Godot project. It starts a game in the demo setting and
  shows the world around the player, who can walk, jump, look around, take and drop items,
  wait, ask for news at a market, travel, use an anomaly, save and load.
- [VERSION](VERSION): the version of the release package. [packaging/](packaging/): what goes into it
  as it is, among other files (see [scripts/release.sh](scripts/release.sh)).
- [ADR 0004](docs/adr/0004-content-pack-format.md): the reference for the format of
  packs and settings.

To check a pack, load a setting that lists it with `Setting::load`
([crates/core/src/setting.rs](crates/core/src/setting.rs)), which reports the
mistakes it finds. [crates/core/tests/packs.rs](crates/core/tests/packs.rs) loads
the demo setting this way.

## Set up and check

Both scripts work on aarch64 Linux only. On a Mac use [docs/mac.md](docs/mac.md) instead.

1. Run `./scripts/ci-install.sh` once. It installs the pinned Rust toolchain,
   the crates, the files for the x86_64 tests, the browser for the editors' tests, and Godot
   with its export template and its copyright notices under your home directory. It needs the
   network, `curl`, `sha256sum`, `dpkg-deb`, `cc`, `flock`, `unzip` and `python3`, but not root. The browser also needs system libraries:
   if any is missing, the script stops and names them. As root on Debian 12 it
   installs `unzip` and those libraries itself, with apt. Run it again when
   `scripts/ci-install.sh`, `rust-toolchain.toml` or `Cargo.lock` changes: the gate
   itself downloads nothing.
2. Run `./scripts/gate.sh`, the checks every pull request must pass. It ends
   with a table of results and `gate: green.` or `gate: FAILED`. It ignores your environment
   but for a short list of names, so a variable such as `CARGO_TARGET_DIR` or a proxy does not
   reach it, and it stops with exit code 2 and no table if it cannot do that
   ([ADR 0002](docs/adr/0002-rust-workspace-determinism-and-ci-installs.md), D14).

[docs/verification.md](docs/verification.md) says which tests prove a change and
how the checks stay honest.

## Run the editors

After the setup, this starts the editors on the demo setting:

```sh
cargo run -p palimpsest-editors -- --setting settings/demo/setting.toml
```

Open the address that it prints in a browser on the same machine. Ctrl+C stops the
editors. If the shell does not find `cargo`, the setup has put it in `~/.cargo/bin`.

To change a record, open its page from the page of a pack. The record's page links to a form
for each pack that has the record, such as "Edit in demo-addon". The values in the form are
TOML, so a text has quotes around it. **Save changes the pack's file on disk**, and with the
command above that is a file under `packs/` in this repository.

To only try it, work on a copy. A setting names its packs relative to its own file, so copy
`packs` and `settings` together:

```sh
copy="$(mktemp -d)"
cp -r packs settings "$copy"
cargo run -p palimpsest-editors -- --setting "$copy/settings/demo/setting.toml"
```

Or undo what you saved with `git restore packs`. It also undoes every other unstaged change
to the tracked files there.

"Generators", at the top of every page, leads to a form for each generator. It shows what the
generator makes from a seed.

To look into saves, name their directory with `--saves`. This is the one in which the client
keeps its save on Linux, unless you have set `XDG_DATA_HOME`. The command for a Mac is in
[docs/mac.md](docs/mac.md#the-editors-on-your-save):

```sh
cargo run -p palimpsest-editors -- --setting settings/demo/setting.toml \
  --saves ~/.local/share/godot/app_userdata/palimpsest/saves
```

A save opens only with the setting that it was made in, by the setting's `id`, and the client plays
the demo setting. "Saves" lists the files in the directory. The page of a save has its facts with
their causes, and can run the next hours to show what would change by itself: the markets and the
lines that they supply at each macro tick, and the outcome of a consult that is still open. The
editors never write to a save.

## Run the demo

[docs/milestone-1-playtest.md](docs/milestone-1-playtest.md) leads through everything that
milestone 1 has, in the client and in the editors, and says what to press and what to see.

## Open the client

On a Mac use [docs/mac.md](docs/mac.md) instead of the commands below.

After the setup, this runner builds the library that the project loads, imports the project
and plays a short game without a window. Its last line is `SESSION-OK`. Run it again when the
Rust code changes:

```sh
./scripts/godot-session.sh res://tests/session_smoke.gd
```

Before the runner's first run the project opens with errors, because Godot does not know
the class `Core` yet. After it, this opens the client, on a machine with a display:

```sh
~/.cache/palimpsest/godot/godot --path godot
```

The keys go by their place on a QWERTY keyboard. W, A, S and D walk, the arrow keys look around,
Space jumps, E takes the nearest item in reach, Q drops one, and T waits one game hour. N asks for
news at the market that is shown, U uses the anomaly in reach, and M opens the travel panel. There
the up and down arrow keys move the mark. Enter, the Enter of the number pad and Space each go to the
marked place, so Space does not jump there. Escape and M each close the panel. While it is open no
other key plays. F5 saves, in place of the last save, and F9 loads that save. Neither asks first. The
client starts a new game each time it opens. To go on from your save, press F9 before you press F5,
which puts the new game in its place.

Each action has a control on a game controller too, beside its key. Nobody has tried it with a real
controller yet. The buttons go by their place, whatever is printed on them:

| Control | What it does |
| --- | --- |
| Left stick | walks |
| Right stick | looks around |
| A, the lower button | jumps |
| X, the left button | takes the nearest item in reach |
| B, the right button | drops one |
| Y, the upper button | waits one game hour |
| Start (Menu, Options) | saves |
| Back (View, Share) | loads |
| Left shoulder button | asks for news at the market that is shown |
| Right stick, pressed | uses the anomaly in reach |
| Right shoulder button | opens the travel panel, and closes it |
| In the panel: D-pad or left stick, up and down | moves the mark |
| In the panel: A | goes to the marked place |
| In the panel: B | closes the panel |

## Release package

After the setup, this makes the release package of the last commit, a game and editors to unpack and
start on Linux arm64 without a build:

```sh
./scripts/release.sh
```

It runs the gate first. It stops if `HOME` is `/root`, so root cannot run it with that `HOME`. Its last
lines name the archive and the checksum, both in `dist/`. The owner publishes them.
[ADR 0017](docs/adr/0017-release-package.md) has the steps for that, and why the package is as it is.
A version that was published is not built again: raise the number in `VERSION` first.

## Licence

The project's own files are under the GNU Affero General Public License, version 3 or, at your option,
any later version, with no warranty: see [LICENSE](LICENSE). This covers `packs/`, the pieces, `art/`
and `golden/` too. The licence texts themselves are not the project's own, among them those in
`packaging/licenses/`.

If you write a mod: a mod that modifies nothing of this base game is free of the licence, and you
choose its terms. A pack that holds copied or changed parts of this repository, such as parts of a demo
pack, is under this licence when you give it to others. What you do not give to others has no
conditions, as long as your licence stays in force (section 2 of [LICENSE](LICENSE)).

Copyright (c) 2026 Ashish Kansara
