## Plays a game in the demo setting through the binding: a wait, two teleports and what
## the binding refuses. Then it looks at the main scene.
extends SceneTree

const SETTING := "res://../settings/demo/setting.toml"
const PLANET := "auth:/corrowan/dassery/tannerow"
const MOON := "auth:/corrowan/dassery/pellerby"
## One game hour, in time units.
const HOUR := 3600 * 60

var _failed := false


func _initialize() -> void:
	_play()
	_refuse()
	_start()
	await _show_main_scene()
	if _failed:
		quit(1)
		return
	print("SESSION-OK")
	quit(0)


func _play() -> void:
	var core := _new_game(1)
	_expect("the time of a new game", core.time(), 0)
	_expect("the body of a new game", core.player_body(), PLANET)
	_expect("the units of a game second", Core.SECOND * 3600, HOUR)

	_expect("the answer to a wait", core.wait(HOUR), "ok")
	_expect("the time after an hour", core.time(), HOUR)

	# Numbers that 32 bits cannot hold.
	var place := PackedFloat64Array([1_100_000.1, -0.3, 7.0000000001])
	_expect("the answer to a teleport", core.teleport(MOON, place), "ok")
	_expect("the body after a teleport", core.player_body(), MOON)
	_expect("the position after a teleport", core.player_position(), place)
	_expect("the time after a teleport", core.time(), HOUR)
	_expect("the answer to a teleport back", core.teleport(PLANET, place), "ok")
	_expect("the body after a teleport back", core.player_body(), PLANET)


func _refuse() -> void:
	var core := _new_game(1)
	var start := core.player_position()
	var place := PackedFloat64Array([0.0, 0.0, 4_000_000.0])
	_expect("a wait of less than no time", core.wait(-1), "a wait cannot be negative")
	_expect("a teleport to two numbers", core.teleport(PLANET, place.slice(1)), "a position has three coordinates, not 2")
	_expect("a teleport to no path ID", core.teleport("Nowhere", place).contains("Nowhere"), true)
	_expect("a teleport to no body", core.teleport("auth:/nowhere", place).contains("auth:/nowhere"), true)
	_expect("the time after what was refused", core.time(), 0)
	_expect("the body after what was refused", core.player_body(), PLANET)
	_expect("the position after what was refused", core.player_position(), start)


func _start() -> void:
	var start := _new_game(1).player_position()
	_expect("the start with the same seed", _new_game(1).player_position(), start)
	_expect("another start with another seed", _new_game(2).player_position() != start, true)
	_expect("another start with a seed below 0", _new_game(-1).player_position() != start, true)
	var below_zero := _new_game(-1).player_position()
	_expect("another start with the seed -1 than with -2", _new_game(-2).player_position() != below_zero, true)
	_expect("another start with the seed -1 than with 0", _new_game(0).player_position() != below_zero, true)
	var error: Variant = Core.new_game("no-such/setting.toml", 1)
	_expect("no game without a setting", error is String and str(error).contains("no-such/setting.toml"), true)


func _show_main_scene() -> void:
	var path: String = ProjectSettings.get_setting("application/run/main_scene")
	var main_scene: PackedScene = load(path)
	var scene: Node = main_scene.instantiate()
	root.add_child(scene)
	await process_frame
	var text := ""
	for label: Label in scene.find_children("*", "Label", true, false):
		text += label.text + "\n"
	_expect("the time on the main scene", text.contains("0 d 00:00:00"), true)
	_expect("the body on the main scene", text.contains(PLANET), true)


func _new_game(world_seed: int) -> Core:
	return Core.new_game(ProjectSettings.globalize_path(SETTING), world_seed)


func _expect(what: String, got: Variant, want: Variant) -> void:
	if got != want:
		print("%s: got %s, not %s" % [what, got, want])
		_failed = true
