## Saves and loads with the keys of the main scene, and once with the buttons of a pad, and checks
## the file, what the core then says and what the scene shows. Some saves are of games that this
## session makes itself, to give the scene a player that no key leads to. The save before the last one
## it loads with the panel, from its page of the saves.
extends "res://tests/client_session.gd"

## The demo with no `narrator.toml` beside it: a key or a panel that breaks then reaches no narrator
## (ADR 0016, M6).
const DEMO := "res://tests/fixtures/setting.toml"
const PLANET := "auth:/corrowan/dassery/tannerow"
## A setting that this session writes. Its one body gets another name between a save and a load.
const STILL := "user://still/setting.toml"
const STILL_WORLD := """
realm = [{ id = "auth:/still", name = "Still" }]
system = [{ id = "auth:/still/air", name = "Air" }]
body = [{ id = "auth:/still/air/%s", name = "Body", kind = "moon", radius = 9_000.0, region_grid = 32 }]
player = [{ id = "auth:/still/player", body = "auth:/still/air/%s", position = [0.0, 0.0, 1.0] }]
"""
const KEYS: Dictionary[String, Key] = {
	"move_forward": KEY_W, "wait": KEY_T, "save": KEY_F5, "load": KEY_F9,
}
const BUTTONS: Dictionary[String, JoyButton] = {
	"save": JOY_BUTTON_START, "load": JOY_BUTTON_BACK, "panel": JOY_BUTTON_RIGHT_SHOULDER,
	"page_right": JOY_BUTTON_DPAD_RIGHT, "ui_accept": JOY_BUTTON_A,
}
## One game hour, in time units.
const HOUR := 3600 * 60

## Where the scene has its save, as a path of the operating system.
var _file := ""
## Whether the session presses the buttons of a pad now, and not the keys.
var _pad := false


func _initialize() -> void:
	_keys = KEYS
	# This session writes over saves, so it does not start where somebody has some.
	if DirAccess.dir_exists_absolute("user://saves"):
		print("user://saves is there already. Run this session with scripts/godot-session.sh, which gives it a directory of its own.")
		quit(1)
		return
	await _start()
	await _load_nothing()
	await _save_and_load()
	await _load_no_earlier_save()
	await _load_the_earlier_save()
	await _save_and_load_with_a_pad()
	await _refuse_a_save()
	await _refuse_a_cut_save()
	await _load_another_world()
	await _load_a_player_too_far_away()
	await _load_a_player_in_no_region()
	await _load_the_earlier_save_beside_a_broken_narrator_file()
	await _stop()
	if _failed:
		quit(1)
		return
	print("SESSION-OK")
	quit(0)


func _start() -> void:
	var path: String = ProjectSettings.get_setting("application/run/main_scene")
	var main_scene: PackedScene = load(path)
	_scene = main_scene.instantiate()
	_scene.setting = DEMO
	root.add_child(_scene)
	# From here on the session is always where a physics frame begins, before the scene's part.
	await physics_frame
	_expect("no narrator.toml is beside the setting", FileAccess.file_exists(ProjectSettings.globalize_path(_scene.setting).get_base_dir().path_join("narrator.toml")), false)
	_expect("the ID and the packs of the setting are the demo's", _id_and_packs(DEMO), _id_and_packs("res://../settings/demo/setting.toml"))
	_expect("the file of the save", _scene.save_file, "user://saves/demo.jsonl")
	_file = ProjectSettings.globalize_path(_scene.save_file)


func _load_nothing() -> void:
	var core := _scene.core
	await _hold("load", 10)
	_expect("the reason of a load with no save", _readout("Refused").begins_with("the save was not read: "), true)
	_expect("the game after a load with no save", _scene.core, core)
	var no_setting: Variant = Core.load("no-such/setting.toml", _file)
	_expect("no load without a setting", no_setting is String and str(no_setting).contains("no-such/setting.toml"), true)


func _save_and_load() -> void:
	_expect("there is no directory of saves before the first", DirAccess.dir_exists_absolute(_file.get_base_dir()), false)
	_expect("no line of a save before the first", _readout("Saved"), "")
	_expect("no line of differences in a new game", _readout("Loaded"), "")
	_press("move_forward")
	await _steps(30)
	_press("save")
	await _steps(1)
	# The press counts in the frame that begins here, and before its step.
	var time := _scene.core.time()
	var place := _scene.core.player_position()
	await _steps(59)
	_press("save", false)
	_press("move_forward", false)
	_expect("the reason goes with a save that is done", _readout("Refused"), "")
	_expect("the walk went on", _scene.core.player_position() != place, true)
	await _hold("wait", 10, HOUR)
	_scene._process(0)
	_expect("the line of the save", _readout("Saved"), _clock(time))
	_expect("the line of the time beside it", _readout("Time"), _clock(_scene.core.time()))

	_scene.heading = 1.0
	_scene.pitch = 0.5
	_scene.check_answer("Refused", "a reason")
	await _load_the_save("a save", time, place)
	_expect("the reason goes with a load that is done", _readout("Refused"), "")
	_expect("the heading and the pitch", [_scene.heading, _scene.pitch], [0.0, 0.0])
	_expect("the camera after a load", _scene.camera.rotation, Vector3.ZERO)
	_expect("the line of the save after a load", _readout("Saved"), _clock(time))
	_expect("no line of differences after a load with none", _readout("Loaded"), "")
	_look("after a load")
	# The key stays down.
	await _steps(28)
	_expect("a press loads once", _scene.core.time(), time + 28 * STEP)
	_press("load", false)


## One save has been made so far.
func _load_no_earlier_save() -> void:
	var bytes := FileAccess.get_file_as_bytes(_file)
	var saved := _readout("Saved")
	var core := _scene.core
	_expect("the line of the page with one save", await _open_the_saves(), "There is no earlier save")
	await _press_and_step("ui_accept")
	_expect("the panel closes all the same", _scene.panel.visible, false)
	_expect("the game after no earlier save", _scene.core, core)
	_expect("no reason after no earlier save", _readout("Refused"), "")
	_expect("the line of the save after no earlier save", _readout("Saved"), saved)
	_expect("the only file of saves", DirAccess.get_files_at(_file.get_base_dir()), PackedStringArray(["demo.jsonl"]))
	_expect("the file after no earlier save", FileAccess.get_file_as_bytes(_file) == bytes, true)
	await _open_with_the_saves_alone("There is no earlier save")
	_pad = false


## Saves, walks and waits, saves again, and loads the save before that one.
func _load_the_earlier_save() -> void:
	_press("save")
	await _steps(1)
	var time := _scene.core.time()
	var place := _scene.core.player_position()
	await _steps(9)
	_press("save", false)
	var first := FileAccess.get_file_as_bytes(_file)
	await _hold("move_forward", 30)
	await _hold("wait", 10, HOUR)
	await _hold("save", 10)
	var second := FileAccess.get_file_as_bytes(_file)
	_expect("the second save is another one", second != first, true)
	# The editors list every file of this directory, so they have the save and the one before it.
	_expect("the files of saves", DirAccess.get_files_at(_file.get_base_dir()), PackedStringArray(["demo.jsonl", "demo.jsonl.earlier"]))

	await _open_with_the_saves_alone("Load the earlier save")
	_expect("the line of the page with two saves", await _open_the_saves(), "Load the earlier save")
	await _load_the_save("the earlier save", time, place, "ui_accept")
	_press("ui_accept", false)
	_expect("the panel closes with the load", _scene.panel.visible, false)
	_expect("no reason after the load of the earlier save", _readout("Refused"), "")
	_expect("the loaded game is saved beside", _scene.core.save(ProjectSettings.globalize_path("user://loaded")), "ok")
	_expect("it is the game of the first save", FileAccess.get_file_as_bytes("user://loaded") == first, true)
	_expect("a load leaves the save", FileAccess.get_file_as_bytes(_file) == second, true)
	_expect("and the earlier one", FileAccess.get_file_as_bytes(_file + ".earlier") == first, true)
	_pad = false


## The page loads as the key does, which reads `narrator.toml` again (ADR 0016, M6). A broken file
## gives no provider, and the reason shows that it was read.
func _load_the_earlier_save_beside_a_broken_narrator_file() -> void:
	_write_still_world("stone")
	_write("user://still/narrator.toml", "endpoint = 5\n".to_utf8_buffer())
	_scene.setting = STILL
	var game := _new_game(STILL, 1)
	var place := game.player_position()
	for i: int in 2:
		_expect("a game beside the broken file is saved", game.save(_file), "ok")
	_expect("no line of the narrator yet", _readout("Narrator"), "")
	await _open_the_saves()
	await _load_the_save("beside a broken narrator file", 0, place, "ui_accept")
	_press("ui_accept", false)
	_expect("the line of the narrator after the load", _readout("Narrator").begins_with("narrator.toml: "), true)
	_expect("the file goes", DirAccess.remove_absolute("user://still/narrator.toml"), OK)
	_pad = false


## As where the core refuses the places of the travel page: the page of the saves still has its line,
## and the panel opens for it. No session brings the core to refuse them, so the travel page is taken
## out for a moment.
func _open_with_the_saves_alone(line: String) -> void:
	var tabs := _scene.panel.tabs
	var travel := tabs.get_child(0)
	tabs.remove_child(travel)
	_pad = true
	await _tap("panel")
	_expect("the panel opens for the page of the saves alone", _scene.panel.visible, true)
	var list := _scene.panel.page()
	_expect("with its line", list.get_item_text(0), line)
	await _tap("panel")
	_expect("and closes again", _scene.panel.visible, false)
	tabs.add_child(travel)
	tabs.move_child(travel, 0)


## Like `_tap`, and the steps go on: a choice that loads no game does not end its frame.
func _press_and_step(action: String) -> void:
	_press(action)
	await _steps(2)
	_press(action, false)
	await physics_frame


## Opens the panel with the pad and turns to the page of the saves. Gives the text of its line.
func _open_the_saves() -> String:
	_pad = true
	await _tap("panel")
	await _tap("page_right")
	var list := _scene.panel.page()
	return list.get_item_text(0)


func _tap(action: String) -> void:
	_press(action)
	await physics_frame
	await physics_frame
	_press(action, false)
	await physics_frame


## The keys play on in between.
func _save_and_load_with_a_pad() -> void:
	var bytes := FileAccess.get_file_as_bytes(_file)
	_pad = true
	_press("save")
	await _steps(1)
	var time := _scene.core.time()
	var place := _scene.core.player_position()
	await _steps(9)
	_press("save", false)
	_expect("the pad writes a save", FileAccess.get_file_as_bytes(_file) != bytes, true)
	_expect("the line of the pad's save", _readout("Saved"), _clock(time))
	_pad = false
	await _hold("move_forward", 30)
	await _hold("wait", 10, HOUR)
	_expect("the keys walked on", _scene.core.player_position() != place, true)
	_pad = true
	await _load_the_save("a save of the pad", time, place)
	await _steps(10)
	_expect("a press of the pad loads once", _scene.core.time(), time + 10 * STEP)
	_press("load", false)
	_pad = false


func _refuse_a_save() -> void:
	var bytes := FileAccess.get_file_as_bytes(_file)
	var earlier := FileAccess.get_file_as_bytes(_file + ".earlier")
	var saved := _readout("Saved")
	_expect("there is an earlier save, not as the last one", earlier.size() > 0 and earlier != bytes, true)
	_expect("a directory where the new file goes", DirAccess.make_dir_absolute(_file + ".new"), OK)
	await _hold("save", 10)
	_expect("the reason of a save that is not written", _readout("Refused").begins_with("the save was not written: "), true)
	_expect("the old save stays", bytes.size() > 0 and FileAccess.get_file_as_bytes(_file) == bytes, true)
	_expect("the line of the old save stays", _readout("Saved"), saved)
	_expect("the earlier save stays", FileAccess.get_file_as_bytes(_file + ".earlier") == earlier, true)
	_look("after a save that is not written")
	_expect("the directory goes", DirAccess.remove_absolute(_file + ".new"), OK)
	# Now the save before cannot be kept, so the new one is not written either.
	_expect("a directory where the kept file goes", DirAccess.make_dir_absolute(_file + ".earlier.new"), OK)
	_scene.check_answer("Refused", "ok")
	await _hold("save", 10)
	_expect("the reason of a save before which none is kept", _readout("Refused").begins_with("the save was not written: "), true)
	_expect("the old save stays then too", FileAccess.get_file_as_bytes(_file) == bytes, true)
	_expect("and the earlier one", FileAccess.get_file_as_bytes(_file + ".earlier") == earlier, true)
	_expect("the line of the save stays then too", _readout("Saved"), saved)
	_expect("that directory goes", DirAccess.remove_absolute(_file + ".earlier.new"), OK)
	# What is at the path cannot be opened: a link to itself, which no user can open.
	var saves := DirAccess.open(_file.get_base_dir())
	_expect("the save goes", saves.remove(_file), OK)
	_expect("a link to itself in its place", saves.create_link(_file, _file), OK)
	_scene.check_answer("Refused", "ok")
	await _hold("save", 10)
	_expect("the reason of a save over what cannot be opened", _readout("Refused").begins_with("the save was not written: "), true)
	_expect("the link stays", saves.is_link(_file), true)
	_expect("the earlier save stays beside it", FileAccess.get_file_as_bytes(_file + ".earlier") == earlier, true)
	_expect("the link goes", saves.remove(_file), OK)
	# A directory there is no regular file, so it is refused before it is opened. It stays where it is.
	_expect("a directory in its place", saves.make_dir(_file), OK)
	_scene.check_answer("Refused", "ok")
	await _hold("save", 10)
	_expect("the reason of a save over what cannot be read", _readout("Refused").begins_with("the save was not written: "), true)
	_expect("the directory stays at the path", saves.dir_exists(_file), true)
	_expect("the earlier save stays beside that too", FileAccess.get_file_as_bytes(_file + ".earlier") == earlier, true)
	_expect("the line of the save stays after both", _readout("Saved"), saved)
	_expect("the directory at the path goes", saves.remove(_file), OK)
	_write(_file, bytes)
	await _hold("save", 10)
	_expect("the next save is written", FileAccess.get_file_as_bytes(_file) != bytes, true)
	_expect("the line of the next save", _readout("Saved") != saved, true)
	_expect("the file on the way is gone", FileAccess.file_exists(_file + ".new"), false)


func _refuse_a_cut_save() -> void:
	var bytes := FileAccess.get_file_as_bytes(_file)
	_write(_file, bytes.slice(0, -1))
	var core := _scene.core
	await _hold("load", 10)
	_expect("the reason of a cut save", _readout("Refused"), "the save does not end with the end of a line")
	_expect("the game after a cut save", _scene.core, core)
	_write(_file, bytes)

	var earlier := FileAccess.get_file_as_bytes(_file + ".earlier")
	_write(_file + ".earlier", earlier.slice(0, -1))
	_scene.check_answer("Refused", "ok")
	await _open_the_saves()
	await _press_and_step("ui_accept")
	_expect("the reason of a cut earlier save", _readout("Refused"), "the save does not end with the end of a line")
	_expect("the game after a cut earlier save", _scene.core, core)
	_expect("the panel is closed then", _scene.panel.visible, false)
	_write(_file + ".earlier", earlier)
	_pad = false


## Of another seed, with the player near the old origin.
func _load_another_world() -> void:
	_scene._process(0)
	var made: Dictionary[int, String] = {}
	for id: String in _scene.nodes:
		made[_scene.nodes[id].get_instance_id()] = id
	var origin := _scene.origin
	var ground := _vertices()
	var game := _new_game(DEMO, 2)
	var place := game.player_position()
	_expect("the region of the other start", game.region(PLANET, place), _scene.core.region(PLANET, origin))
	_expect("the other game is saved", game.save(_file), "ok")

	await _load_the_save("another world", 0, place)
	_expect("the origin is at the player", _scene.origin, place)
	var both := 0
	for id: String in _scene.nodes:
		both += int(made.values().has(id))
		_expect("a new node for " + id, made.has(_scene.nodes[id].get_instance_id()), false)
	_expect("something is in both worlds", both > 0, true)
	_expect("no old node is left", _scene.get_node("Entities").get_child_count(), _scene.nodes.size())
	_expect("the ground is another one", _vertices() != ground, true)
	_expect("it is that of the new game", _vertices() == _scene.core.ground(_scene.origin, _scene.terrain.offsets), true)
	_look("in another world")
	_press("load", false)


func _load_a_player_too_far_away() -> void:
	var game := _new_game(DEMO, 1)
	var start := game.player_position()
	var far := PackedFloat64Array([1.7e308, 1.7e308, 1.7e308])
	_expect("a teleport too far away for a number", game.teleport(PLANET, far), "ok")
	_expect("a region is there", game.region(PLANET, far) != "", true)
	var why := "the origin is too far away for a number"
	_expect("the place of the player there", game.player_place(far), why)
	_expect("what is near there", game.nearby(200.0, far), why)
	_expect("what is in reach there", game.in_reach(far), why)
	_expect("the ground there", game.ground(far, PackedFloat64Array([0.0])), why)
	_expect("a turn from there", game.turn(far, start), why)
	_expect("a turn to there", game.turn(start, far), why)
	_expect("the game there is saved", game.save(_file), "ok")

	await _load_the_save("a player too far away", 0, far)
	_press("load", false)
	await _expect_no_world("too far away", why)


## The report of this load has a line for the pack and one for the body (ADR 0006, W3 and W6). The one
## for the pack is gone from the next save.
func _load_a_player_in_no_region() -> void:
	DirAccess.make_dir_recursive_absolute("user://still/pack/records")
	_write(STILL, 'id = "still"\npacks = ["pack"]'.to_utf8_buffer())
	_write("user://still/pack/pack.toml", 'id = "still"\nversion = "0.1.0"'.to_utf8_buffer())
	_write_still_world("stone")
	var game := _new_game(STILL, 1)
	var place := game.player_position()
	_expect("the game on the body is saved", game.save(_file), "ok")
	_write_still_world("rock")
	_scene.setting = STILL

	await _load_the_save("a player in no region", 0, place)
	_press("load", false)
	_expect("the line of the differences", _readout("Loaded"), "differences between this save and this world: 2")
	_expect("the body is that of the save", _scene.core.player_body(), "auth:/still/air/stone")
	_expect("the player is in no region", _scene.core.region("auth:/still/air/stone", place), "")
	await _expect_no_world("in no region", "the origin is in no region of the player's body")
	_expect("the line after a load of the next save", _readout("Loaded"), "differences between this save and this world: 1")


## After what only a panic in the binding gives (ADR 0015, D8).
func _stop() -> void:
	_scene.setting = DEMO
	var game := _new_game(DEMO, 1)
	_expect("a last game is saved", game.save(_file), "ok")
	await _load_the_save("the last game", 0, game.player_position())
	_press("load", false)
	_expect("the line of the differences goes with a load that has none", _readout("Loaded"), "")
	await _steps(10)
	var bytes := FileAccess.get_file_as_bytes(_file)
	var core := _scene.core
	var time := core.time()
	_scene.check_answer("Step", "")
	for action: String in ["save", "load"]:
		_press(action)
		for i: int in 5:
			await physics_frame
		_press(action, false)
		_expect("the file after a stop and " + action, FileAccess.get_file_as_bytes(_file) == bytes, true)
		_expect("the game after a stop and " + action, _scene.core, core)
		_expect("the time after a stop and " + action, core.time(), time)


## Presses the key of an action, or the button of the pad, and looks at the game right after the frame
## that loads it. It stays down.
func _load_the_save(what: String, time: int, place: PackedFloat64Array, action: String = "load") -> void:
	var core := _scene.core
	_press(action)
	await physics_frame
	await physics_frame
	_expect(what + ": the game is a new one", _scene.core != core, true)
	_expect(what + ": the time right after the load", _scene.core.time(), time)
	_expect(what + ": the place right after the load", _scene.core.player_position(), place)


## The scene has a player and no place to show: it says why, and the player can still wait, save
## and load.
func _expect_no_world(when: String, why: String) -> void:
	var core := _scene.core
	for i: int in 2:
		await physics_frame
		await process_frame
	for caption: String in ["Ground", "Near", "In reach"]:
		_expect(when + ": the line " + caption, _readout(caption), why)
	_expect(when + ": the reason why there is no step", _readout("Step") != "", true)
	_expect(when + ": no node", [_scene.nodes.size(), _scene.get_node("Entities").get_child_count()], [0, 0])
	_expect(when + ": no patch", _scene.terrain.mesh == null, true)
	await physics_frame
	var time := core.time()
	var bytes := FileAccess.get_file_as_bytes(_file)
	_press("wait")
	await physics_frame
	await physics_frame
	_press("wait", false)
	_expect(when + ": a wait works", core.time(), time + HOUR)
	_press("save")
	await physics_frame
	await physics_frame
	_press("save", false)
	_expect(when + ": a save works", FileAccess.get_file_as_bytes(_file) != bytes, true)
	_expect(when + ": the line of the save", _readout("Saved"), _clock(time + HOUR))
	await _load_the_save(when + ", from its own save", time + HOUR, core.player_position())
	_press("load", false)


func _press(action: String, pressed: bool = true) -> void:
	if not _pad:
		super(action, pressed)
		return
	var event := InputEventJoypadButton.new()
	event.button_index = BUTTONS[action]
	event.pressed = pressed
	_send(event)


## The scene shows the player's place, and all of its lines fit in.
func _look(when: String) -> void:
	_scene._process(0)
	var place: Vector3 = _scene.core.player_place(_scene.origin)
	_expect(when + ": the camera is at the eyes of the player", _scene.camera.global_position.distance_to(place + Vector3(0, 1.7, 0)) < 0.01, true)
	_expect(when + ": the overlay is in the window", _window().encloses(_scene.overlay.get_global_rect()), true)


## A time as the overlay shows it. This session stays within the first day.
func _clock(units: int) -> String:
	var time := Time.get_time_string_from_unix_time(floori(units / float(Core.SECOND)))
	return "0 d " + time


## Where the vertices of the ground are.
func _vertices() -> PackedVector3Array:
	var mesh: ArrayMesh = _scene.terrain.mesh
	if mesh == null:
		return PackedVector3Array()
	return mesh.surface_get_arrays(0)[Mesh.ARRAY_VERTEX]


func _write_still_world(body: String) -> void:
	_write("user://still/pack/records/world.toml", (STILL_WORLD % [body, body]).to_utf8_buffer())


func _write(path: String, bytes: PackedByteArray) -> void:
	var file := FileAccess.open(path, FileAccess.WRITE)
	file.store_buffer(bytes)
	file.close()


## What the file of a setting has, in its own order: the core gives the packs in load order.
func _id_and_packs(setting: String) -> Array:
	var path := ProjectSettings.globalize_path(setting)
	var values: Dictionary[String, Variant] = {}
	for line: String in FileAccess.get_file_as_string(path).split("\n"):
		var sides := line.split(" = ")
		if sides.size() == 2:
			values[sides[0]] = JSON.parse_string(sides[1])
	var packs: Array = values["packs"]
	return [values["id"], packs.map(func(pack: String) -> String: return path.get_base_dir().path_join(pack).simplify_path())]


func _new_game(setting: String, world_seed: int) -> Core:
	return Core.new_game(ProjectSettings.globalize_path(setting), world_seed)
