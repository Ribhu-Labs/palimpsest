## Travels as the player does: with the panel to the moon and to an anomaly, and through it to the
## second realm and back. It plays with the events of a pad, and with those of the keys in between. It
## counts how long a fall takes on two bodies, and saves and loads in the second realm. Its last frames
## show that realm.
extends "res://tests/client_session.gd"

const PagedPanel := preload("res://panel.gd")

## The demo with no `narrator.toml` beside it: a key or a panel that breaks then reaches no narrator
## (ADR 0016, M6).
const SETTING := "res://tests/fixtures/setting.toml"
const PLANET := "auth:/corrowan/dassery/tannerow"
const MOON := "auth:/corrowan/dassery/pellerby"
const FAR := "auth:/ullendry/cawdry/stennick"
## What the panel offers in each realm: first the bodies and then the authored sites, both by ID.
const FIRST_REALM: Array[String] = ["Pellerby", "Tannerow", "The Margin", "Gantry Nine Depot"]
const SECOND_REALM: Array[String] = ["Stennick", "The Far Margin"]
const BODIES: Dictionary[String, String] = {"Pellerby": MOON, "Tannerow": PLANET, "Stennick": FAR}
const KEYS: Dictionary[String, Key] = {
	"panel": KEY_M, "ui_down": KEY_DOWN, "ui_accept": KEY_ENTER, "ui_cancel": KEY_ESCAPE, "use_anomaly": KEY_U,
	"save": KEY_F5, "load": KEY_F9, "move_forward": KEY_W, "ui_up": KEY_UP, "page_left": KEY_LEFT,
	"page_right": KEY_RIGHT, "take": KEY_E, "drop": KEY_Q, "wait": KEY_T, "consult": KEY_N,
}
const PAD: Dictionary[String, JoyButton] = {
	"panel": JOY_BUTTON_RIGHT_SHOULDER, "ui_down": JOY_BUTTON_DPAD_DOWN, "ui_accept": JOY_BUTTON_A,
	"ui_cancel": JOY_BUTTON_B, "use_anomaly": JOY_BUTTON_RIGHT_STICK, "take": JOY_BUTTON_X, "wait": JOY_BUTTON_Y,
	"save": JOY_BUTTON_START, "load": JOY_BUTTON_BACK, "consult": JOY_BUTTON_LEFT_SHOULDER,
	"ui_up": JOY_BUTTON_DPAD_UP, "page_left": JOY_BUTTON_DPAD_LEFT, "page_right": JOY_BUTTON_DPAD_RIGHT,
}
## From how high the player falls, in metres.
const HEIGHT := 50.0

var _pad := true


## One more page, as a later part of the client would add one.
class OneRow extends PagedPanel.Page:
	var chosen := -1


	func fill() -> bool:
		clear()
		add_item("the only row")
		return true


	func choose(row: int) -> bool:
		chosen = row
		return true


## A page for which the core gave no answer.
class NoAnswer extends PagedPanel.Page:
	func fill() -> bool:
		return false


func _initialize() -> void:
	# This session writes a save, so it does not start where somebody has some.
	if DirAccess.dir_exists_absolute("user://saves"):
		print("user://saves is there already. Run this session with scripts/godot-session.sh, which gives it a directory of its own.")
		quit(1)
		return
	var path: String = ProjectSettings.get_setting("application/run/main_scene")
	var main_scene: PackedScene = load(path)
	_scene = main_scene.instantiate()
	_scene.setting = SETTING
	root.add_child(_scene)
	# From here on the session is always where a physics frame begins, before the scene's part.
	await physics_frame
	_expect("no narrator.toml is beside the setting", FileAccess.file_exists(ProjectSettings.globalize_path(_scene.setting).get_base_dir().path_join("narrator.toml")), false)
	_look_at_the_offer("in the first realm", FIRST_REALM)
	await _look_through_the_panel()
	await _turn_the_pages()
	await _stop_at_the_ends_of_the_list()
	_open_without_an_answer()
	await _travel_with_the_pad()
	await _fall_on_two_bodies()
	await _use_the_anomaly()
	await _save_in_the_second_realm()
	await _go_back()
	await _show_the_second_realm()
	if _failed:
		quit(1)
		return
	print("SESSION-OK")
	quit(0)


## The panel offers these places. That of a body is on its ground, and more than 200 km from its poles,
## which are at the Z axis.
func _look_at_the_offer(when: String, names: Array[String]) -> void:
	var offer := _offer()
	_expect(when + ": what is offered", offer.keys(), names)
	for place: String in offer:
		if BODIES.has(place):
			var position: PackedFloat64Array = offer[place]["position"]
			var from_the_axis := Vector2(position[0], position[1]).length()
			var to_a_pole := atan2(from_the_axis, absf(position[2])) * sqrt(from_the_axis ** 2 + position[2] ** 2)
			_expect("%s: the body of %s" % [when, place], offer[place]["body"], BODIES[place])
			_expect("%s: %s is more than 200 km from a pole" % [when, place], to_a_pole > 200_000, true)


## With the left stick, which also walks, and with every other button that also plays.
func _look_through_the_panel() -> void:
	var core := _scene.core
	_expect("the panel is closed at the start", _scene.panel.visible, false)
	await _tap("take")
	var carried := _carried()
	_expect("the player carries something", carried.size(), 1)
	# The player walks when the panel opens, and stands from then on.
	_push(JOY_AXIS_LEFT_Y, -1.0)
	for i: int in 5:
		await physics_frame
	_press("panel")
	await physics_frame
	await physics_frame
	_expect("the panel is open", _scene.panel.visible, true)
	var place := core.player_position()
	for i: int in 5:
		await physics_frame
	_expect("the player who walked stands with the panel open", core.player_position(), place)
	_push(JOY_AXIS_LEFT_Y, 0.0)
	_release("panel")
	await physics_frame
	_expect("the first place is chosen", _chosen(), FIRST_REALM[0])
	_look("with the panel open")
	var time := core.time()
	_push(JOY_AXIS_LEFT_Y, 1.0)
	_push(JOY_AXIS_RIGHT_X, 1.0)
	for i: int in 10:
		await physics_frame
	_push(JOY_AXIS_LEFT_Y, 0.0)
	_push(JOY_AXIS_RIGHT_X, 0.0)
	_expect("the stick moves the choice", _chosen(), FIRST_REALM[1])
	_expect("the live steps go on with the panel open", core.time() - time, 10 * STEP)
	_expect("the view does not turn with the panel open", _scene.heading, 0.0)
	time = core.time()
	for button: String in ["take", "wait", "save", "load", "consult", "use_anomaly"]:
		await _tap(button)
	_pad = false
	for key: String in ["take", "drop", "wait", "save", "load", "consult", "use_anomaly", "move_forward"]:
		await _tap(key)
	_pad = true
	_expect("the buttons and keys let no hour pass", core.time() - time, 14 * 4 * STEP)
	_expect("the game is the same one", _scene.core, core)
	_expect("nothing is saved", DirAccess.dir_exists_absolute("user://saves"), false)
	# The scene's own game: a load that gets through puts another in place of `core`.
	_expect("nobody asks for news", _scene.core.news().is_empty(), true)
	_expect("nothing is refused", _readout("Refused"), "")
	_expect("the panel is still open", _scene.panel.visible, true)
	await _tap("ui_cancel")
	_expect("the right button closes the panel", _scene.panel.visible, false)
	_expect("the player has not moved", core.player_position(), place)
	_expect("and dropped nothing", _carried(), carried)

	await _tap("panel")
	_expect("the pad's own button opens the panel again", _scene.panel.visible, true)
	await _tap("panel")
	_expect("and closes it", _scene.panel.visible, false)
	_pad = false
	await _tap("panel")
	await _tap("panel")
	_expect("its own key closes the panel too", _scene.panel.visible, false)
	await _tap("panel")
	await _tap("ui_cancel")
	_expect("and Escape does", _scene.panel.visible, false)
	_pad = true


## Left and right change the page, with the arrow keys and with the pad's cross, and not with the
## stick, which only moves the mark.
func _turn_the_pages() -> void:
	var second := OneRow.new()
	second.name = "Second"
	_scene.panel.tabs.add_child(second)
	var place := _scene.core.player_position()
	for pad: bool in [true, false]:
		_pad = pad
		await _tap("panel")
		await _tap("ui_down")
		await _tap("ui_down")
		await _tap("ui_up")
		await _tap("ui_down")
		_expect("the mark on the first page", _chosen(), FIRST_REALM[2])
		await _tap("page_left")
		_expect("no page is left of the first", _chosen(), FIRST_REALM[2])
		await _tap("page_right")
		_expect("right goes to the second page, that of the saves", _chosen(), "There is no earlier save")
		await _tap("page_right")
		_expect("on to that of sleep", _chosen(), "Sleep for 8 hours")
		await _tap("page_right")
		await _tap("page_right")
		await _tap("page_right")
		await _tap("page_right")
		_expect("and on to the added one", _chosen(), "the only row")
		await _tap("ui_down")
		await _tap("page_right")
		_expect("no row is below the only one, and no page right of the last", _chosen(), "the only row")
		await _tap("page_left")
		await _tap("page_left")
		await _tap("page_left")
		await _tap("page_left")
		await _tap("page_left")
		await _tap("page_left")
		_expect("left goes back, and the mark is where it was", _chosen(), FIRST_REALM[2])
		await _tap("panel")
	_pad = true
	await _tap("panel")
	for way: float in [1.0, -1.0, 1.0]:
		_push(JOY_AXIS_LEFT_X, way)
		for i: int in 5:
			await physics_frame
		_push(JOY_AXIS_LEFT_X, 0.0)
		await physics_frame
		_expect("the stick turns no page", _chosen(), FIRST_REALM[0])
	await _tap("page_right")
	await _tap("page_right")
	await _tap("page_right")
	await _tap("page_right")
	await _tap("page_right")
	await _tap("page_right")
	await _tap("ui_accept")
	_expect("the choice on the added page is that page's", second.chosen, 0)
	_expect("and it closes the panel", _scene.panel.visible, false)
	_expect("and takes the player nowhere", _scene.core.player_position(), place)
	await _tap("panel")
	_expect("the panel opens on the first page again", _chosen(), FIRST_REALM[0])
	await _tap("panel")
	_scene.panel.tabs.remove_child(second)
	second.free()


func _stop_at_the_ends_of_the_list() -> void:
	await _tap("panel")
	await _tap("ui_up")
	_expect("no row is above the first", _chosen(), FIRST_REALM[0])
	for i: int in FIRST_REALM.size() + 1:
		await _tap("ui_down")
	_expect("no row is below the last", _chosen(), FIRST_REALM[-1])
	await _tap("panel")
	# With the focus Godot would read the arrows too, beside `main.gd`.
	_expect("the titles take no focus", _scene.panel.tabs.get_tab_bar().focus_mode, Control.FOCUS_NONE)
	_expect("and the list none", _scene.panel.page().focus_mode, Control.FOCUS_NONE)


## With a panel of the session's own, because the places of the demo always have an answer.
func _open_without_an_answer() -> void:
	var panel := PagedPanel.new()
	var tabs := TabContainer.new()
	tabs.name = "Tabs"
	tabs.add_child(NoAnswer.new())
	panel.add_child(tabs)
	root.add_child(panel)
	panel.open()
	_expect("a panel no page of which has an answer stays closed", panel.visible, false)
	var answered := OneRow.new()
	tabs.add_child(answered)
	tabs.move_child(answered, 0)
	panel.open()
	_expect("one page with an answer opens it", panel.visible, true)
	panel.turn(1)
	_expect("a choice where there is no row does nothing", panel.choose(), true)
	_expect("and closes it", panel.visible, false)
	panel.free()


## The lower button chooses, and is also the jump.
func _travel_with_the_pad() -> void:
	var core := _scene.core
	var carried := _carried()
	var start := _place("Pellerby")
	await _tap("panel")
	_press("ui_accept")
	var highest := 0.0
	for i: int in 30:
		await physics_frame
		if core.player_body() == MOON:
			highest = maxf(highest, _height())
	_release("ui_accept")
	_expect("the panel closes with the choice", _scene.panel.visible, false)
	_expect("the player is on the moon", core.player_body(), MOON)
	_expect("at the place that was offered", _distance(core.player_position(), start) < 0.01, true)
	_expect("and did not jump", highest < 0.002, true)
	_expect("and dropped nothing", _carried(), carried)
	_expect("nothing is refused", _readout("Refused"), "")
	_look("on the moon")


## The fall takes sqrt(2 h / g), and the steps are sixtieths of a second.
func _fall_on_two_bodies() -> void:
	var steps: Dictionary[String, int] = {}
	for body: String in ["Pellerby", "Tannerow"]:
		await _choose(body)
		var above := _scene.core.player_position()
		var part := 1 + HEIGHT / sqrt(above[0] ** 2 + above[1] ** 2 + above[2] ** 2)
		for k: int in 3:
			above[k] *= part
		_expect("a teleport into the air", _scene.core.teleport(BODIES[body], above), "ok")
		steps[body] = 0
		while _height() > 0.002 and steps[body] < 2000:
			await physics_frame
			steps[body] += 1
		var gravity: float = _scene.core.gravity()
		_expect("how long a fall takes on " + body, absf(steps[body] - 60 * sqrt(2 * HEIGHT / gravity)) < 5, true)
	print("steps of a fall of 50 m: %s" % steps)
	_expect("a fall takes longer on the moon", steps["Pellerby"] > 2 * steps["Tannerow"], true)


## With the keys.
func _use_the_anomaly() -> void:
	_pad = false
	await _tap("use_anomaly")
	_expect("no anomaly is in reach", _readout("Refused").contains("no anomaly is within"), true)
	_expect("no line without an anomaly", _readout("Anomaly"), "")
	await _choose("The Margin")
	_expect("the line of an anomaly", _readout("Anomaly"), "The Margin")
	await _tap("use_anomaly")
	_expect("the player is in the second realm", _scene.core.player_body(), FAR)
	_expect("the reason goes with it", _readout("Refused"), "")
	_expect("the line of the anomaly there", _readout("Anomaly"), "The Far Margin")
	_look_at_the_offer("in the second realm", SECOND_REALM)
	_look("in the second realm")
	_expect("no star shines there", _scene.sky.light.visible, false)
	_expect("no body is in that sky", _scene.sky.discs.size(), 0)


func _save_in_the_second_realm() -> void:
	await _tap("save")
	_expect("nothing is refused", _readout("Refused"), "")
	var place := _scene.core.player_position()
	_press("move_forward")
	for i: int in 30:
		await physics_frame
	_release("move_forward")
	_expect("the player walks on", _distance(_scene.core.player_position(), place) > 1, true)
	var core := _scene.core
	await _tap("load")
	_expect("the game is a new one", _scene.core != core, true)
	_expect("the body after a load", _scene.core.player_body(), FAR)
	_expect("the place after a load", _distance(_scene.core.player_position(), place) < 0.01, true)
	_look_at_the_offer("after a load", SECOND_REALM)


func _go_back() -> void:
	_pad = true
	await _tap("use_anomaly")
	_expect("the player is back in the first realm", _scene.core.player_body(), PLANET)
	_expect("the line of the anomaly there", _readout("Anomaly"), "The Margin")
	_look_at_the_offer("back in the first realm", FIRST_REALM)


func _show_the_second_realm() -> void:
	await _tap("use_anomaly")
	_expect("the player is there again", _scene.core.player_body(), FAR)
	var place := _scene.core.player_position()
	await _walk_back(85)
	_expect("4.5 m away from the anomaly", absf(_distance(_scene.core.player_position(), place) - 4.5) < 0.2, true)
	_expect("the line is still there", _readout("Anomaly"), "The Far Margin")
	await _walk_back(18)
	_expect("5.5 m away from the anomaly", absf(_distance(_scene.core.player_position(), place) - 5.5) < 0.2, true)
	_expect("the line goes where the core refuses", _readout("Anomaly"), "")
	await _tap("use_anomaly")
	_expect("the core refuses there", _readout("Refused").contains("no anomaly is within"), true)
	_scene.pitch = -0.3
	for i: int in 10:
		await process_frame


func _walk_back(steps: int) -> void:
	_push(JOY_AXIS_LEFT_Y, 1.0)
	for i: int in steps:
		await physics_frame
	_push(JOY_AXIS_LEFT_Y, 0.0)
	await physics_frame
	_scene._process(0)


## Opens the panel, goes down to a place and chooses it.
func _choose(name: String) -> void:
	var where := _place(name)
	await _tap("panel")
	for i: int in _offer().keys().find(name):
		await _tap("ui_down")
	_expect("the choice", _chosen(), name)
	await _tap("ui_accept")
	_expect("the player is at " + name, _distance(_scene.core.player_position(), where) < 0.01, true)


## What the core offers now, by its name.
func _offer() -> Dictionary[String, Dictionary]:
	var offer: Dictionary[String, Dictionary] = {}
	var places: Array[Dictionary] = _scene.core.destinations()
	for place: Dictionary in places:
		offer[place["name"]] = place
	return offer


func _place(name: String) -> PackedFloat64Array:
	var place: Dictionary = _offer().get(name, {})
	return place.get("position", PackedFloat64Array([0.0, 0.0, 0.0]))


## The name that is marked in the panel.
func _chosen() -> String:
	var list := _scene.panel.page()
	return list.get_item_text(list.get_selected_items()[0]) if list.is_anything_selected() else ""


func _carried() -> Array:
	var items: Array[Dictionary] = _scene.core.carried()
	return items.map(func(item: Dictionary) -> String: return item["id"])


func _distance(a: PackedFloat64Array, b: PackedFloat64Array) -> float:
	return sqrt((a[0] - b[0]) ** 2 + (a[1] - b[1]) ** 2 + (a[2] - b[2]) ** 2)


## How far the player is above the ground.
func _height() -> float:
	var ground: PackedVector3Array = _scene.core.ground(_scene.core.player_position(), PackedFloat64Array([0.0]))
	return -ground[0].y


## The overlay and the panel are in the window, and beside each other.
func _look(when: String) -> void:
	var window := _window()
	var overlay := _scene.overlay.get_global_rect()
	_expect(when + ": the overlay is in the window", window.encloses(overlay), true)
	if _scene.panel.visible:
		var panel := Rect2(window.size.x + _scene.panel.offset_left, _scene.panel.offset_top, _scene.panel.size.x, _scene.panel.size.y)
		_expect(when + ": the panel is in the window", window.encloses(panel), true)
		_expect(when + ": the panel is beside the overlay", panel.intersects(overlay), false)


## Presses the key of an action, or its button, holds it for two steps and lets go of it for two.
func _tap(action: String) -> void:
	_press(action)
	await physics_frame
	await physics_frame
	_release(action)
	await physics_frame
	await physics_frame
	_scene._process(0)


func _press(action: String, pressed: bool = true) -> void:
	var event: InputEvent
	if _pad:
		event = InputEventJoypadButton.new()
		event.button_index = PAD[action]
		event.device = 1
	else:
		event = InputEventKey.new()
		event.physical_keycode = KEYS[action]
		event.keycode = KEYS[action]
	event.pressed = pressed
	_send(event)


func _release(action: String) -> void:
	_press(action, false)


func _push(axis: JoyAxis, how_far: float) -> void:
	var event := InputEventJoypadMotion.new()
	event.device = 1
	event.axis = axis
	event.axis_value = how_far
	_send(event)
