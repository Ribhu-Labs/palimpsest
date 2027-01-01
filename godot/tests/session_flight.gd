## Flying the ship (ADR 0016, D12): the flying column of the control table by key and by pad, the
## panel of the flight, the camera, and a save and a load aboard. It extends the session of the space
## view for what that one checks of the ship, the globe and the discs. No narrator.toml is beside the
## setting, so that a key of consulting that breaks reaches no narrator (ADR 0016, M6).
extends "res://tests/session_space.gd"

const FLIGHT_SETTING := "res://tests/fixtures/flight/setting.toml"
## The key and the control on a pad of each action of flight, from the table of D8. A stick is its
## axis and how far it is pushed.
const CONTROLS: Dictionary[String, Array] = {
	"thrust_forward": [KEY_W, [JOY_AXIS_LEFT_Y, -1.0]],
	"thrust_back": [KEY_S, [JOY_AXIS_LEFT_Y, 1.0]],
	"strafe_left": [KEY_A, [JOY_AXIS_LEFT_X, -1.0]],
	"strafe_right": [KEY_D, [JOY_AXIS_LEFT_X, 1.0]],
	"ascend": [KEY_SPACE, JOY_BUTTON_A],
	"descend": [KEY_C, JOY_BUTTON_B],
	"turn_up": [KEY_UP, [JOY_AXIS_RIGHT_Y, -1.0]],
	"turn_down": [KEY_DOWN, [JOY_AXIS_RIGHT_Y, 1.0]],
	"turn_left": [KEY_LEFT, [JOY_AXIS_RIGHT_X, -1.0]],
	"turn_right": [KEY_RIGHT, [JOY_AXIS_RIGHT_X, 1.0]],
	"roll_left": [KEY_Q, JOY_BUTTON_DPAD_LEFT],
	"roll_right": [KEY_E, JOY_BUTTON_DPAD_RIGHT],
	"flight_assist": [KEY_X, JOY_BUTTON_X],
}
## The way that each action of thrust moves the ship, along its right, forward and up.
const THRUSTS: Dictionary[String, Vector3] = {
	"thrust_forward": Vector3(0, 1, 0), "thrust_back": Vector3(0, -1, 0),
	"strafe_left": Vector3(-1, 0, 0), "strafe_right": Vector3(1, 0, 0),
	"ascend": Vector3(0, 0, 1), "descend": Vector3(0, 0, -1),
}
## What each action of turning does: whether it lifts the nose, rolls the top to the right and
## turns the nose to the right.
const TURNS: Dictionary[String, Vector3] = {
	"turn_up": Vector3(1, 0, 0), "turn_down": Vector3(-1, 0, 0),
	"turn_left": Vector3(0, 0, -1), "turn_right": Vector3(0, 0, 1),
	"roll_left": Vector3(0, -1, 0), "roll_right": Vector3(0, 1, 0),
}
## Where the ship stood before the first take-off.
var _berth: PackedFloat64Array


func _initialize() -> void:
	if DirAccess.dir_exists_absolute("user://saves"):
		print("user://saves is there, so this session does not run")
		quit(1)
		return
	var main_scene: PackedScene = load("res://main.tscn")
	_scene = main_scene.instantiate()
	_scene.setting = ProjectSettings.globalize_path(FLIGHT_SETTING)
	_scene.save_file = "user://saves/flight.jsonl"
	root.add_child(_scene)
	if not _scene.is_node_ready():
		await _scene.ready
	var ship: Dictionary = _scene.core.ship()
	_berth = ship["position"]
	await physics_frame
	await _send_nothing_on_foot()
	await _fly_by_each_control()
	await _turn_assistance_off_and_on()
	await _show_the_numbers_of_the_core()
	await _turn_the_camera_with_the_ship()
	await _rest_while_the_panel_is_open()
	await _play_no_key_of_foot_aboard()
	await _save_and_load_aboard()
	await _turn_the_camera_at_a_star()
	await _land_and_walk()
	await _take_off_with_a_key_held()
	if _failed:
		quit(1)
		return
	print("SESSION-OK")
	quit(0)


## No key of flight changes what the core holds as flight input while the player is on foot. The
## session gives an input of its own, uses every control of flight, takes off with the scene's frames
## stopped, and the first step still flies by that input.
func _send_nothing_on_foot() -> void:
	var core := _scene.core
	_expect("on foot: no panel of the flight", _panel_shows(), false)
	core.set_flight_input(Vector3(0, 0, 1), Vector3.ZERO, false)
	for action: String in CONTROLS:
		for column: int in 2:
			_control(action, column, true)
			await _frames(3)
			_control(action, column, false)
			await _frames(2)
	await _frames(60)
	# Two things lie beside the ship, one to carry and one to leave.
	_expect("to the ship", core.teleport(SLIP, _berth), "ok")
	await _frames(2)
	await _tap(KEY_E)
	_expect("one thing is carried", len(core.carried()), 1)
	_scene.set_physics_process(false)
	_expect("the take-off", core.take_off(), "ok")
	var flight := _readout_of_core()
	_expect("the assistance is still as the session set it", flight["assistance"], false)
	_expect("a step", core.step(), "ok")
	var velocity := _velocity()
	_expect("the ship flies up, by the thrust of the session", velocity.z > 0.01, true)
	_expect("and by no other", Vector2(velocity.x, velocity.y).length() < 1e-3, true)
	_scene.set_physics_process(true)
	await _frames(2)
	await _tap(KEY_X)
	_expect("assistance is on again", _readout_of_core()["assistance"], true)
	await _rest()


## Each action of flight, by its key and by its control on a pad. With assistance on the
## ship comes to rest when the input stops.
func _fly_by_each_control() -> void:
	var view := Vector2(_scene.heading, _scene.pitch)
	for column: int in 2:
		var by := "by its key" if column == 0 else "on the pad"
		for action: String in THRUSTS:
			_control(action, column, true)
			await _frames(30)
			var velocity := _velocity()
			var way := THRUSTS[action]
			_expect("%s %s moves the ship that way" % [action, by], velocity.dot(way) > 1.0, true)
			_expect("%s %s moves it no other way" % [action, by], (velocity - way * velocity.dot(way)).length() < 0.1, true)
			_control(action, column, false)
			await _rest()
			_expect("%s %s let go of: the ship is at rest" % [action, by], _velocity().length() < 0.01, true)
		for action: String in TURNS:
			var from := _axes_of_ship()
			_control(action, column, true)
			await _frames(30)
			_expect("%s %s turns no view aboard" % [action, by], Vector2(_scene.heading, _scene.pitch), view)
			_control(action, column, false)
			await _frames(2)
			var to := _axes_of_ship()
			var turned := Vector3(to.y.dot(from.z), to.z.dot(from.x), to.y.dot(from.x))
			_expect("%s %s turns the ship that way and no other: %s" % [action, by, turned], (turned - TURNS[action] * turned.dot(TURNS[action])).length() < 0.01 and turned.dot(TURNS[action]) > 0.3, true)
			await _frames(10)
			_expect("%s %s let go of: the ship turns no more" % [action, by], _axes_of_ship().is_equal_approx(to), true)


## One press is one change, also one that is held, and without assistance the ship falls.
func _turn_assistance_off_and_on() -> void:
	for column: int in 2:
		var by := "by its key" if column == 0 else "on the pad"
		for want: bool in [false, true]:
			_control("flight_assist", column, true)
			await _frames(10)
			_expect("assistance %s, held: on" % by, _readout_of_core()["assistance"], want)
			_control("flight_assist", column, false)
			await _frames(30)
			_expect("assistance %s, let go of: on" % by, _readout_of_core()["assistance"], want)
			_expect("the ship falls just when assistance is off", _velocity().length() > 0.1, not want)
		await _rest()


func _show_the_numbers_of_the_core() -> void:
	await _see_the_panel("at rest")
	await _tap(KEY_X)
	_control("thrust_forward", 0, true)
	await _frames(45)
	await _see_the_panel("flying without assistance")
	_control("thrust_forward", 0, false)
	await _tap(KEY_X)
	await _rest()
	# A headless window is 64 by 64, so the places are worked out from the sizes, as in
	# `session_controls.gd`.
	var window := _window()
	var flight: PanelContainer = _scene.get_node_or_null("Features/Flight/Panel")
	if flight == null:
		_expect("there is a panel of the flight", false, true)
		return
	var condition: PanelContainer = _scene.get_node("Features/Vitals/Panel")
	var offset := root.get_visible_rect().end - flight.get_global_rect().end
	var at := Rect2(window.end - offset - flight.size, flight.size)
	var below := Rect2(window.end - condition.size - Vector2(24, 24), condition.size)
	_expect("the panel of the flight is in the window", window.encloses(at), true)
	_expect("it is beside that of the condition", [at.intersects(below), at.end.y == below.end.y], [false, true])
	_expect("and left of the paged panel", at.end.x <= window.size.x + _scene.panel.offset_left, true)
	_expect("and clear of the overlay", _scene.overlay.get_global_rect().intersects(at), false)
	print("flight panel %s, condition panel %s, overlay %s" % [at, below, _scene.overlay.get_global_rect()])


func _see_the_panel(when: String) -> void:
	_scene.set_physics_process(false)
	await process_frame
	await process_frame
	var core := _scene.core
	var flight: Dictionary = core.flight(_scene.origin)
	var velocity: Vector3 = flight["velocity"]
	var height: float = flight["height"]
	var want := "SPEED   %.1f m/s\nHEIGHT  %.0f m\nBODY    %s\nASSIST  %s" % [velocity.length(), height, flight["body"], "on" if flight["assistance"] else "off"]
	_expect(when + ": the panel of the flight shows", _panel_shows(), true)
	var panel := _scene.get_node_or_null("Features/Flight/Panel")
	var text: Label = panel.get_child(0) if panel != null else null
	_expect(when + ": the numbers of the panel", text.text if text != null else "", want)
	_scene.set_physics_process(true)


## In flight, with the space view around: the camera turns with the ship, and the ship, the globe and
## the discs are where D11 puts them.
func _turn_the_camera_with_the_ship() -> void:
	var before := _scene.camera.global_basis
	for actions: Array in [["turn_right", "thrust_forward"], ["turn_up"], ["roll_left"]]:
		for action: String in actions:
			_control(action, 0, true)
		await _frames(40)
		for action: String in actions:
			_control(action, 0, false)
		await _frames(2)
	_control("thrust_forward", 0, true)
	await _frames(20)
	_expect("the ship flies the way of its nose", _velocity().y > 0.5, true)
	_scene.set_physics_process(false)
	await process_frame
	await process_frame
	var when := "turned in flight"
	_expect(when + ": the camera has turned", _scene.camera.global_basis.is_equal_approx(before), false)
	_see_along_the_ship(when)
	_see_the_camera(when)
	var ship: Node3D = _scene.nodes.get(SHIP)
	_expect(when + ": the ship is at or near the origin of the view", ship.global_position.length() < 100.0, true)
	_see_the_globe(when, RADIUS, _axes(_scene.origin))
	_see_the_discs(when, ["star", "moon"])
	_control("thrust_forward", 0, false)
	_scene.set_physics_process(true)
	await _rest()


## An open panel gives the ship no thrust and no turn, and leaves the assistance as it is. What is
## held as it closes counts only after it was let go of.
func _rest_while_the_panel_is_open() -> void:
	_control("thrust_forward", 0, true)
	_control("turn_right", 0, true)
	await _frames(30)
	await _tap(KEY_M)
	_expect("the panel is open", _scene.panel.visible, true)
	await _frames(2)
	var axes := _axes_of_ship()
	await _frames(60)
	await _rest()
	_expect("panel open, keys held: the ship comes to rest", _velocity().length() < 0.01, true)
	_expect("panel open, keys held: the ship turns no more", _axes_of_ship().is_equal_approx(axes), true)
	await _tap(KEY_M)
	await _frames(30)
	_expect("keys held since the panel closed do not fly", [_velocity().length() < 0.01, _axes_of_ship().is_equal_approx(axes)], [true, true])
	_control("thrust_forward", 0, false)
	_control("turn_right", 0, false)
	await _frames(2)
	_control("thrust_forward", 0, true)
	await _frames(30)
	_expect("let go of and pressed again they do", _velocity().y > 1.0, true)
	_control("thrust_forward", 0, false)
	await _rest()
	await _tap(KEY_X)
	await _tap(KEY_M)
	await _frames(10)
	_expect("panel open: assistance is off as before", _readout_of_core()["assistance"], false)
	await _tap(KEY_M)
	await _tap(KEY_X)
	await _rest()


## The keys of taking, dropping and consulting, with the ship put where each would reach: beside the
## thing on the ground, with one carried, within 60 m of the market's site. A command would be
## refused, and the line `Refused` would say so.
func _play_no_key_of_foot_aboard() -> void:
	var core := _scene.core
	for control: Array in [["take", KEY_E, JOY_BUTTON_X], ["drop", KEY_Q, JOY_BUTTON_B], ["consult", KEY_N, JOY_BUTTON_LEFT_SHOULDER]]:
		var action: String = control[0]
		var key: Key = control[1]
		var button: JoyButton = control[2]
		for on_pad: bool in [false, true]:
			await physics_frame
			for pressed: bool in [true, false]:
				_expect("the ship is put down", core.teleport(SLIP, _berth), "ok")
				if on_pad:
					_button(button, pressed)
				else:
					_key(key, pressed)
				for i: int in 3:
					await physics_frame
					_expect("the ship is put down again", core.teleport(SLIP, _berth), "ok")
			var when := "%s aboard, %s" % [action, "on the pad" if on_pad else "by its key"]
			_expect(when + ": no command was sent", _readout("Refused"), "")
			_expect(when + ": what is carried", len(core.carried()), 1)
			_expect(when + ": no news was asked", core.news(), {})
	_expect("there was something to take", len(core.in_reach(_berth)), 1)
	_expect("there was a market to ask", len(core.markets_near(60.0)), 1)
	# X on the pad, which takes on foot, is the assistance aboard.
	_expect("the pad's take turned the assistance off", _readout_of_core()["assistance"], false)
	await _tap(KEY_X)
	_expect("up again", core.teleport(SLIP, _toward(_berth, 1.1 * RADIUS)), "ok")
	await _frames(2)


## F5 and F9 aboard: the ship is where it was saved, at rest, level, with assistance on.
func _save_and_load_aboard() -> void:
	_control("turn_up", 0, true)
	_control("thrust_forward", 0, true)
	await _frames(40)
	_control("turn_up", 0, false)
	await _frames(40)
	_control("thrust_forward", 0, false)
	await _tap(KEY_X)
	await physics_frame
	_key(KEY_F5, true)
	await physics_frame
	# The press counts in the frame that begins here, and before its step.
	var saved := _scene.core
	var place := saved.player_position()
	_expect("the ship flew as it was saved", _velocity().length() > 1.0, true)
	await _frames(30)
	_key(KEY_F5, false)
	_expect("the reason goes with a save that is done", _readout("Refused"), "")
	_expect("and the ship flew on", _scene.core.player_position() != place, true)
	await physics_frame
	_key(KEY_F9, true)
	await _frames(2)
	_key(KEY_F9, false)
	await _frames(30)
	var core := _scene.core
	_expect("the load gives a game", core != saved, true)
	_expect("loaded: aboard", core.aboard(), true)
	# Assistance carries the weight to within rounding.
	_expect("loaded: the ship is where it was saved", _way(place, core.player_position()).length() < 1e-3, true)
	_expect("loaded: at rest", _velocity().length() < 1e-3, true)
	_expect("loaded: assistance is on", _readout_of_core()["assistance"], true)
	var ship: Node3D = _scene.nodes.get(SHIP)
	_expect("loaded: level", ship != null and ship.global_basis.y.distance_to(Vector3.UP) < 1e-3, true)
	_expect("loaded: the panel of the flight shows", _panel_shows(), true)


## At a body without regions the axes of the view turn as the ship moves.
func _turn_the_camera_at_a_star() -> void:
	var core := _scene.core
	_expect("to the star", core.teleport(EMBER, PackedFloat64Array([45_000.0, 3_000.0, 2_000.0])), "ok")
	await _frames(2)
	_control("turn_right", 0, true)
	_control("ascend", 0, true)
	await _frames(40)
	_control("turn_right", 0, false)
	await _frames(40)
	_scene.set_physics_process(false)
	await process_frame
	await process_frame
	_see_along_the_ship("at a star")
	_see_the_camera("at a star")
	_control("ascend", 0, false)
	_scene.set_physics_process(true)
	await _rest()


## After a landing there is no panel of the flight, and the keys look and walk again.
func _land_and_walk() -> void:
	var core := _scene.core
	_expect("back over the berth", core.teleport(SLIP, _toward(_berth, 1.1 * RADIUS)), "ok")
	_expect("the landing", core.land(BERTH), "ok")
	await _frames(2)
	await process_frame
	_expect("landed: no panel of the flight", _panel_shows(), false)
	var heading := _scene.heading
	_control("turn_right", 0, true)
	await _frames(15)
	_control("turn_right", 0, false)
	_expect("landed: the right arrow turns the view", _scene.heading - heading > 0.3, true)
	var camera := _scene.camera
	_expect("landed: the camera looks along the heading", camera.rotation.distance_to(Vector3(_scene.pitch, -_scene.heading, 0)) < CLOSE, true)
	var place := core.player_position()
	_control("thrust_forward", 0, true)
	await _frames(15)
	_control("thrust_forward", 0, false)
	_expect("landed: W walks", core.player_position() != place, true)


## A key held at the take-off counts aboard only after it was let go of.
func _take_off_with_a_key_held() -> void:
	var core := _scene.core
	var ship: Dictionary = core.ship()
	var at: PackedFloat64Array = ship["position"]
	await physics_frame
	_control("thrust_forward", 0, true)
	await _frames(2)
	_expect("to the ship once more", core.teleport(SLIP, at), "ok")
	_expect("off once more", core.take_off(), "ok")
	await _frames(30)
	_expect("W held since the take-off does not thrust", _velocity().length() < 0.01, true)
	_control("thrust_forward", 0, false)
	await _frames(2)
	_control("thrust_forward", 0, true)
	await _frames(30)
	_expect("pressed again it does", _velocity().y > 1.0, true)
	_control("thrust_forward", 0, false)


## Presses or lets go of the key (`column` 0) or the control on a pad (`column` 1) of an action.
func _control(action: String, column: int, pressed: bool) -> void:
	var control: Variant = CONTROLS[action][column]
	if column == 0:
		var key: Key = control
		_key(key, pressed)
	elif control is Array:
		var event := InputEventJoypadMotion.new()
		event.device = 1
		event.axis = control[0]
		var how_far: float = control[1]
		event.axis_value = how_far if pressed else 0.0
		_send(event)
	else:
		var button: JoyButton = control
		_button(button, pressed)


func _key(code: Key, pressed: bool) -> void:
	var event := InputEventKey.new()
	event.physical_keycode = code
	event.keycode = code
	event.pressed = pressed
	_send(event)


func _button(button: JoyButton, pressed: bool) -> void:
	var event := InputEventJoypadButton.new()
	event.button_index = button
	event.device = 1
	event.pressed = pressed
	_send(event)


func _tap(code: Key) -> void:
	await physics_frame
	_key(code, true)
	await _frames(2)
	_key(code, false)
	await _frames(2)


func _frames(count: int) -> void:
	for i: int in count:
		await physics_frame


## Until a ship with assistance is at rest, and at most 5 seconds of frames.
func _rest() -> void:
	for i: int in 300:
		await physics_frame
		if _velocity().length() < 0.01:
			return


func _readout_of_core() -> Dictionary:
	var core := _scene.core
	var flight: Dictionary = core.flight(core.player_position())
	return flight


## The ship's axes right, forward and up, along those of the view. The piece of a ship has its
## front at +Z and its left at +X.
func _axes_of_ship() -> Basis:
	var attitude: Quaternion = _readout_of_core()["attitude"]
	var piece := Basis(attitude)
	return Basis(-piece.x, piece.z, piece.y)


## The velocity of the ship along its own right, forward and up.
func _velocity() -> Vector3:
	var velocity: Vector3 = _readout_of_core()["velocity"]
	return _axes_of_ship().transposed() * velocity


func _panel_shows() -> bool:
	var panel: PanelContainer = _scene.get_node_or_null("Features/Flight/Panel")
	return panel != null and panel.is_visible_in_tree()


## The camera looks along the nose of the ship, with the top of the ship up.
func _see_along_the_ship(when: String) -> void:
	var ship: Node3D = _scene.nodes.get(SHIP)
	var camera := _scene.camera.global_basis
	_expect(when + ": the camera looks along the ship", ship != null and (-camera.z).distance_to(ship.global_basis.z) < 1e-3, true)
	_expect(when + ": the top of the camera is that of the ship", ship != null and camera.y.distance_to(ship.global_basis.y) < 1e-3, true)
