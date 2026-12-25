---
name: mac-client
description: How an agent on a Mac plays the Godot client with keys, reads the game's state, takes pictures of the window, and changes a scene in the Godot editor, with nobody at the keyboard. For macOS on Apple silicon only; on Linux use the skill verify.
---

# Play the client and use the editor on a Mac

An agent that plays is no check of A15, which is a human's (`VISION.md`).

## The copy

All of it happens in a copy that you throw away. From the root of the checkout:

```sh
work="$(mktemp -d)" && git clone . "$work/repo" &&
  git -C "$work/repo" remote set-url origin "$(git remote get-url origin)" &&
  mkdir "$work/home" && echo "$work"
```

The copy has only what is committed. It has to be outside the checkout and every folder that a
service syncs. Keep it while you work, so that `target/` is built once; `rm -rf "$work"` ends it.
Every block below goes to `$work/repo` itself, and changes nothing if `work` is not set. In each new
shell set `work` and `GODOT` again, and with Homebrew's `rustup` the `PATH` line of `docs/mac.md`
too.

## Set up and build

Install the command line tools of Xcode, `rustup` and Godot and set `GODOT` as
[docs/mac.md](../../../docs/mac.md), "Build and open the client", says. Do not build, import or open
the client with the commands there: they do not change directory, so they could build in the checkout.
This block does it in the copy, the first time and after new commits:

```sh
cd "${work:?}/repo" && rustup toolchain install &&
  cargo build --locked --target aarch64-apple-darwin --target-dir target -p palimpsest-godot &&
  mkdir -p godot/.godot &&
  echo res://palimpsest.gdextension > godot/.godot/extension_list.cfg &&
  HOME="$work/home" "$GODOT" --headless --path godot --import; echo "exit $?"
```

`docs/mac.md` has the same build and import commands for a clone. Change both together.

Never `export` that `HOME`: cargo and rustup look for their files under it.

**New commits.** Close Godot. Do this also right after you made the copy, which starts at the branch
and commit of the checkout, unless you want just that state. The copy pulls from the forge, and the
checkout stays as it is:

```sh
branch=main
cd "${work:?}/repo" && git restore godot/main.tscn godot/project.godot && git fetch origin &&
  git switch "$branch" && git pull --ff-only && git --no-pager log -1 --oneline --decorate; echo "exit $?"
```

For a branch that is not merged, change the first line, and change it back to return to `main`. The
last line but one names the branch and the commit that you are on.

This throws away what the editor changed in these two files, so first copy a scene that you want to
keep. If the exit is not 0, you do not have the new version: do not play it as the new one. The login
for the forge is the one of your account on this Mac. One that is set only in the checkout's
`.git/config` does not come along. Then run the build block again and, for the editor, the block that
switches the plugin on.

## Play

Save this as `godot/play.gd` in the copy, with your own steps in `_initialize`. `README.md`, "Open
the client", has the keys, and `godot/tests/session_play.gd` is a longer example.

```gdscript
extends SceneTree

var _scene: Node

func _initialize() -> void:
	# After a runtime error the window would stay open for ever. For longer play, raise the 60 s.
	create_timer(60).timeout.connect(quit.bind(1))
	var main_scene: PackedScene = load("res://main.tscn")
	_scene = main_scene.instantiate()
	root.add_child(_scene)
	await physics_frame
	await _look("start")
	await _hold(KEY_E, 5)
	await _hold(KEY_RIGHT, 30)
	await _hold(KEY_W, 120)
	await _look("walk")
	await _hold(KEY_T, 5)
	await _look("wait")
	quit()

## Holds a key for so many physics frames, 60 a second, and lets go of it.
func _hold(key: Key, frames: int) -> void:
	for pressed: bool in [true, false]:
		var event := InputEventKey.new()
		event.physical_keycode = key
		event.pressed = pressed
		Input.parse_input_event(event)
		Input.flush_buffered_events()
		for i: int in frames if pressed else 1:
			await physics_frame

## Prints the state that the core gives, and saves a picture of the window.
func _look(what: String) -> void:
	await RenderingServer.frame_post_draw
	var core: Core = _scene.get("core")
	print("%s: %d s, at %s, carries %s" % [what, core.time() / Core.SECOND, core.player_position(), core.carried()])
	var path := ProjectSettings.globalize_path("user://%s.png" % what)
	print(path if root.get_texture().get_image().save_png(path) == OK else "no picture")
```

```sh
cd "${work:?}/repo" && HOME="$work/home" "$GODOT" --path godot --script res://play.gd; echo "exit $?"
```

- It worked if the exit is 0, no line says `no picture`, and the lines say what you expect. Then open
  the pictures and look.
- Before you send F5, which overwrites the save, check that the printed paths are under
  `$work/home`. If they are not, that `HOME` does not keep the player's saves out.
- Change the game with keys only. From `Core`, only read (`AGENTS.md`, rule 2).

## Use the editor

Once, and after the import, make a plugin and switch it on. It then runs each time the editor starts:

```sh
cd "${work:?}/repo" && mkdir -p godot/addons/edit &&
  printf '[plugin]\nscript="edit.gd"\n' > godot/addons/edit/plugin.cfg &&
  printf '\n[editor_plugins]\nenabled=PackedStringArray("res://addons/edit/plugin.cfg")\n' >> godot/project.godot
```

Save this as `godot/addons/edit/edit.gd` in the copy, with your own change in the middle:

```gdscript
@tool
extends EditorPlugin

func _ready() -> void:
	var tree := get_tree()
	# After a runtime error the editor would stay open for ever.
	tree.create_timer(60).timeout.connect(tree.quit.bind(1))
	while EditorInterface.get_resource_filesystem().is_scanning():
		await tree.process_frame
	EditorInterface.open_scene_from_path("res://main.tscn")
	await tree.process_frame
	var scene := EditorInterface.get_edited_scene_root()
	var lamp := OmniLight3D.new()
	lamp.name = "Lamp"
	scene.add_child(lamp)
	lamp.owner = scene # Without an owner the node is not saved.
	tree.quit(EditorInterface.save_scene())
```

Check the script, because with a parse error the editor would stay open for ever, and only then open
the editor:

```sh
cd "${work:?}/repo" &&
  HOME="$work/home" "$GODOT" --headless --path godot --check-only --script res://addons/edit/edit.gd &&
  HOME="$work/home" "$GODOT" --path godot --editor; echo "exit $?"
git -C "${work:?}/repo" diff godot/main.tscn
```

It worked if the exit is 0 and the diff has your node. The editor also writes IDs into the other
lines of the scene, and logs errors for scripts in `godot/tests/judge/`, which are wrong on purpose.
Each run adds the node again, so run `git -C "${work:?}/repo" restore godot/main.tscn` in the copy
before the next one.

To keep a change, copy that one file to a branch of the checkout, `feat/<n>-<short-name>` or
`fix/<n>-<short-name>` with the number of its Issue, never the copy's `project.godot` or the plugin.
If there is no Issue, ask the owner for one. The commit is named `feat(client): <what it adds>` or
`fix(client): <what it corrects>`, with a last line `Refs: #<n>`. It goes through a PR like any
other, and is original work (`AGENTS.md`, rule 13). [docs/pieces.md](../../../docs/pieces.md), "Send
it", has the rules on the clone, the identity and the push, but the branch type `art/` there is for
pieces only, so do not use it for a scene.

## Pitfalls

- Untyped GDScript is an error: `load("res://main.tscn").instantiate()` does not load. Assign to a
  `PackedScene` first, as above.
- A picture needs the window: with `--headless` there is none. On a Mac the window has to be visible
  and uncovered (read in Godot's source, not seen on a Mac).
- Do not run `scripts/godot-session.sh` or `scripts/gate.sh`: they are for aarch64 Linux.
- Do not make `target` a symlink: `.gitignore` does not match one, and CI fails a PR that commits it.

## What was seen

**Nobody has run a command or script of this skill on a Mac as it stands,** nor those of
`docs/mac.md`. By the owner's report, steps like them ran on 2026-12-24 (M4 Pro, macOS 26, commit
576fec7): a debug library in `target/debug/` loaded, through a line `macos.debug` in a temporary
copy; in a window, keys that a script sent walked, took an item, turned the view and waited an hour,
and screenshots were saved; a plugin added a node to `main.tscn`, and it was in the saved file. The
report does not say what the screenshots show or how the plugin was switched on. That a `HOME` of
its own keeps the player's saves out is read in Godot's source, not seen on a Mac.

On Linux, on 2026-12-24, both scripts ran word for word with the pinned Godot in the container of
the skill `verify`. The first took the patch kit, turned, walked 8 m and passed an hour, and its
three pictures showed that. The second put the node `Lamp` into `main.tscn`.

After a run on a Mac, report what happened: `docs/mac.md`, "The first run".
