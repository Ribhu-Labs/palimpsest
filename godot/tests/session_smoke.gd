## Plays a game in the demo setting through the binding: a wait, two teleports and what
## the binding refuses. Then it looks at the main scene.
extends SceneTree

const SETTING := "res://../settings/demo/setting.toml"
const PLANET := "auth:/corrowan/dassery/tannerow"
const MOON := "auth:/corrowan/dassery/pellerby"
## One game hour, in time units.
const HOUR := 3600 * 60
const LARGEST_INT := 9223372036854775807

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

	_expect("the answer to a wait", core.wait(HOUR), "")
	_expect("the time after an hour", core.time(), HOUR)

	# Numbers that 32 bits cannot hold.
	var place := PackedFloat64Array([1_100_000.1, -0.3, 7.0000000001])
	_expect("the answer to a teleport", core.teleport(MOON, place), "")
	_expect("the body after a teleport", core.player_body(), MOON)
	_expect("the position after a teleport", core.player_position(), place)
	_expect("the time after a teleport", core.time(), HOUR)
	_expect("the answer to a teleport back", core.teleport(PLANET, place), "")
	_expect("the body after a teleport back", core.player_body(), PLANET)


func _refuse() -> void:
	var core := _new_game(1)
	var start := core.player_position()
	var place := PackedFloat64Array([0.0, 0.0, 4_000_000.0])
	_expect("a wait of less than no time", core.wait(-1), "a wait cannot be negative")
	_expect("a teleport to two numbers", core.teleport(PLANET, place.slice(1)), "a position is three numbers, not 2")
	_expect("a teleport to no path ID", core.teleport("Nowhere", place), "\"Nowhere\" is not a path ID")
	_expect("a teleport to no body", core.teleport("auth:/nowhere", place).contains("auth:/nowhere"), true)
	_expect("the time after what was refused", core.time(), 0)
	_expect("the body after what was refused", core.player_body(), PLANET)
	_expect("the position after what was refused", core.player_position(), start)

	_expect("the answer to the longest wait", core.wait(LARGEST_INT), "")
	_expect("the answer to one more", core.wait(1), "")
	_expect("a time that no int holds", core.time(), LARGEST_INT)


func _start() -> void:
	var start := _new_game(1).player_position()
	_expect("the start with the same seed", _new_game(1).player_position(), start)
	_expect("another start with another seed", _new_game(2).player_position() != start, true)
	_expect("another start with a seed below 0", _new_game(-1).player_position() != start, true)
	var error: Variant = Core.new_game("no-such/setting.toml", 1)
	_expect("no game without a setting", error is String and error.contains("no-such/setting.toml"), true)


func _show_main_scene() -> void:
	var scene: Label = load(ProjectSettings.get_setting("application/run/main_scene")).instantiate()
	root.add_child(scene)
	await process_frame
	_expect("the text of the main scene", scene.text, "Game time: 0 s\nBody: " + PLANET)


func _new_game(world_seed: int) -> Core:
	return Core.new_game(ProjectSettings.globalize_path(SETTING), world_seed)


func _expect(what: String, got: Variant, want: Variant) -> void:
	if got != want:
		print("%s: got %s, not %s" % [what, got, want])
		_failed = true
