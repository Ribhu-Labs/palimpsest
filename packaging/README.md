# palimpsest

A planned single-player role-playing game, set in an open universe that will run on without the
player and remember what everyone in it did. This is one milestone of it: a demo to play, the editors to look into it and change it,
and the content packs that both use. `BUILD` says which version this is.

## What it needs

Linux on arm64 with glibc 2.34 or later, and a desktop to open the game's window on. The oldest
system that a package of this milestone was run on is Debian 12, without a window.

## Play

In this directory:

```sh
./palimpsest.arm64
```

Keep the files together: the game reads `packs/` and `settings/` beside it.

W, A, S and D walk, the arrow keys look around, Space jumps, E takes an item, Q drops one, T waits
an hour, N asks for news at a market, U uses an anomaly, M opens the travel panel, F5 saves and F9
loads. `milestone-1-playtest.md` leads through what there is to see; begin at its section
"From the release package". Its links to other files lead into the project's repository and not into this
directory.

The save is `~/.local/share/godot/app_userdata/palimpsest/saves/demo.jsonl`, unless you have set
`XDG_DATA_HOME`. There is one, and the game starts a new game each time it opens. To go on from your
save, press F9 before you press F5: F5 puts the new game in its place, without a question.

## The narrator

News at a market can come from a language model. `settings/demo/narrator.toml` says where the game
asks for it: at port 8000 of this machine. When you press N at a market, the question goes to whatever answers
there. If nothing does, or if you delete the file, the news is a text of the
game's own, and you can play on.

## The editors

```sh
./palimpsest-editors --setting settings/demo/setting.toml
```

Open the address that it prints in a browser on this machine. Ctrl+C stops it. Saving a change there
writes to the files in `packs/`. To look into your saves too:

```sh
./palimpsest-editors --setting settings/demo/setting.toml \
  --saves ~/.local/share/godot/app_userdata/palimpsest/saves
```

## Whose it is

`COPYRIGHT` has the project's copyright. The project's own files are under the GNU Affero General
Public License, version 3 or, at your option, any later version, without warranty; `LICENSE` has its
text. `source.tar.gz` has their source. `Cargo.lock` in it names each third-party crate that cargo
lists, whose source is on crates.io.

The package also contains third-party software, and `licenses/` has licence texts and notices for it.
Nobody has shown that these are complete.
