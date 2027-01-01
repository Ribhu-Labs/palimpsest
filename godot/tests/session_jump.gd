## Jumping from the client (ADR 0016, D15): the page "Jump" of the panel, by key and by pad, and the
## jumps. It plays in a setting with systems around the ship of the ship fixture, which has a jump
## drive there. It extends the session of take-off for the controls, the cover and the drawn frames.
## No narrator.toml is beside the setting, so that a key of consulting that breaks reaches no
## narrator (ADR 0016, M6).
extends "res://tests/session_take_off.gd"

const JUMP := "res://tests/fixtures/jump/setting.toml"
const HOME := "auth:/dock/home"
const HOUR := 3600 * Core.SECOND


func _initialize() -> void:
	if DirAccess.dir_exists_absolute("user://saves"):
		print("user://saves is there, so this session does not run")
		quit(1)
		return
	var main_scene: PackedScene = load("res://main.tscn")
	_scene = main_scene.instantiate()
	_scene.setting = ProjectSettings.globalize_path(JUMP)
	_scene.save_file = "user://saves/jump.jsonl"
	root.add_child(_scene)
	if not _scene.is_node_ready():
		await _scene.ready
	await physics_frame
	_watch.drawn.connect(_see_the_drawn_frame)
	root.add_child(_watch)
	_expect("no narrator.toml is beside the setting", FileAccess.file_exists(ProjectSettings.globalize_path(JUMP).get_base_dir().path_join("narrator.toml")), false)
	for column: int in 2:
		await _see_the_page_on_foot(column)
	await _take_off_to_jump(0)
	for column: int in 2:
		await _see_the_bodies(column)
	if _failed:
		quit(1)
		return
	print("SESSION-OK")
	quit(0)


## Off the ship the page has one line, and choosing it does nothing.
func _see_the_page_on_foot(column: int) -> void:
	var by := "%s, on foot" % _by(column)
	await _open_jump(column)
	_expect("%s: the rows" % by, _rows(), ["The player is not aboard the ship"] as Array[String])
	var time := _scene.core.time()
	await _tap(column, "choose")
	_expect("%s: choosing it, only the steps pass" % by, _scene.core.time() - time, TAP)
	_expect("%s: nothing is refused" % by, _readout("Refused"), "")
	_expect("%s: no cover" % by, _cover_shows(), false)


## To the ship and off, by the ship control, and the cover lifts.
func _take_off_to_jump(column: int) -> void:
	var core := _scene.core
	var ship: Dictionary = core.ship()
	var at: PackedFloat64Array = ship["position"]
	_expect("to the ship", core.teleport(SLIP, at), "ok")
	await _frames(3)
	await _tap(column, "ship")
	await _lift()
	_expect("aboard", _scene.core.aboard(), true)


## Every body of this system, in the order of the IDs, with the time and the fuel of the core's
## plan, or its reason. A jump inside a system takes 2 game hours and no fuel.
func _see_the_bodies(column: int) -> void:
	var by := "%s, the bodies here" % _by(column)
	await _open_jump(column)
	_expect("the bodies of the fixture's system", _scene.core.jump_plan(ANVIL), {"time": 2 * HOUR, "fuel": 0})
	_see_the_lines(by, 0, [
		"Fuel: 13",
		"Bodies here:",
		"Anvil, moon: 0 d 02:00, fuel 0",
		"Ember, star: 0 d 02:00, fuel 0",
		"Slip, planet: the ship is already at " + SLIP,
	])
	_see_the_fit(by)
	await _tap(column, "close")


## The rows of the page from the line `at` have these lines. A line that is longer than a row takes
## the rows after it too, which start with spaces, and is cut anywhere, so no space counts.
func _see_the_lines(by: String, at: int, want: Array[String]) -> void:
	var got := _lines().slice(at, at + want.size())
	var wanted := want.map(func(line: String) -> String: return line.replace(" ", ""))
	_expect("%s: the lines %s" % [by, got], got, Array(wanted, TYPE_STRING, &"", null))


func _lines() -> Array[String]:
	var lines: Array[String] = []
	for row: String in _rows():
		if row.begins_with("  ") and not lines.is_empty():
			lines[-1] += row.replace(" ", "")
		else:
			lines.append(row.replace(" ", ""))
	return lines


## The panel is in the window, beside the overlay, and no row is wider than it: a row that is would
## be cut.
func _see_the_fit(by: String) -> void:
	_see_the_page(by)
	var list := _scene.panel.page()
	var face := list.get_theme_font("font")
	var widest := 0.0
	for row: String in _rows():
		widest = maxf(widest, face.get_string_size(row, HORIZONTAL_ALIGNMENT_LEFT, -1, list.get_theme_font_size("font_size")).x)
	# The bar that a long list scrolls by takes its width from the rows.
	var bar := list.get_v_scroll_bar()
	var room := list.size.x - (bar.size.x if bar.visible else 0.0) - 8
	_expect("%s: the widest row fits the list, %d of %d px" % [by, widest, room], widest <= room, true)


func _lift() -> void:
	var frames := 0
	while _cover_shows() and frames < 120:
		await physics_frame
		frames += 1
	_expect("the cover lifts", _cover_shows(), false)
	await _frames(3)


func _open_jump(column: int) -> void:
	await _tap(column, "panel")
	for i: int in _scene.panel.tabs.get_tab_count():
		if _page_title() == "Jump":
			break
		await _tap(column, "right")
	_expect("the page of the jumps", _page_title(), "Jump")
