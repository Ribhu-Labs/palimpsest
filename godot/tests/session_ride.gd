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
## The time between two departures at a stop: both legs of a line, a game minute each.
const HEADWAY := 2 * 60 * Core.SECOND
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
	await _see_the_departures()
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


## The next departures at the stops in reach, of all their lines in the order of the times. A stop is
## in reach within 5 m.
func _see_the_departures() -> void:
	await _open_trips(0)
	_expect("at the berth: the rows", _rows().slice(0, 5), ["Money: 20"] + _departures(0, ["Tram to Wharf, 4"]))
	await _tap(0, "panel")
	var wharf := _places["Wharf"]
	var apart := _places["Jetty"]
	var far := sqrt((wharf[0] - apart[0]) ** 2 + (wharf[1] - apart[1]) ** 2 + (wharf[2] - apart[2]) ** 2)
	_expect("the jetty is %.1f m from the wharf, which is near enough for both" % far, far > 1.0 and far < 4.0, true)
	_expect("to the wharf", _scene.core.teleport(SLIP, wharf), "ok")
	await _open_trips(0)
	# The tram leaves the wharf on the odd minutes, and the ferry the jetty on the even ones.
	var both := _departures(0, ["Ferry to Pier, 6"]) + _departures(HEADWAY / 2, ["Tram to Berth, 4"])
	both.sort()
	_expect("at the wharf: the rows", _rows().slice(0, 5), ["Money: 20"] + both.slice(0, 4))
	await _tap(0, "panel")
	for metres: float in [4.5, 5.5]:
		_expect("%.1f m beside the berth" % metres, _scene.core.teleport(SLIP, _beside("Berth", metres)), "ok")
		await _open_trips(0)
		_expect("%.1f m from the stop: it is one" % metres, not _rows().has("No stop of a line is here"), metres < 5.0)
		await _tap(0, "panel")
	_expect("back to the berth", _scene.core.teleport(SLIP, _places["Berth"]), "ok")
	await _frames(2)


## The rows of the next four departures that are `offset` after a whole number of headways.
func _departures(offset: int, what: Array[String]) -> Array[String]:
	var now := _scene.core.time()
	@warning_ignore("integer_division")
	var first := (now - offset + HEADWAY - 1) / HEADWAY * HEADWAY + offset
	var rows: Array[String] = []
	for i: int in 4:
		rows.append("%s %s" % [_clock(first + i * HEADWAY), what[0]])
	return rows


## A game time as a row of the page has it.
func _clock(units: int) -> String:
	@warning_ignore("integer_division")
	var minutes := units / Core.SECOND / 60
	@warning_ignore("integer_division")
	return "%d d %02d:%02d" % [minutes / 1440, minutes / 60 % 24, minutes % 60]


## The place so many metres from the middle of a site, level with it.
func _beside(site: String, metres: float) -> PackedFloat64Array:
	var at := _places[site]
	return PackedFloat64Array([at[0], at[1] + metres, at[2]])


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
