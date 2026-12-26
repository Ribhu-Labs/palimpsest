## Plays the steps of the acceptance session of A12 in the gate and in the release package, where
## scripts/release.sh starts it by its class name. It overrides `_initialize`, `_open_the_client` and
## `_check`. The steps and checks in `_initialize` are a copy, which does not follow a change of A12:
## what to do then, and why it is so, is in docs/adr/0017-release-package.md, D6.
class_name PackageSession
extends "res://tests/acceptance/a12_client_session.gd"

## The gate has a `narrator.toml` beside the demo's setting, so there the session plays this one
## (docs/adr/0016-client-rendering-and-floating-origin.md, M6).
const WITHOUT_NARRATOR := "res://tests/fixtures/setting.toml"


func _initialize() -> void:
	if DirAccess.dir_exists_absolute("user://saves"):
		print("user://saves is there already. Run this session with scripts/godot-session.sh or scripts/release.sh, which give it a directory of its own.")
		quit(1)
		return
	await _open_the_client()
	var named: String = _scene.get("setting")
	var setting := ProjectSettings.globalize_path(named)
	_check("no narrator.toml is beside the setting", setting, not FileAccess.file_exists(setting.get_base_dir().path_join("narrator.toml")))
	# The checks of A12's own `_initialize`, in its order.
	var game: Variant = Core.new_game(setting, 1)
	_check("the game of the main scene", _scene.get("core"), _scene.get("core") is Core)
	_check("a new game of the setting %s" % setting, game, game is Core)
	if _failed:
		return
	var fresh: Core = game
	_check("the body of the player", _core().player_body(), _core().player_body() == fresh.player_body())
	_home = _core().player_position()

	await _walk()
	await _take()
	await _drop()
	var before := _core().time()
	await _press("wait")
	_check("the time units that a wait took", _core().time() - before, _core().time() - before > MINUTE)
	await _save_and_load()

	if _failed:
		return
	print("SESSION-OK")
	quit(0)


## In the package the engine has made the main scene by now, and that one is played, so that there are
## not two of them.
func _open_the_client() -> void:
	if _scene == null and current_scene != null:
		_scene = current_scene
		await physics_frame
		return
	if _scene != null:
		_scene.free()
	var path: String = ProjectSettings.get_setting("application/run/main_scene")
	var main_scene: PackedScene = load(path)
	_scene = main_scene.instantiate()
	if OS.has_feature("editor"):
		_scene.set("setting", WITHOUT_NARRATOR)
	root.add_child(_scene)
	await physics_frame


## A release build hides the errors of a script, so a wrong value ends the session.
func _check(what: String, got: Variant, holds: bool) -> void:
	super(what, got, holds)
	if _failed:
		quit(1)
