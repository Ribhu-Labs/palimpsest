## Plays the player in the main scene, with the events of a pad and then with those of the keys, and
## checks what the core then says and what the scene shows. It counts physics frames, not pictures:
## there can be more than one of them before a picture. The teleports and the places where it turns
## the view itself only bring the player to where a check starts.
extends "res://tests/client_session.gd"

## The demo with no `narrator.toml` beside it: a key or a panel that breaks then reaches no narrator
## (ADR 0016, M6).
const SETTING := "res://tests/fixtures/setting.toml"
const PLANET := "auth:/corrowan/dassery/tannerow"
## Every action of the client, with its key by where it lies on the keyboard.
const KEYS: Dictionary[String, Key] = {
	"move_forward": KEY_W, "move_left": KEY_A, "move_back": KEY_S, "move_right": KEY_D,
	"look_left": KEY_LEFT, "look_right": KEY_RIGHT, "look_up": KEY_UP, "look_down": KEY_DOWN,
	"jump": KEY_SPACE, "take": KEY_E, "drop": KEY_Q, "wait": KEY_T,
	"panel": KEY_M, "consult": KEY_N, "use_anomaly": KEY_U, "save": KEY_F5, "load": KEY_F9,
	"throw": KEY_G, "attack": KEY_F, "aim": KEY_R, "take_off": KEY_B, "use_item": KEY_V,
	"item_previous": KEY_Z, "item_next": KEY_X,
	"thrust_forward": KEY_W, "thrust_back": KEY_S, "strafe_left": KEY_A, "strafe_right": KEY_D,
	"turn_left": KEY_LEFT, "turn_right": KEY_RIGHT, "turn_up": KEY_UP, "turn_down": KEY_DOWN,
	"ascend": KEY_SPACE, "descend": KEY_C, "flight_assist": KEY_X, "fire": KEY_F,
	"next_target": KEY_R, "land": KEY_B, "roll_left": KEY_Q, "roll_right": KEY_E,
	"page_left": KEY_LEFT, "page_right": KEY_RIGHT,
}
## Every action again, with its control on a pad: a button, or an axis and which end of it.
const PAD: Dictionary[String, Array] = {
	"move_forward": ["axis", JOY_AXIS_LEFT_Y, -1.0], "move_back": ["axis", JOY_AXIS_LEFT_Y, 1.0],
	"move_left": ["axis", JOY_AXIS_LEFT_X, -1.0], "move_right": ["axis", JOY_AXIS_LEFT_X, 1.0],
	"look_up": ["axis", JOY_AXIS_RIGHT_Y, -1.0], "look_down": ["axis", JOY_AXIS_RIGHT_Y, 1.0],
	"look_left": ["axis", JOY_AXIS_RIGHT_X, -1.0], "look_right": ["axis", JOY_AXIS_RIGHT_X, 1.0],
	"jump": ["button", JOY_BUTTON_A], "drop": ["button", JOY_BUTTON_B],
	"take": ["button", JOY_BUTTON_X], "wait": ["button", JOY_BUTTON_Y],
	"load": ["button", JOY_BUTTON_BACK], "save": ["button", JOY_BUTTON_START],
	"panel": ["button", JOY_BUTTON_RIGHT_SHOULDER], "consult": ["button", JOY_BUTTON_LEFT_SHOULDER],
	"use_anomaly": ["button", JOY_BUTTON_RIGHT_STICK],
	"throw": ["button", JOY_BUTTON_B],
	"attack": ["axis", JOY_AXIS_TRIGGER_RIGHT, 1.0], "aim": ["axis", JOY_AXIS_TRIGGER_LEFT, 1.0],
	"take_off": ["button", JOY_BUTTON_DPAD_UP], "use_item": ["button", JOY_BUTTON_DPAD_DOWN],
	"item_previous": ["button", JOY_BUTTON_DPAD_LEFT], "item_next": ["button", JOY_BUTTON_DPAD_RIGHT],
	"thrust_forward": ["axis", JOY_AXIS_LEFT_Y, -1.0], "thrust_back": ["axis", JOY_AXIS_LEFT_Y, 1.0],
	"strafe_left": ["axis", JOY_AXIS_LEFT_X, -1.0], "strafe_right": ["axis", JOY_AXIS_LEFT_X, 1.0],
	"turn_up": ["axis", JOY_AXIS_RIGHT_Y, -1.0], "turn_down": ["axis", JOY_AXIS_RIGHT_Y, 1.0],
	"turn_left": ["axis", JOY_AXIS_RIGHT_X, -1.0], "turn_right": ["axis", JOY_AXIS_RIGHT_X, 1.0],
	"ascend": ["button", JOY_BUTTON_A], "descend": ["button", JOY_BUTTON_B],
	"flight_assist": ["button", JOY_BUTTON_X], "fire": ["axis", JOY_AXIS_TRIGGER_RIGHT, 1.0],
	"next_target": ["axis", JOY_AXIS_TRIGGER_LEFT, 1.0], "land": ["button", JOY_BUTTON_DPAD_UP],
	"roll_left": ["button", JOY_BUTTON_DPAD_LEFT], "roll_right": ["button", JOY_BUTTON_DPAD_RIGHT],
	"page_left": ["button", JOY_BUTTON_DPAD_LEFT], "page_right": ["button", JOY_BUTTON_DPAD_RIGHT],
}
## The events of Godot's two actions that the travel panel reads. `README.md`, "Open the client", names
## these keys and buttons, so a change here is a change there.
const PANEL: Dictionary[String, Array] = {
	"ui_accept": [["keycode", KEY_ENTER, -1], ["keycode", KEY_KP_ENTER, -1], ["keycode", KEY_SPACE, -1], ["button", JOY_BUTTON_A, -1]],
	"ui_cancel": [["keycode", KEY_ESCAPE, -1], ["button", JOY_BUTTON_B, -1]],
}
const LINES: Array[String] = [
	"NO GAME", "TIME", "BODY", "GRAVITY", "POSITION", "CARRIED", "IN REACH", "MARKET", "NEWS",
	"ANOMALY", "STEP", "REFUSED", "SAVED", "LOADED", "NEAR", "GROUND", "SKY", "PIECES", "NARRATOR",
]
## One game hour, in time units.
const HOUR := 3600 * 60
## How far the player walks in a step, in metres: 4 metres a second.
const STRIDE := 4.0 / 60

var _core: Core
## Whether the session plays with a pad now, and not with the keys.
var _pad := false


func _initialize() -> void:
	_keys = KEYS
	await _start()
	_look_at_the_controls()
	_pad = true
	await _play()
	await _push_a_stick_halfway()
	await _lose_the_focus()
	_pad = false
	_scene.start(_new_game())
	_core = _scene.core
	await _play()
	await _walk_over_an_edge()
	await _stop()
	if _failed:
		quit(1)
		return
	print("SESSION-OK")
	quit(0)


func _play() -> void:
	await _stand()
	await _walk()
	await _turn_the_view()
	await _jump()
	await _take_and_drop()
	await _refuse_and_wait()


func _start() -> void:
	var path: String = ProjectSettings.get_setting("application/run/main_scene")
	var main_scene: PackedScene = load(path)
	_scene = main_scene.instantiate()
	_scene.setting = SETTING
	root.add_child(_scene)
	# From here on the session is always where a physics frame begins, before the scene's part.
	await physics_frame
	_core = _scene.core
	_expect("no narrator.toml is beside the setting", FileAccess.file_exists(ProjectSettings.globalize_path(_scene.setting).get_base_dir().path_join("narrator.toml")), false)
	_expect("the time before the first step", _core.time(), 0)
	var lines: Array[String] = []
	for line: Label in _scene.overlay.find_children("*", "Label", true, false):
		lines.append(line.text.left(10).strip_edges())
	_expect("the lines of the overlay, in their order", lines, LINES)


## Each action of the client has one key, and after it one control on a pad, both from any device, and
## the two of the panel have the events of `PANEL`. A pad plays only while the window has the focus.
func _look_at_the_controls() -> void:
	var actions: Array[String] = []
	for action: StringName in InputMap.get_actions():
		if not action.begins_with("ui_"):
			actions.append(str(action))
			var events := InputMap.action_get_events(action).map(_control)
			_expect("the events of " + action, events, [["key", KEYS.get(action), -1], PAD.get(action, []) + [-1]])
			_expect("the dead zone of " + action, is_equal_approx(InputMap.action_get_deadzone(action), 0.2), true)
	actions.sort()
	var wanted := KEYS.keys()
	wanted.sort()
	_expect("the actions", actions, wanted)
	for action: String in PANEL:
		_expect("the events of " + action, InputMap.action_get_events(action).map(_control), PANEL[action])
	_expect("a pad is not heard without the focus", Input.ignore_joypad_on_unfocused_application, true)


## What an event is of, in the form of `PAD`, and its device.
func _control(event: InputEvent) -> Array:
	if event is InputEventKey:
		return ["key", event.physical_keycode, event.device] if event.physical_keycode != KEY_NONE else ["keycode", event.keycode, event.device]
	if event is InputEventJoypadMotion:
		return ["axis", event.axis, event.axis_value, event.device]
	if event is InputEventJoypadButton:
		return ["button", event.button_index, event.device]
	return [event]


func _stand() -> void:
	var start := _core.player_position()
	await _steps(30)
	_expect("the player who pressed no key is at the start", _core.player_position(), start)
	_look("after standing")
	# Only the turn of the view goes by the time that Godot gives with a frame.
	var before := _core.time()
	_press("look_right")
	_scene._physics_process(1.0)
	_press("look_right", false)
	_expect("the units of a frame of a second", _core.time() - before, STEP)
	_expect_view("a quarter turn in a frame of a second", Vector3(1, 0, 0))
	_scene.heading = 0.0


func _walk() -> void:
	_expect_way("a walk", await _hold("move_forward", 60), Vector2(0, 4))
	_expect("the player who walked is on the ground", absf(_height()) < 0.002, true)
	_look("after a walk")
	_expect_way("a walk to the right", await _hold("move_right", 15), Vector2(1, 0))
	_expect_way("a walk to the left", await _hold("move_left", 30), Vector2(-2, 0))
	_expect_way("a walk back", await _hold("move_back", 45), Vector2(0, -3))
	_press("move_right")
	_expect_way("a walk between two ways", await _hold("move_forward", 15), Vector2(1, 1).normalized())
	_press("move_right", false)


func _turn_the_view() -> void:
	await _hold("look_right", 60)
	_look("after a quarter turn to the right")
	_expect_view("a quarter turn to the right", Vector3(1, 0, 0))
	_expect_way("a walk after a quarter turn", await _hold("move_forward", 60), Vector2(4, 0))
	await _hold("look_left", 90)
	_expect_view("more than that to the left", Vector3(-1, 0, -1).normalized())
	_expect_way("a walk to the north-west", await _hold("move_forward", 15), Vector2(-1, 1).normalized())
	await _hold("look_right", 30)
	_expect_view("back to the north", Vector3(0, 0, -1))

	await _hold("look_up", 20)
	_expect_view("30 degrees up", Vector3(0, 0.5, -cos(PI / 6)))
	await _hold("look_up", 100)
	_expect_view("straight up, and no farther", Vector3(0, 1, 0))
	_expect_way("a walk that looks straight up", await _hold("move_forward", 15), Vector2(0, 1))
	await _hold("look_down", 80)
	_expect_view("30 degrees down", Vector3(0, -0.5, -cos(PI / 6)))
	await _hold("look_down", 100)
	_expect_view("straight down, and no farther", Vector3(0, -1, 0))
	await _hold("look_up", 60)
	_expect_view("straight on again", Vector3(0, 0, -1))


## With Space held all the time, for longer than the jump takes.
func _jump() -> void:
	var heights: Array[float] = []
	var before := _core.time()
	_press("jump")
	for i: int in 120:
		await physics_frame
		heights.append(_height())
	_press("jump", false)
	_expect("the units of the steps with the jump", _core.time() - before, 120 * STEP)
	# The key was pressed where a physics frame had begun, so it counts from the next one on.
	_expect("a press counts in the next step", heights[0] < 0.002 and heights[1] > 0.03, true)
	var flying := heights.filter(func(height: float) -> bool: return height > 0.002)
	_expect("0.94 s in the air", absi(flying.size() - 56) <= 1, true)
	_expect("that was one jump", flying, heights.slice(1, 1 + flying.size()))
	var highest: float = heights.max()
	_expect("0.7 m high", absf(highest - 0.7) < 0.05, true)
	_look("after a jump")


func _take_and_drop() -> void:
	_expect("a teleport to the start", _core.teleport(PLANET, _new_game().player_position()), "ok")
	await _steps(1)
	var kit := _find("item/patch-kit")
	var spool := _find("item/cable-spool")
	# So that the frames of this session show the kit.
	_turn_to(kit)
	await _hold("look_down", 20)
	_look_at_the_items("before a take", [], "", "patch-kit")

	_scene.check_answer("Refused", "a reason")
	await _hold("take", 10)
	_look_at_the_items("after a take", [kit], "1: patch-kit", "")
	_expect("no node is left in the scene", _scene.get_node("Entities").get_child_count(), _scene.nodes.size())
	await _hold("take", 2)
	_look_at_the_items("after a take of nothing", [kit], "1: patch-kit", "")

	await _hold("move_forward", 45)
	_scene.check_answer("Refused", "a reason")
	await _hold("drop", 2)
	_look_at_the_items("after a drop", [], "", "patch-kit")
	var here: Vector3 = _core.player_place(_scene.origin)
	_expect("the core has it where the player stands", _place_of(kit).distance_to(here) < 0.01, true)
	_expect("what was dropped has a node there", _scene.nodes.has(kit) and _scene.nodes[kit].global_position.distance_to(here) < 0.01, true)
	await _hold("drop", 2)
	_look_at_the_items("after a drop of nothing", [], "", "patch-kit")

	# 2.93 m and 3.07 m away.
	await _hold("move_back", 44)
	_look_at_the_items("just within reach", [], "", "patch-kit")
	await _hold("move_back", 2)
	_look_at_the_items("just out of reach", [], "", "")
	await _hold("take", 2)
	_look_at_the_items("after a take from too far away", [], "", "")
	await _hold("move_forward", 46)
	await _hold("take", 2)

	# A metre behind the spool, so that the kit lies nearer to the player than the spool, whose ID
	# comes first and which is nearer to the origin.
	await _hold("move_forward", roundi((_turn_to(spool) + 1) / STRIDE))
	await _hold("drop", 2)
	_look_at_the_items("with two in reach", [], "", "patch-kit")
	await _hold("take", 10)
	_look_at_the_items("after a take of the nearest", [kit], "1: patch-kit", "cable-spool")
	await _hold("take", 2)
	_look_at_the_items("with both", [spool, kit], "2: cable-spool, patch-kit", "")
	await _hold("drop", 10)
	_look_at_the_items("after a drop of the first", [kit], "1: patch-kit", "cable-spool")
	await _hold("drop", 2)
	_look_at_the_items("with both at one place", [], "", "cable-spool")
	await _hold("take", 2)
	_look_at_the_items("after a take of the first of them", [spool], "1: cable-spool", "patch-kit")


## The two sticks between the middle and the end: nothing up to the dead zone, and from there on
## evenly more.
func _push_a_stick_halfway() -> void:
	_scene.heading = 0.0
	_scene.pitch = 0.0
	var start := _core.player_position()
	_push("move_forward", 0.2)
	_push("look_right", 0.2)
	await _steps(60)
	_push("look_right", 0)
	_expect("the player whose sticks are in the dead zone", _core.player_position(), start)
	_expect("the heading with the stick in the dead zone", _scene.heading, 0.0)
	_push("move_forward", 0.5)
	await _steps(60)
	_expect_way("a walk at half", _way(start), Vector2(0, 1.5))
	start = _core.player_position()
	_push("move_forward", 0.6)
	await _steps(60)
	_push("move_forward", 0)
	_expect_way("a walk at 0.6", _way(start), Vector2(0, 2))
	_push("look_right", 0.5)
	await _steps(60)
	_push("look_right", 0)
	_expect_view("0.59 radians to the right at half", Vector3(sin(0.589), 0, -cos(0.589)))


## With the left stick held when another program comes to the front. The events of a session go
## in behind Godot's filter for the focus, so only the letting go shows here.
func _lose_the_focus() -> void:
	_scene.heading = 0.0
	var start := _core.player_position()
	_push("move_forward", 1)
	await _steps(15)
	_expect_way("a walk before the focus goes", _way(start), Vector2(0, 1))
	start = _core.player_position()
	notification(NOTIFICATION_APPLICATION_FOCUS_OUT)
	await _steps(15)
	_expect("the player whose window lost the focus", _core.player_position(), start)
	notification(NOTIFICATION_APPLICATION_FOCUS_IN)
	_expect_way("a walk after the focus is back", await _hold("move_forward", 15), Vector2(0, 1))


## No key leads to a refusal here, so the session gives the scene one that the core gave.
func _refuse_and_wait() -> void:
	var why := _core.drop(_find("item/patch-kit"))
	_expect("a drop of what lies there is refused", why.contains("does not carry"), true)
	_expect("a take of what is carried is refused", _core.take(_carried()[0]).contains("already carries"), true)
	_expect("a take of no path ID is refused", _core.take("Nothing").contains("Nothing"), true)
	_expect("a drop of no path ID is refused", _core.drop("Nothing").contains("Nothing"), true)
	_expect("the game goes on after a refusal", _scene.check_answer("Refused", why), true)
	await _steps(2)
	_look("after a refusal")
	_expect("the reason in the overlay", _readout("Refused"), why)
	_expect("the item in reach beside it", _readout("In reach"), "patch-kit")

	var light := _scene.sky.light.global_basis.z
	await _hold("wait", 10, HOUR)
	_look("after a wait")
	_expect("the light moved", light.distance_to(_scene.sky.light.global_basis.z) > 0.1, true)
	_expect("the reason goes with a command that is done", _readout("Refused"), "")


## Near a pole, where the north of two regions beside each other differs by about 27 degrees. The
## steps come with no picture in between, so the scene has only them to move the origin.
func _walk_over_an_edge() -> void:
	# Below the ground, so that the first step puts the player on it.
	_expect("a teleport to the pole", _core.teleport(PLANET, PackedFloat64Array([2_918.0, 1_457.0, 3_800_000.0])), "ok")
	_scene._physics_process(1.0 / 60)
	_expect("the player is on the ground", absf(_height()) < 0.002, true)
	# The origin goes there first. The heading is not 0, so that the turn at the edge adds to one.
	_scene._process(0)
	_scene.heading = 0.1
	_scene.pitch = 0.0
	var start := _core.player_position()
	var regions: Array[String] = [_core.region(PLANET, start)]
	var edge := Vector2.ZERO
	var elsewhere := 0
	_press("move_forward")
	for i: int in 150:
		var region := _core.region(PLANET, _core.player_position())
		if region != regions[-1]:
			regions.append(region)
			edge = _way(start)
		_scene._physics_process(1.0 / 60)
		elsewhere += int(_core.region(PLANET, _scene.origin) != region)
	_expect("the steps with the origin in another region than the player's", elsewhere, 0)
	_expect("the walk goes over one edge", regions.size(), 2)
	_expect("the edge is after about 4 m", absf(edge.length() - 4) < 1, true)
	_expect("the heading turned there", absf(_scene.heading) > 0.4, true)
	var end := _way(start)
	_expect("the walk over the edge is as long as its steps", absf(end.length() - 150 * STRIDE) < 0.01, true)
	_expect("the walk over the edge is straight", absf(edge.normalized().cross(end)) < 0.01, true)

	_look("over the edge")
	var here := _core.player_position()
	_scene._physics_process(1.0 / 60)
	var way := _way(here).normalized()
	_expect_view("over the edge the view goes along the walk", Vector3(way.x, 0, -way.y))
	_press("move_forward", false)
	await _steps(1)


## What an empty answer does, which only a panic in the binding gives (ADR 0015, D8).
func _stop() -> void:
	await _hold("drop", 2)
	_scene._process(0)
	var nodes := _scene.nodes.keys()
	_expect("something has a node before the stop", nodes.size() > 0, true)
	var ground := _scene.terrain.mesh
	var lines := _lines()
	_expect("the game does not go on after an empty answer", _scene.check_answer("Step", ""), false)
	_expect("the overlay says so", _readout("No game"), "The game has stopped, because a call failed. Godot's log may have the reason.")
	_expect("no light after that", _scene.sky.light.visible, false)
	_expect("no disc after that", _scene.sky.discs.size(), 0)
	_expect("the pieces after that", _scene.nodes.keys() == nodes and _scene.get_node("Entities").get_child_count() == nodes.size(), true)
	_expect("the ground after that", ground != null and _scene.terrain.mesh == ground, true)
	_expect("the other lines after that", _lines(), lines)
	_expect("no frame after that", _scene.is_processing() or _scene.is_physics_processing(), false)
	var time := _core.time()
	_press("wait")
	for i: int in 5:
		await physics_frame
	_expect("the time after that", _core.time(), time)
	_expect("the overlay is in the window after that", _window().encloses(_scene.overlay.get_global_rect()), true)


func _game() -> Core:
	return _core


## Holds the key of an action, or its control on the pad, and gives the way that the player went: the
## metres to the east and to the north.
func _hold(action: String, count: int, waited: int = 0) -> Vector2:
	var start := _core.player_position()
	await super(action, count, waited)
	return _way(start)


func _press(action: String, pressed: bool = true) -> void:
	if _pad:
		_push(action, float(pressed))
		return
	super(action, pressed)


## Puts the control of an action on a pad so far towards its end: 0 lets go of it. The pad is not
## the first one, because any pad plays.
func _push(action: String, how_far: float) -> void:
	var event: InputEvent
	if PAD[action][0] == "axis":
		event = InputEventJoypadMotion.new()
		event.axis = PAD[action][1]
		event.axis_value = PAD[action][2] * how_far
	else:
		event = InputEventJoypadButton.new()
		event.button_index = PAD[action][1]
		event.pressed = how_far > 0
	event.device = 1
	_send(event)


func _way(start: PackedFloat64Array) -> Vector2:
	var place: Vector3 = _core.player_place(start)
	return Vector2(place.x, -place.z)


## Turns the player to an entity, and gives how far away it is over the ground.
func _turn_to(id: String) -> float:
	_scene._process(0)
	var here: Vector3 = _core.player_place(_scene.origin)
	var way := _place_of(id) - here
	_scene.heading = atan2(way.x, -way.z)
	return Vector2(way.x, way.z).length()


func _find(kind: String) -> String:
	for entity: Dictionary in _near():
		if entity["kind"] == kind:
			return entity["id"]
	_expect("near the player is " + kind, false, true)
	return ""


func _place_of(id: String) -> Vector3:
	for entity: Dictionary in _near():
		if entity["id"] == id:
			return entity["place"]
	return Vector3.INF


func _near() -> Array[Dictionary]:
	return _core.nearby(200.0, _scene.origin)


## How far the player is above the ground.
func _height() -> float:
	var ground: PackedVector3Array = _core.ground(_core.player_position(), PackedFloat64Array([0.0]))
	return -ground[0].y


## The scene shows the player's place, and all of its lines fit in.
func _look(when: String) -> void:
	# What it shows is from the last picture, which can be some steps ago.
	_scene._process(0)
	var place: Vector3 = _core.player_place(_scene.origin)
	var camera := _scene.camera
	_expect(when + ": the camera is at the eyes of the player", camera.global_position.distance_to(place + Vector3(0, 1.7, 0)) < 0.01, true)
	_expect(when + ": the overlay is in the window", _window().encloses(_scene.overlay.get_global_rect()), true)


func _look_at_the_items(when: String, carried: Array[String], names: String, in_reach: String) -> void:
	_look(when)
	_expect(when + ": the player carries", _carried(), carried)
	_expect(when + ": the line of what is carried", _readout("Carried"), names)
	_expect(when + ": the line of what is in reach", _readout("In reach"), in_reach)
	_expect(when + ": no line of a refusal", _readout("Refused"), "")
	for entity: Dictionary in _near():
		_expect(when + ": a node for what is near: " + str(entity["id"]), _scene.nodes.has(entity["id"]), true)
	for id: String in carried:
		_expect(when + ": no node for what is carried: " + id, _scene.nodes.has(id), false)


func _carried() -> Array[String]:
	var ids: Array[String] = []
	var items: Array[Dictionary] = _core.carried()
	for item: Dictionary in items:
		ids.append(item["id"])
	return ids


func _expect_view(what: String, want: Vector3) -> void:
	_scene._process(0)
	var basis := _scene.camera.global_basis
	_expect(what + ": the view", (-basis.z).distance_to(want) < 1e-3, true)
	_expect(what + ": the view does not lean", absf(basis.x.y) < 1e-5, true)


func _expect_way(what: String, way: Vector2, want: Vector2) -> void:
	if way.distance_to(want) > 0.01:
		_expect(what + ": the metres to the east and to the north", way, want)


## The lines that are shown but for the one that says why there is no game.
func _lines() -> Dictionary[String, String]:
	var lines: Dictionary[String, String] = {}
	for caption: String in _scene.overlay.readouts:
		if caption != "No game" and _readout(caption) != "":
			lines[caption] = _readout(caption)
	return lines


func _new_game() -> Core:
	return Core.new_game(ProjectSettings.globalize_path(_scene.setting), Main.SEED)


func _expect(what: String, got: Variant, want: Variant) -> void:
	super("with a pad: " + what if _pad else what, got, want)
