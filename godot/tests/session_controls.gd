## Checks the controls of the client (docs/adr/0016-client-rendering-and-floating-origin.md, D8):
## which actions each mode has, that within one mode no control belongs to two of them, and the rules
## of a change of mode.
extends "res://tests/client_session.gd"

const Controls := preload("res://controls.gd")

## The demo with no `narrator.toml` beside it: a key that breaks then reaches no narrator (ADR 0016,
## M6).
const SETTING := "res://tests/fixtures/setting.toml"
## The actions of each mode, from the table of the decision.
const MODES: Dictionary[Controls.Mode, Array] = {
	Controls.Mode.FOOT: [
		"move_forward", "move_back", "move_left", "move_right",
		"look_up", "look_down", "look_left", "look_right",
		"jump", "drop", "throw", "take", "wait", "consult", "panel", "attack", "aim",
		"take_off", "use_item", "item_previous", "item_next", "use_anomaly", "save", "load",
	],
	Controls.Mode.FLIGHT: [
		"thrust_forward", "thrust_back", "strafe_left", "strafe_right",
		"turn_up", "turn_down", "turn_left", "turn_right",
		"ascend", "descend", "flight_assist", "panel", "fire", "next_target",
		"land", "roll_left", "roll_right", "save", "load",
	],
	Controls.Mode.PANEL: [
		"ui_up", "ui_down", "page_left", "page_right", "ui_accept", "ui_cancel", "panel",
	],
}
## The one control that two actions of one mode share: B drops, and throws while the player aims.
const SHARED: Array[String] = ["drop", "throw"]
const SHARED_CONTROL := "button 1"


func _initialize() -> void:
	var path: String = ProjectSettings.get_setting("application/run/main_scene")
	var main_scene: PackedScene = load(path)
	_scene = main_scene.instantiate()
	_scene.setting = SETTING
	root.add_child(_scene)
	await physics_frame
	_look_at_the_modes()
	_look_at_the_controls()
	await _change_the_mode_with_keys_held()
	await _change_the_mode_with_a_stick_held()
	await _press_two_at_once()
	if _failed:
		quit(1)
		return
	print("SESSION-OK")
	quit(0)


func _look_at_the_modes() -> void:
	var in_a_mode: Array[String] = []
	for mode: Controls.Mode in MODES:
		var want := MODES[mode].duplicate()
		want.sort()
		var got: Array = Controls.ACTIONS[mode].duplicate()
		got.sort()
		_expect("the actions of mode %d" % mode, got, want)
		in_a_mode.append_array(got)
	for action: StringName in InputMap.get_actions():
		if not action.begins_with("ui_"):
			_expect("a mode reads " + action, in_a_mode.has(str(action)), true)


## Every action has a key and a control on a pad, and each of them belongs to one action of a mode.
func _look_at_the_controls() -> void:
	for mode: Controls.Mode in MODES:
		var owners: Dictionary[String, String] = {}
		for action: String in MODES[mode]:
			var controls := InputMap.action_get_events(action).map(_control)
			_expect(action + " has a key", controls.any(func(control: String) -> bool: return control.begins_with("key")), true)
			_expect(action + " has a control on a pad", controls.any(func(control: String) -> bool: return not control.begins_with("key")), true)
			for control: String in controls:
				var other: String = owners.get(control, "")
				if other != "" and other != action and not (control == SHARED_CONTROL and SHARED.has(other) and SHARED.has(action)):
					_expect("in mode %d, the action of %s besides %s" % [mode, control, other], action, other)
				owners[control] = action


func _control(event: InputEvent) -> String:
	if event is InputEventKey:
		return "key %d" % (event.physical_keycode if event.physical_keycode != KEY_NONE else event.keycode)
	if event is InputEventJoypadMotion:
		var motion: InputEventJoypadMotion = event
		return "axis %d %d" % [motion.axis, signf(motion.axis_value)]
	if event is InputEventJoypadButton:
		return "button %d" % event.button_index
	return str(event)


## What is held when the panel closes counts only after it was let go of, and what was not held
## then counts at once.
func _change_the_mode_with_keys_held() -> void:
	var core := _scene.core
	await _tap(KEY_M)
	_key(KEY_W, true)
	_key(KEY_RIGHT, true)
	await _frames(5)
	_expect("the panel is open", _scene.travel.visible, true)
	await _tap(KEY_M)
	_expect("the panel is closed", _scene.travel.visible, false)
	var place := core.player_position()
	await _frames(20)
	_expect("W held since the panel closed does not walk", core.player_position(), place)
	_expect("the right arrow held since then does not turn the view", _scene.heading, 0.0)
	_key(KEY_D, true)
	await _frames(15)
	_expect("D pressed after that walks", _way(place).distance_to(Vector2(1, 0)) < 0.01, true)
	_key(KEY_D, false)
	_key(KEY_W, false)
	_key(KEY_RIGHT, false)
	await _frames(2)
	place = core.player_position()
	_key(KEY_W, true)
	await _frames(15)
	_key(KEY_W, false)
	_expect("W let go of and pressed again walks", _way(place).distance_to(Vector2(0, 1)) < 0.01, true)
	_key(KEY_RIGHT, true)
	await _frames(15)
	_key(KEY_RIGHT, false)
	_expect("and so does the right arrow turn", _scene.heading > 0.3, true)
	_scene.heading = 0.0


## The same with the left stick, and with the panel opened while the stick is held.
func _change_the_mode_with_a_stick_held() -> void:
	var core := _scene.core
	_stick(1.0)
	await _frames(5)
	await _tap_button(JOY_BUTTON_RIGHT_SHOULDER)
	_expect("the stick held as the panel opened does not move the mark", _marked(), 0)
	_stick(0.0)
	await _frames(2)
	_stick(1.0)
	await _frames(2)
	_expect("pushed again it does", _marked(), 1)
	await _tap_button(JOY_BUTTON_B)
	var place := core.player_position()
	await _frames(20)
	_expect("the stick held since the panel closed does not walk", core.player_position(), place)
	_stick(0.0)
	await _frames(2)
	_stick(1.0)
	await _frames(15)
	_stick(0.0)
	_expect("let go of and pushed again it walks", _way(place).distance_to(Vector2(0, -1)) < 0.01, true)
	await _frames(2)


func _press_two_at_once() -> void:
	var core := _scene.core
	_key(KEY_M, true)
	_key(KEY_E, true)
	_key(KEY_F5, true)
	await _frames(2)
	_key(KEY_M, false)
	_key(KEY_E, false)
	_key(KEY_F5, false)
	await _frames(2)
	_expect("the key that opens the panel opens it", _scene.travel.visible, true)
	_expect("and the take beside it takes nothing", len(core.carried()), 0)
	_expect("and the save beside it saves nothing", DirAccess.dir_exists_absolute("user://saves"), false)
	var time := core.time()
	_key(KEY_ESCAPE, true)
	_key(KEY_T, true)
	await _frames(2)
	_key(KEY_ESCAPE, false)
	_key(KEY_T, false)
	await _frames(2)
	_expect("Escape closes it", _scene.travel.visible, false)
	_expect("and the wait beside it passes no hour", core.time() - time, 4 * STEP)


func _marked() -> int:
	var marked := _scene.travel.list.get_selected_items()
	return marked[0] if not marked.is_empty() else -1


func _way(start: PackedFloat64Array) -> Vector2:
	var place: Vector3 = _scene.core.player_place(start)
	return Vector2(place.x, -place.z)


func _frames(count: int) -> void:
	for i: int in count:
		await physics_frame


func _key(code: Key, pressed: bool) -> void:
	var event := InputEventKey.new()
	event.physical_keycode = code
	event.keycode = code
	event.pressed = pressed
	_send(event)


func _tap(code: Key) -> void:
	_key(code, true)
	await _frames(2)
	_key(code, false)
	await _frames(2)


func _tap_button(button: JoyButton) -> void:
	for pressed: bool in [true, false]:
		var event := InputEventJoypadButton.new()
		event.button_index = button
		event.device = 1
		event.pressed = pressed
		_send(event)
		await _frames(2)


## The left stick, down.
func _stick(how_far: float) -> void:
	var event := InputEventJoypadMotion.new()
	event.device = 1
	event.axis = JOY_AXIS_LEFT_Y
	event.axis_value = how_far
	_send(event)
