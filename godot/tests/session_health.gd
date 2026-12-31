## The condition of the player on its panel, what is in hand, a use, a sleep, and death
## (docs/adr/0016-client-rendering-and-floating-origin.md, D10). It plays in a setting with a harmful
## planet, and compares the panel with what the core says. Its last frames show a dead player.
extends "res://tests/client_session.gd"

## No narrator.toml is beside it: a key that breaks then reaches no narrator (ADR 0016, M6).
const SETTING := "res://tests/fixtures/health/setting.toml"
const KEYS: Dictionary[String, Key] = {
	"move_forward": KEY_W, "look_right": KEY_RIGHT, "look_up": KEY_UP, "jump": KEY_SPACE,
	"take": KEY_E, "drop": KEY_Q, "wait": KEY_T, "consult": KEY_N, "use_anomaly": KEY_U,
	"use_item": KEY_V, "item_previous": KEY_Z, "item_next": KEY_X, "save": KEY_F5, "load": KEY_F9,
	"panel": KEY_M, "page_right": KEY_RIGHT, "ui_accept": KEY_ENTER,
}
const PAD: Dictionary[String, JoyButton] = {
	"jump": JOY_BUTTON_A, "take": JOY_BUTTON_X, "drop": JOY_BUTTON_B, "wait": JOY_BUTTON_Y,
	"consult": JOY_BUTTON_LEFT_SHOULDER, "use_anomaly": JOY_BUTTON_RIGHT_STICK,
	"use_item": JOY_BUTTON_DPAD_DOWN, "item_previous": JOY_BUTTON_DPAD_LEFT,
	"item_next": JOY_BUTTON_DPAD_RIGHT, "save": JOY_BUTTON_START, "load": JOY_BUTTON_BACK,
	"panel": JOY_BUTTON_RIGHT_SHOULDER,
	"page_right": JOY_BUTTON_DPAD_RIGHT, "ui_accept": JOY_BUTTON_A,
}
## One game hour, in time units.
const HOUR := 3600 * 60
## What the fixture's planet takes outside, in points of health an hour (`health.toml` there).
const HARMS: Dictionary[String, int] = {"oxygen": 24, "temperature": 400, "radiation": 30, "toxins": 20}

var _pad := false
## The place that the player walks from into the shed, from the origin.
var _out: Vector3


func _initialize() -> void:
	# This session writes a save, so it does not start where somebody has some.
	if DirAccess.dir_exists_absolute("user://saves"):
		print("user://saves is there already. Run this session with scripts/godot-session.sh, which gives it a directory of its own.")
		quit(1)
		return
	await _no_game_has_no_panel()
	await _start()
	await _harmed_outside()
	await _take_and_choose()
	await _safe_in_a_building()
	await _use_what_is_in_hand()
	await _sleep_in_the_building()
	await _die_in_a_wait()
	await _play_no_more()
	await _save_no_more()
	await _load_the_game_again()
	await _die_in_a_sleep()
	if _failed:
		quit(1)
		return
	print("SESSION-OK")
	quit(0)


func _main_scene() -> Main:
	var path: String = ProjectSettings.get_setting("application/run/main_scene")
	var main_scene: PackedScene = load(path)
	return main_scene.instantiate()


func _no_game_has_no_panel() -> void:
	var scene := _main_scene()
	scene.setting = "res://tests/fixtures/health/no-such.toml"
	root.add_child(scene)
	await physics_frame
	await process_frame
	var panel: Control = scene.get_node("Features/Vitals/Panel")
	_expect("no panel without a game", panel.visible, false)
	scene.free()


func _start() -> void:
	_scene = _main_scene()
	_scene.setting = SETTING
	root.add_child(_scene)
	# From here on the session is always where a physics frame begins, before the scene's part.
	await physics_frame
	_expect("no narrator.toml is beside the setting", FileAccess.file_exists(ProjectSettings.globalize_path(SETTING).get_base_dir().path_join("narrator.toml")), false)
	var condition: Dictionary = _scene.core.condition()
	for harm: String in HARMS:
		_expect("what the planet takes by " + harm, condition[harm], HARMS[harm])


## Health falls while the player stands outside.
func _harmed_outside() -> void:
	await _check_panel("at the start", "")
	var health := _number("HEALTH")
	await _steps(200)
	await _check_panel("after standing outside", "")
	_expect("health falls outside", _number("HEALTH") < health, true)


## The hand stays on its item when others are taken, also one that sorts before it.
func _take_and_choose() -> void:
	_pad = true
	await _tap("take")
	await _check_panel("with the rations", "ration-pack (1 of 1)")
	await _tap("take")
	await _check_panel("with the water too", "ration-pack (1 of 2)")
	await _tap("take")
	await _check_panel("with the kit too, which sorts before both", "ration-pack (2 of 3)")
	await _tap("item_previous")
	await _check_panel("the one before", "patch-kit (1 of 3)")
	await _tap("item_previous")
	await _check_panel("none is before the first", "patch-kit (1 of 3)")
	_pad = false
	await _tap("item_next")
	await _check_panel("the next one, by its key", "ration-pack (2 of 3)")
	await _tap("item_next")
	await _tap("item_next")
	await _check_panel("none is after the last", "water-flask (3 of 3)")
	await _tap("item_previous")
	_pad = true
	await _tap("item_next")
	await _check_panel("the next one, by the pad", "water-flask (3 of 3)")
	await _tap("item_previous")
	await _check_panel("back on the rations", "ration-pack (2 of 3)")
	# Alive, so this game can be loaded after a death. Twice, so that there is an earlier save too.
	_pad = false
	await _tap("save")
	await _tap("save")
	_expect("the save is written", _readout("Refused"), "")


## In the crane shed nothing harms, and the lines of what harms only where it does are gone.
func _safe_in_a_building() -> void:
	_out = _scene.core.player_place(_scene.origin)
	await _walk_to(_place_of("/crane-shed/spool"))
	await _check_panel("in the shed", "ration-pack (2 of 3)")
	var condition: Dictionary = _scene.core.condition()
	for harm: String in HARMS:
		_expect("nothing takes by %s in the shed" % harm, condition[harm], 0)
	var health := _number("HEALTH")
	await _steps(200)
	await _check_panel("after standing in the shed", "ration-pack (2 of 3)")
	_expect("health stops falling in a building", _number("HEALTH"), health)
	for i: int in 5:
		await _tap("wait")
	await _check_panel("after five hours", "ration-pack (2 of 3)")


## A use takes what is in hand: by its key and by its pad control.
func _use_what_is_in_hand() -> void:
	var hunger := _number("HUNGER")
	_expect("the player is hungry", hunger > 0, true)
	_pad = false
	await _tap_and_check("use_item", func() -> bool: return _carried_kinds().size() < 3, "after the rations", "patch-kit (1 of 2)")
	_expect("the rations still the hunger", _number("HUNGER"), 0)
	_expect("and are gone", _carried_kinds(), ["item/patch-kit", "item/water-flask"])
	var health := _number("HEALTH")
	_pad = true
	await _tap("use_item")
	await _check_panel("after the kit", "water-flask (1 of 1)")
	_expect("the kit mends health", _number("HEALTH") > health, true)
	_expect("and is gone", _carried_kinds(), ["item/water-flask"])
	_expect("nothing is refused", _readout("Refused"), "")
	# The spool gives nothing, so its use is refused, and the panel says which is in hand.
	await _tap("take")
	await _check_panel("with the spool, which sorts before the water", "water-flask (2 of 2)")
	await _tap("item_previous")
	await _tap("use_item")
	_expect("the reason of a use that gives nothing", _readout("Refused").ends_with("/crane-shed/spool gives nothing"), true)
	await _check_panel("the spool stays", "cable-spool (1 of 2)")
	_expect("the reason of a use of what is not carried", _scene.core.use_item("auth:/nothing"), "the player does not carry auth:/nothing")
	_expect("no use of what is no path ID", _scene.core.use_item("nothing") in ["ok", ""], false)


## The last page of the panel sleeps. A short sleep and a negative one are refused.
func _sleep_in_the_building() -> void:
	_expect("the reason of a short sleep", _scene.core.sleep(HOUR), "a sleep is at least 6 standard hours")
	_expect("the reason of a negative sleep", _scene.core.sleep(-1), "a sleep cannot be negative")
	_expect("the player is tired", _number("FATIGUE") > 0, true)
	_pad = true
	await _open_the_sleep_page()
	_expect("the line of the page", _marked_line(), "Sleep for 8 hours")
	await _fits("with the panel open")
	var time := _scene.core.time()
	await _tap_and_check("ui_accept", func() -> bool: return _scene.core.time() - time > HOUR, "after the sleep", "cable-spool (1 of 2)")
	_expect("eight hours pass, and the four steps of the press", _scene.core.time() - time, 8 * HOUR + 4 * STEP)
	_expect("the player is rested", _number("FATIGUE"), 0)
	_expect("the reason of the use goes with the sleep", _readout("Refused"), "")


## Outside again, one more hour is the end.
func _die_in_a_wait() -> void:
	await _walk_to(_out)
	var health: int = _scene.core.condition()["health"]
	await _steps(100)
	await _check_panel("outside again", "cable-spool (1 of 2)")
	_expect("health falls outside again", _number("HEALTH") < health, true)
	await _tap("item_next")
	await _check_panel("the water in hand", "water-flask (2 of 2)")
	_pad = false
	await _tap_and_check("wait", func() -> bool: return _scene.core.condition()["dead"], "dead", "water-flask (2 of 2)")
	# The message names these two.
	var names: Array = InputMap.action_get_events("load").map(func(event: InputEvent) -> String: return event.as_text())
	_expect("the key that loads", names.any(func(name: String) -> bool: return name.begins_with("F9")), true)
	_expect("the button that loads", names.any(func(name: String) -> bool: return name.contains("Back")), true)
	_expect("no reason beside the message of the death", _readout("Step"), "")


## The keys of play and their controls on a pad change nothing, and no command reaches the core.
func _play_no_more() -> void:
	var view := [_scene.heading, _scene.pitch]
	var time := _scene.core.time()
	var state := _state()
	for pad: bool in [false, true]:
		_pad = pad
		for action: String in ["move_forward", "look_right", "look_up", "jump", "take", "drop", "wait", "consult", "use_anomaly", "item_previous", "item_next", "use_item"]:
			if not pad or PAD.has(action):
				await _tap(action)
				_expect("no command is refused for " + action, _readout("Refused"), "")
	# The sticks walk and look.
	for axis: JoyAxis in [JOY_AXIS_LEFT_Y, JOY_AXIS_RIGHT_X]:
		_push(axis, -1.0)
		await _steps_without_time(10)
		_push(axis, 0.0)
	_expect("no live step is refused", _readout("Step"), "")
	_expect("no time passes", _scene.core.time(), time)
	_expect("the view stays", [_scene.heading, _scene.pitch], view)
	await _check_panel("dead, after every key of play", "water-flask (2 of 2)")
	_expect("nothing has changed", _state(), state)
	# The panel opens for the earlier save, and the core refuses the sleep.
	_pad = false
	await _open_the_sleep_page()
	await _check_panel("dead, with the panel open", "water-flask (2 of 2)")
	await _fits("dead, with the panel open")
	await _tap("ui_accept")
	_expect("the core refuses the sleep of the dead", _readout("Refused"), "the player is dead")
	await _fits("dead")


## What is compared of the game across the keys of play, beside the time.
func _state() -> Array:
	var core := _scene.core
	return [core.condition(), core.carried(), core.player_body(), core.player_position(), core.nearby(100.0, _scene.origin), core.markets_near(100.0), core.news()]


## The save key and the pad's button, twice each, are refused with the reason, and the save and the
## one before it keep their bytes. `_load_the_game_again` then loads both.
func _save_no_more() -> void:
	var saves := _saves()
	for pad: bool in [false, true]:
		_pad = pad
		for press: int in 2:
			_scene.overlay.show_readout("Refused", "")
			await _tap("save")
			_expect("the reason of a save after a death", _readout("Refused"), "the player is dead")
	_expect("both saves stay as they were", _saves(), saves)
	# Where there is no save yet, not even the directory is made.
	_expect("the reason of a save elsewhere", _scene.core.save(ProjectSettings.globalize_path("user://dead/save")), "the player is dead")
	_expect("no directory is made", DirAccess.dir_exists_absolute("user://dead"), false)


## The bytes of the save and of the one before it.
func _saves() -> Array[PackedByteArray]:
	return [FileAccess.get_file_as_bytes(_scene.save_file), FileAccess.get_file_as_bytes(_scene.save_file + ".earlier")]


## A load, by the pad, by the key and from the panel, gives the game again, and the first item is in
## hand.
func _load_the_game_again() -> void:
	_pad = true
	var core := _scene.core
	await _tap("load")
	_expect("the pad loads a new game", _scene.core != core, true)
	_expect("in which the player lives", _scene.core.condition()["dead"], false)
	await _check_panel("after a load", "patch-kit (1 of 3)")
	_expect("the reason goes with the load", _readout("Refused"), "")
	var time := _scene.core.time()
	await _steps(10)
	_expect("the live steps go on", _scene.core.time() - time, 10 * STEP)
	_pad = false
	await _tap("wait")
	_expect("dead once more", _scene.core.condition()["dead"], true)
	core = _scene.core
	await _tap("load")
	_expect("the key loads too", _scene.core != core, true)
	_expect("in which the player lives again", _scene.core.condition()["dead"], false)
	await _tap("wait")
	core = _scene.core
	await _tap("panel")
	await _tap("page_right")
	_expect("the page of the saves opens for the dead", _marked_line(), "Load the earlier save")
	await _tap("ui_accept")
	_expect("it loads the earlier save", _scene.core != core, true)
	_expect("in which the player lives too", _scene.core.condition()["dead"], false)


## With the panel open `main.gd` takes a step of its own, which the core refuses after a death.
func _die_in_a_sleep() -> void:
	_pad = false
	await _open_the_sleep_page()
	await _tap("ui_accept")
	_expect("the sleep outside is the end", _scene.core.condition()["dead"], true)
	await _check_panel("dead in the sleep", "patch-kit (1 of 3)")
	_expect("no reason beside the message", _readout("Step"), "")
	await _tap("panel")
	await _steps_without_time(5)
	_scene._process(0)
	_expect("no step is refused with the panel open either", _readout("Step"), "")
	await _tap("panel")
	await _fits("at the end")
	for i: int in 5:
		await process_frame


func _open_the_sleep_page() -> void:
	await _tap("panel")
	await _tap("page_right")
	await _tap("page_right")


func _marked_line() -> String:
	var list := _scene.panel.page()
	return list.get_item_text(list.get_selected_items()[0]) if list.is_anything_selected() else ""


## The place of the entity whose ID ends so, from the origin.
func _place_of(end: String) -> Vector3:
	var near: Array[Dictionary] = _scene.core.nearby(100.0, _scene.origin)
	for entity: Dictionary in near:
		var id: String = entity["id"]
		if id.ends_with(end):
			return entity["place"]
	_expect("nothing ends with " + end, true, false)
	return Vector3.ZERO


## Turns the view to a place and holds W until the player is there.
func _walk_to(there: Vector3) -> void:
	var here: Vector3 = _scene.core.player_place(_scene.origin)
	var way := Vector2(there.x - here.x, there.z - here.z)
	_scene.heading = atan2(way.x, -way.y)
	_pad = false
	await _hold("move_forward", roundi(way.length() * 15))
	await _steps(2)
	var end: Vector3 = _scene.core.player_place(_scene.origin)
	_expect("the player is there", Vector2(there.x - end.x, there.z - end.z).length() < 0.2, true)


func _steps_without_time(count: int) -> void:
	for i: int in count:
		await physics_frame


func _carried_kinds() -> Array:
	var items: Array[Dictionary] = _scene.core.carried()
	return items.map(func(item: Dictionary) -> String: return item["kind"])


func _panel() -> PanelContainer:
	return _scene.get_node("Features/Vitals/Panel")


## The lines of the panel, by their captions.
func _lines() -> Dictionary[String, String]:
	var text: Label = _panel().get_child(0)
	var lines: Dictionary[String, String] = {}
	for line: String in text.text.split("\n"):
		lines[line.left(12).strip_edges()] = line.substr(12)
	return lines


## The first number of a line. `to_int` alone would join the two of `83 of 91`.
func _number(caption: String) -> int:
	var value: String = _lines().get(caption, "-1")
	return value.get_slice(" ", 0).to_int()


## The panel has the numbers of the core and no other line, and `in_hand` is what it says of that.
func _check_panel(when: String, in_hand: String) -> void:
	_scene._process(0)
	var condition: Dictionary = _scene.core.condition()
	var want: Dictionary[String, String] = {}
	if condition["dead"]:
		want["DEAD"] = "load: F9, or Back on a pad"
		_expect(when + ": no health is left", condition["health"], 0)
	want["HEALTH"] = "%d of %d" % [condition["health"], condition["ceiling"]]
	for harm: String in HARMS:
		var taken: int = condition[harm]
		if taken > 0 or harm in ["oxygen", "temperature"]:
			want[harm.to_upper()] = "-%d health an hour" % taken if taken > 0 else "ok"
	for need: String in ["fatigue", "hunger", "thirst"]:
		want[need.to_upper()] = str(condition[need])
	if in_hand != "":
		want["IN HAND"] = in_hand
	_expect(when + ": the lines of the panel", _lines(), want)
	_expect(when + ": the panel is there", _panel().is_visible_in_tree(), true)


## The panel is in the lower right of the window, beside the overlay and the paged panel.
func _fits(when: String) -> void:
	_scene._process(0)
	# The containers take their sizes on the next frame.
	await process_frame
	await process_frame
	var panel := _panel()
	var window := _window()
	# A headless window is 64 by 64, so the places are worked out from the sizes.
	_expect(when + ": the panel is in the lower right", panel.get_global_rect().end, root.get_visible_rect().end - Vector2(24, 24))
	var lower := Rect2(window.end - panel.size - Vector2(24, 24), panel.size)
	_expect(when + ": it is in the window", window.encloses(lower), true)
	_expect(when + ": it is beside the overlay", lower.intersects(_scene.overlay.get_global_rect()), false)
	var paged := _scene.panel
	if paged.visible:
		var upper := Rect2(window.size.x + paged.offset_left, paged.offset_top, paged.size.x, paged.size.y)
		_expect(when + ": it is below the paged panel", lower.intersects(upper), false)
		print("%s: paged panel %s" % [when, upper])
	print("%s: panel %s, overlay %s" % [when, lower, _scene.overlay.get_global_rect()])
	await physics_frame


## `_tap`, with a look at the panel in the first frame that is drawn after the change: the scene's
## `_process` is off, so it does not write the panel before `_check_panel` calls it.
func _tap_and_check(action: String, changed: Callable, when: String, in_hand: String) -> void:
	_scene.set_process(false)
	_press(action)
	var frames := 0
	while frames < 3 and not changed.call():
		await physics_frame
		frames += 1
	_expect(when + ": the change has come", changed.call(), true)
	_check_panel(when, in_hand)
	_scene.set_process(true)
	_press(action, false)
	# Four steps in all, as of `_tap`.
	for i: int in 4 - frames:
		await physics_frame
	_scene._process(0)


## Presses the key of an action, or its button, holds it for two steps and lets go of it for two.
func _tap(action: String) -> void:
	_press(action)
	await physics_frame
	await physics_frame
	_press(action, false)
	await physics_frame
	await physics_frame
	_scene._process(0)


func _press(action: String, pressed: bool = true) -> void:
	var event: InputEvent
	if _pad:
		var button := InputEventJoypadButton.new()
		button.button_index = PAD[action]
		button.device = 1
		event = button
	else:
		var key := InputEventKey.new()
		key.physical_keycode = KEYS[action]
		key.keycode = KEYS[action]
		event = key
	event.set("pressed", pressed)
	_send(event)


func _push(axis: JoyAxis, how_far: float) -> void:
	var event := InputEventJoypadMotion.new()
	event.device = 1
	event.axis = axis
	event.axis_value = how_far
	_send(event)
