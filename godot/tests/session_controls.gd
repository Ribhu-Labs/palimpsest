## Checks the controls of the client (docs/adr/0016-client-rendering-and-floating-origin.md, D8):
## which actions each mode has, that within one mode no control belongs to two of them, that an action
## of another mode does not count, the rules of a change of mode, and that the panel of the player's
## condition fits in the window. Its last frames show the two panels.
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
	Controls.Mode.RIDE: ["look_up", "look_down", "look_left", "look_right", "wait", "panel", "save", "load"],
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
	await _read_in_one_mode()
	await _read_while_aiming()
	await _change_the_mode_with_keys_held()
	await _change_the_mode_with_a_stick_held()
	await _press_right_after_the_change()
	await _press_two_at_once()
	await _show_the_panels()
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


## With a `Controls` of the session's own, so that it has the mode that the session gives it while
## the player is on foot: an action of another mode does not count, and what is held as a mode
## begins does not count yet.
func _read_in_one_mode() -> void:
	_scene.set_physics_process(false)
	var flight := Controls.new()
	flight.enter(Controls.Mode.FLIGHT)
	_press_in_flight(true)
	await physics_frame
	_expect("in flight B goes down", flight.just_pressed("descend"), true)
	_expect("and drops nothing", flight.just_pressed("drop"), false)
	_expect("and closes nothing", flight.just_pressed("ui_cancel"), false)
	_expect("W thrusts", flight.vector("strafe_left", "strafe_right", "thrust_back", "thrust_forward"), Vector2(0, 1))
	_expect("and does not walk", flight.vector("move_left", "move_right", "move_back", "move_forward"), Vector2.ZERO)
	_expect("the right arrow turns the ship", flight.axis("turn_left", "turn_right"), 1.0)
	_expect("and not the view", flight.axis("look_left", "look_right"), 0.0)
	for held: Array in [[Controls.Mode.FLIGHT, "descend"], [Controls.Mode.PANEL, "ui_cancel"]]:
		var mode: Controls.Mode = held[0]
		var action: String = held[1]
		var late := Controls.new()
		late.enter(mode)
		_expect("B held as its mode began does not count for " + action, late.just_pressed(action), false)
	_press_in_flight(false)
	await _frames(2)
	_scene.set_physics_process(true)


## While the player aims, what drops throws (ADR 0016, D8): the drop action reads as not pressed,
## and the throw action as pressed. Without aim the throw action reads as not pressed.
func _read_while_aiming() -> void:
	_scene.set_physics_process(false)
	var foot := Controls.new()
	for aimed: bool in [false, true]:
		for code: Key in [KEY_Q, KEY_G]:
			_key(KEY_R, aimed)
			await _frames(2)
			foot.enter(Controls.Mode.FOOT)
			_key(code, true)
			await physics_frame
			var throws := aimed
			var drops := not aimed and code == KEY_Q
			_expect("aiming %s, key %d throws" % [aimed, code], foot.just_pressed("throw"), throws)
			_expect("aiming %s, key %d drops" % [aimed, code], foot.just_pressed("drop"), drops)
			_key(code, false)
			_key(KEY_R, false)
			await _frames(2)
	# Aim held since the mode began does not count yet, so B drops.
	_key(KEY_R, true)
	await _frames(2)
	var late := Controls.new()
	late.enter(Controls.Mode.PANEL)
	late.enter(Controls.Mode.FOOT)
	_key(KEY_Q, true)
	await physics_frame
	_expect("aim held as the mode began does not aim", [late.aiming(), late.just_pressed("drop"), late.just_pressed("throw")], [false, true, false])
	_key(KEY_Q, false)
	_key(KEY_R, false)
	await _frames(2)
	_scene.set_physics_process(true)


func _press_in_flight(pressed: bool) -> void:
	_key(KEY_W, pressed)
	_key(KEY_RIGHT, pressed)
	var button := InputEventJoypadButton.new()
	button.button_index = JOY_BUTTON_B
	button.device = 1
	button.pressed = pressed
	_send(button)


## A key first pressed right after the change was not held at it, so it counts at once.
func _press_right_after_the_change() -> void:
	var core := _scene.core
	_key(KEY_M, true)
	await _frames(2)
	_key(KEY_M, false)
	_key(KEY_DOWN, true)
	await _frames(2)
	_key(KEY_DOWN, false)
	_expect("an arrow pressed right after the panel opened moves the mark", _marked(), 1)
	await _frames(2)
	_key(KEY_M, true)
	await _frames(2)
	_key(KEY_M, false)
	var place := core.player_position()
	_key(KEY_W, true)
	await _frames(15)
	_key(KEY_W, false)
	_expect("W pressed right after it closed walks", _way(place).y > 0.5, true)
	await _frames(2)


## What is held when the panel closes counts only after it was let go of, and what was not held
## then counts at once.
func _change_the_mode_with_keys_held() -> void:
	var core := _scene.core
	await _tap(KEY_M)
	_key(KEY_W, true)
	_key(KEY_RIGHT, true)
	await _frames(5)
	_expect("the panel is open", _scene.panel.visible, true)
	await _tap(KEY_M)
	_expect("the panel is closed", _scene.panel.visible, false)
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
	_expect("the key that opens the panel opens it", _scene.panel.visible, true)
	_expect("and the take beside it takes nothing", len(core.carried()), 0)
	_expect("and the save beside it saves nothing", DirAccess.dir_exists_absolute("user://saves"), false)
	var time := core.time()
	_key(KEY_ESCAPE, true)
	_key(KEY_T, true)
	await _frames(2)
	_key(KEY_ESCAPE, false)
	_key(KEY_T, false)
	await _frames(2)
	_expect("Escape closes it", _scene.panel.visible, false)
	_expect("and the wait beside it passes no hour", core.time() - time, 4 * STEP)


## A readout is a small panel in the lower right (ADR 0016, D8): that of the player's condition.
func _show_the_panels() -> void:
	await _tap(KEY_M)
	for i: int in 5:
		await process_frame
	var window := _window()
	var readout: PanelContainer = _scene.get_node("Features/Vitals/Panel")
	_expect("the readout panel shows", readout.is_visible_in_tree(), true)
	# A headless window is 64 by 64, so the places are worked out from the sizes.
	_expect("the readout panel is anchored in the lower right", readout.get_global_rect().end, root.get_visible_rect().end - Vector2(24, 24))
	var lower := Rect2(window.end - readout.size - Vector2(24, 24), readout.size)
	var panel := _scene.panel
	var upper := Rect2(window.size.x + panel.offset_left, panel.offset_top, panel.size.x, panel.size.y)
	var overlay := _scene.overlay.get_global_rect()
	_expect("the panel is in the window", window.encloses(upper), true)
	_expect("the readout panel is in the window", window.encloses(lower), true)
	_expect("the readout panel is below the panel", upper.intersects(lower), false)
	_expect("the readout panel is beside the overlay", overlay.intersects(lower), false)
	print("panel %s, readout panel %s, overlay %s" % [upper, lower, overlay])


func _marked() -> int:
	var marked := _scene.panel.page().get_selected_items()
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
