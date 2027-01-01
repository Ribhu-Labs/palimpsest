## Riding a line from the client (ADR 0016, D14): the page "Trips" of the panel, by key and by pad,
## and the ride. It plays in a setting with two short lines at the ship of the ship fixture. No
## narrator.toml is beside the setting, so that a key of consulting that breaks reaches no narrator
## (ADR 0016, M6).
extends "res://tests/client_session.gd"

const SETTING := "res://tests/fixtures/ride/setting.toml"
const SLIP := "auth:/dock/home/slip"
## The key and the control on a pad of what the session presses, from the table of D8.
const CONTROLS: Dictionary[String, Array] = {
	"panel": [KEY_M, JOY_BUTTON_RIGHT_SHOULDER],
	"down": [KEY_DOWN, JOY_BUTTON_DPAD_DOWN],
	"right": [KEY_RIGHT, JOY_BUTTON_DPAD_RIGHT],
	"choose": [KEY_ENTER, JOY_BUTTON_A],
}
## Where the sites of the setting are on the ground, by their names.
var _places: Dictionary[String, PackedFloat64Array] = {}


func _initialize() -> void:
	var main_scene: PackedScene = load("res://main.tscn")
	_scene = main_scene.instantiate()
	_scene.setting = ProjectSettings.globalize_path(SETTING)
	root.add_child(_scene)
	if not _scene.is_node_ready():
		await _scene.ready
	await physics_frame
	_expect("no narrator.toml is beside the setting", FileAccess.file_exists(ProjectSettings.globalize_path(SETTING).get_base_dir().path_join("narrator.toml")), false)
	var places: Array[Dictionary] = _scene.core.destinations()
	for place: Dictionary in places:
		_places[place["name"]] = place["position"]
	await _see_the_money_and_no_stop()
	if _failed:
		quit(1)
		return
	print("SESSION-OK")
	quit(0)


## The page is after that of sleeping. Away from every stop it says so, beside the money.
func _see_the_money_and_no_stop() -> void:
	_expect("to the quay, where no line stops", _scene.core.teleport(SLIP, _places["Quay"]), "ok")
	await _open_trips(0)
	var pages: Array[String] = []
	for page: Node in _scene.panel.tabs.get_children():
		pages.append(str(page.name))
	_expect("the pages", pages, ["Travel", "Saves", "Sleep", "Trips"] as Array[String])
	_expect("away from a stop: the rows", _rows(), ["Money: 20", "No stop of a line is here"] as Array[String])
	_see_the_page("away from a stop")
	await _tap(0, "panel")
	_expect("back to the berth", _scene.core.teleport(SLIP, _places["Berth"]), "ok")
	await _frames(2)


## The panel is in the window, beside the overlay, and no row is wider than it: a row that is would
## be cut.
func _see_the_page(by: String) -> void:
	var panel := _scene.panel
	var window := _window()
	var at := Rect2(window.size.x + panel.offset_left, panel.offset_top, panel.size.x, panel.size.y)
	_expect("%s: the panel is in the window" % by, window.encloses(at), true)
	_expect("%s: the panel is beside the overlay" % by, at.intersects(_scene.overlay.get_global_rect()), false)
	var titles := panel.tabs.get_tab_bar()
	_expect("%s: all titles of the pages fit" % by, titles.get_tab_rect(titles.tab_count - 1).end.x <= titles.size.x, true)
	var list := panel.page()
	var face := list.get_theme_font("font")
	var widest := 0.0
	for row: String in _rows():
		widest = maxf(widest, face.get_string_size(row, HORIZONTAL_ALIGNMENT_LEFT, -1, list.get_theme_font_size("font_size")).x)
	_expect("%s: the widest row fits the list, %d of %d px" % [by, widest, list.size.x], widest <= list.size.x - 8, true)


func _open_trips(column: int) -> void:
	await _tap(column, "panel")
	for i: int in _scene.panel.tabs.get_tab_count():
		if str(_scene.panel.page().name) == "Trips":
			break
		await _tap(column, "right")
	_expect("the page of the trips", str(_scene.panel.page().name), "Trips")


func _rows() -> Array[String]:
	var rows: Array[String] = []
	var list := _scene.panel.page()
	for i: int in list.item_count:
		rows.append(list.get_item_text(i))
	return rows


## Presses or lets go of the key (`column` 0) or the control on a pad (`column` 1).
func _control(column: int, name: String, pressed: bool) -> void:
	var event: InputEvent
	if column == 0:
		var key := InputEventKey.new()
		key.physical_keycode = CONTROLS[name][0]
		key.keycode = CONTROLS[name][0]
		key.pressed = pressed
		event = key
	else:
		var button := InputEventJoypadButton.new()
		button.button_index = CONTROLS[name][1]
		button.pressed = pressed
		event = button
	event.device = column
	_send(event)


## Presses, holds for two steps, lets go for two, and has the scene show a frame.
func _tap(column: int, name: String) -> void:
	await physics_frame
	_control(column, name, true)
	await _frames(2)
	_control(column, name, false)
	await _frames(2)


func _frames(count: int) -> void:
	for i: int in count:
		await physics_frame
