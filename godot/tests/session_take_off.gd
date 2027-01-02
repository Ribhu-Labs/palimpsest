## Taking off and landing from the client (ADR 0016, D13): the ship action of D8 by key and by pad, the
## page "Landing", the cover and the mark. It walks to the ship, takes off, chooses a site and lands.
## It extends the session of the space view for the ship, the globe and the ground. No narrator.toml
## is beside the setting, so that a key of consulting that breaks reaches no narrator (ADR 0016, M6).
extends "res://tests/session_space.gd"

const WALK_UP := "res://tests/fixtures/take_off/setting.toml"
const ANVIL := "auth:/dock/home/anvil"
const QUAY := "auth:/dock/home/slip/r0-40-32/quay"
const SLAB := "auth:/dock/home/anvil/r0-32-32/slab"
## How near to the ship the player takes off, in metres: `SHIP_REACH` of the core.
const REACH := 15.0
## What a take-off takes of the game time, and a landing.
const SEQUENCE := 30 * 60 * Core.SECOND
## On how many drawn frames the cover is up: `FRAMES` of `take_off.gd`.
const COVER := 30
## What the steps of a `_tap` take of the game time: the one in which it begins and four more.
const TAP := 5 * STEP
## The key and the control on a pad of what the session presses, from the table of D8. A stick is its
## axis and how far it is pushed. "ship" is the ship action: to take off on foot, and to land aboard.
const CONTROLS: Dictionary[String, Array] = {
	"ship": [KEY_B, JOY_BUTTON_DPAD_UP],
	"panel": [KEY_M, JOY_BUTTON_RIGHT_SHOULDER],
	"down": [KEY_DOWN, JOY_BUTTON_DPAD_DOWN],
	"right": [KEY_RIGHT, JOY_BUTTON_DPAD_RIGHT],
	"choose": [KEY_ENTER, JOY_BUTTON_A],
	"close": [KEY_ESCAPE, JOY_BUTTON_B],
	"forward": [KEY_W, [JOY_AXIS_LEFT_Y, -1.0]],
}
const PAGES: Array[String] = ["Travel", "Saves", "Sleep", "Trips", "Jump", "Ship"]


## Says when a frame is drawn: after every node of the scene has had its turn.
class Watch extends Node:
	signal drawn


	func _init() -> void:
		process_priority = 1000


	func _process(_delta: float) -> void:
		drawn.emit()


## Of each drawn frame: whether the cover is up, and whether the scene is that of the core.
var _drawn: Array[Array] = []
## A test of what a drawn frame shows waits for this, so that it holds at any number of physics
## frames to a drawn one, as when the frames are written.
var _watch := Watch.new()


func _initialize() -> void:
	if DirAccess.dir_exists_absolute("user://saves"):
		print("user://saves is there, so this session does not run")
		quit(1)
		return
	var main_scene: PackedScene = load("res://main.tscn")
	_scene = main_scene.instantiate()
	_scene.setting = ProjectSettings.globalize_path(WALK_UP)
	_scene.save_file = "user://saves/take_off.jsonl"
	root.add_child(_scene)
	if not _scene.is_node_ready():
		await _scene.ready
	await physics_frame
	_watch.drawn.connect(_see_the_drawn_frame)
	root.add_child(_watch)
	_expect("no narrator.toml is beside the setting", FileAccess.file_exists(ProjectSettings.globalize_path(WALK_UP).get_base_dir().path_join("narrator.toml")), false)
	for column: int in 2:
		await _walk_to_the_ship(column)
		await _take_off_by(column)
		await _land_by(column)
	for column: int in 2:
		await _refuse_a_heavy_site(column)
	await _put_the_nearest_first()
	await _list_no_site_at_a_star()
	await _stay_stopped()
	if _failed:
		quit(1)
		return
	print("SESSION-OK")
	quit(0)


## From 25 m, where a press is refused, to the ship: the mark says when the player is near enough.
func _walk_to_the_ship(column: int) -> void:
	var core := _scene.core
	var by := _by(column)
	# The first time the setting starts the player there.
	if column == 1:
		_expect("%s: away from the ship" % by, core.teleport(SLIP, _beside(25.0)), "ok")
	await _frames(60)
	_expect("%s: the player starts far from the ship" % by, absf(_from_the_ship() - 25.0) < 0.5, true)
	_expect("%s, far from the ship: no mark" % by, _mark_shows(), false)
	await _open_and_see_the_pages(column, "%s, on foot" % by, PAGES)

	var ship: Dictionary = core.ship()
	var place := core.player_position()
	var time := core.time()
	await _tap(column, "ship")
	_expect("%s, too far: nobody is aboard" % by, core.aboard(), false)
	_expect("%s, too far: no cover" % by, _cover_shows(), false)
	_expect("%s, too far: the reason" % by, _readout("Refused"), "the ship is more than 15 m away")
	_expect("%s, too far: only the steps pass" % by, core.time() - time, TAP)
	_expect("%s, too far: the player stands" % by, core.player_position(), place)
	_expect("%s, too far: the ship stands" % by, core.ship(), ship)

	var way := _place_of_the_ship() - _place_of_the_player()
	_scene.heading = atan2(way.x, -way.z)
	_control(column, "forward", true)
	var wrong := 0
	var frames := 0
	while _from_the_ship() > REACH - 3.0 and frames < 600:
		await _watch.drawn
		frames += 1
		wrong += int(_mark_shows() != (_from_the_ship() <= REACH))
	_control(column, "forward", false)
	await _frames(5)
	_expect("%s: the player walks to the ship" % by, frames < 600, true)
	_expect("%s: the frames of the walk with a wrong mark" % by, wrong, 0)
	for metres: float in [REACH + 0.1, REACH - 0.1]:
		_expect("%s: a place beside the ship" % by, core.teleport(SLIP, _beside(metres)), "ok")
		await _frames(3)
		_expect("%s: the place is about that far" % by, _from_the_ship() <= REACH, metres < REACH)
		_expect("%s, %.1f m from the ship: the mark" % [by, metres], _mark_shows(), metres < REACH)
	_see_the_mark(by)


func _take_off_by(column: int) -> void:
	var core := _scene.core
	var by := "%s, the take-off" % _by(column)
	print("FRAME %d: the mark, %s" % [Engine.get_process_frames(), by])
	_control(column, "ship", true)
	# A press that is made where a physics frame begins counts in the next one.
	await physics_frame
	var time := core.time()
	_drawn.clear()
	await physics_frame
	await _watch.drawn
	print("FRAME %d: the cover, %s" % [Engine.get_process_frames(), by])
	_expect("%s: aboard" % by, core.aboard(), true)
	_expect("%s: the cover" % by, _cover_shows(), true)
	_see_the_cover(by, "TAKING OFF")
	_expect("%s: the reason goes" % by, _readout("Refused"), "")
	_expect("%s: 30 game minutes pass" % by, core.time() - time, SEQUENCE)
	_expect("%s: as the overlay shows" % by, _clock_shown(), core.time() / Core.SECOND)
	await _send_no_key_of_play(column, by)
	await _hold_over_the_lift(by)
	_expect("%s: the ship is at rest" % by, _speed() < 0.01, true)
	_expect("%s: the panel stays closed" % by, _scene.panel.visible, false)
	_control(column, "ship", false)
	_control(column, "forward", false)
	await _frames(2)
	_see_the_drawn_frames(by)
	_expect("%s: no mark aboard" % by, _mark_shows(), false)
	_control(column, "forward", true)
	await _frames(30)
	_expect("%s: pressed again, the ship flies" % by, _speed() > 1.0, true)
	_control(column, "forward", false)
	await _frames(120)


func _land_by(column: int) -> void:
	var core := _scene.core
	var by := "%s, the landing" % _by(column)
	var time := core.time()
	await _tap(column, "ship")
	_expect("%s: the ship action opens the panel" % by, _scene.panel.visible, true)
	_expect("%s: on the page of the landing" % by, _page_title(), "Landing")
	_expect("%s: only the steps pass" % by, core.time() - time, TAP)
	await _watch.drawn
	print("FRAME %d: the page, %s" % [Engine.get_process_frames(), by])
	var ids := _nearest_first()
	_expect("%s: there are three sites" % by, ids.size(), 3)
	_see_the_rows(by, ids)
	_see_the_page(by)
	await _tap(column, "close")
	# The panel key opens the first page, and the new page is after the others.
	var all: Array[String] = []
	all.assign(PAGES + ["Landing"])
	await _open_and_see_the_pages(column, "%s, aboard" % by, all)
	await _tap(column, "ship")
	# The nearest site by key, and the next one on the pad.
	for i: int in column:
		await _tap(column, "down")
	var site := ids[column]
	_control(column, "choose", true)
	await physics_frame
	time = core.time()
	_drawn.clear()
	await physics_frame
	await _watch.drawn
	print("FRAME %d: the cover, %s" % [Engine.get_process_frames(), by])
	_expect("%s: on foot" % by, core.aboard(), false)
	_expect("%s: the panel is closed" % by, _scene.panel.visible, false)
	_expect("%s: the cover" % by, _cover_shows(), true)
	_see_the_cover(by, "LANDING")
	_expect("%s: nothing is refused" % by, _readout("Refused"), "")
	_expect("%s: 30 game minutes pass" % by, core.time() - time, SEQUENCE)
	_expect("%s: as the overlay shows" % by, _clock_shown(), core.time() / Core.SECOND)
	var ship: Dictionary = core.ship()
	var place := core.player_position()
	_expect("%s: the ship is at the chosen site" % by, ship.get("site"), site)
	_expect("%s: the player stands where the core puts the ship" % by, place, ship.get("position"))
	await _send_no_key_of_play(column, by)
	await _hold_over_the_lift(by)
	_expect("%s: a held key neither walks nor jumps" % by, _way(place, core.player_position()).length() < 0.01, true)
	_expect("%s: the panel stays closed" % by, _scene.panel.visible, false)
	_control(column, "choose", false)
	_control(column, "forward", false)
	await _frames(2)
	_see_the_drawn_frames(by)
	_expect("%s: the mark, for the player is at the ship" % by, _mark_shows(), true)
	await _open_and_see_the_pages(column, "%s, on foot again" % by, PAGES)
	_control(column, "forward", true)
	await _frames(15)
	_control(column, "forward", false)
	_expect("%s: pressed again, the player walks" % by, _way(place, core.player_position()).length() > 0.2, true)
	await _frames(30)


## While the cover is up, no control of play does anything: each action of the input map but Godot's
## own `ui_` ones, by each of its keys and controls, and save and load and the panel apart, because
## `main.gd` reads them first.
func _send_no_key_of_play(column: int, by: String) -> void:
	var core := _scene.core
	var time := core.time()
	var place := core.player_position()
	var aboard: bool = core.aboard()
	var others: Array[String] = []
	for action: StringName in InputMap.get_actions():
		if not str(action).begins_with("ui_") and str(action) not in ["save", "load", "panel"]:
			others.append(str(action))
	for actions: Array in [["save", "load"], ["panel"], others]:
		for pressed: bool in [true, false]:
			for action: String in actions:
				_act(action, pressed)
			await _frames(2)
	var when := "%s, under the cover" % by
	_expect(when + ": the cover is still up", _cover_shows(), true)
	_expect(when + ": no time passes", core.time(), time)
	_expect(when + ": the game is the same one", _scene.core, core)
	_expect(when + ": nothing is saved", DirAccess.dir_exists_absolute("user://saves"), false)
	_expect(when + ": the panel stays closed", _scene.panel.visible, false)
	_expect(when + ": nothing is refused", _readout("Refused"), "")
	_expect(when + ": the player is where they were", core.player_position(), place)
	_expect(when + ": aboard as before", core.aboard(), aboard)
	# What is pressed here and held is also not to count after the cover lifts.
	_control(column, "forward", true)
	await _frames(2)


## The ship control or the choosing one is still held from the press that moved the ship, and forward
## from under the cover.
func _hold_over_the_lift(by: String) -> void:
	var frames := 0
	while _cover_shows() and frames < 120:
		await physics_frame
		frames += 1
	_expect("%s: the cover lifts" % by, _cover_shows(), false)
	await _frames(30)
	_expect("%s: after the cover, nothing is saved" % by, DirAccess.dir_exists_absolute("user://saves"), false)
	_expect("%s: after the cover, nothing is refused" % by, _readout("Refused"), "")


## No frame that was drawn without the cover has the globe, the ground or the page of the landing of
## the other side of the ship, and the cover was up on the first ones, as many as `take_off.gd` states.
func _see_the_drawn_frames(by: String) -> void:
	var covered := _drawn.map(func(frame: Array) -> bool: return frame[0])
	_expect("%s: the drawn frames under the cover" % by, covered.count(true), COVER)
	_expect("%s: they are the first ones" % by, covered.slice(0, COVER).count(true), COVER)
	_expect("%s: the frames without the cover and with half a scene" % by, _drawn.filter(func(frame: Array) -> bool: return not frame[0] and not frame[1]).size(), 0)


func _see_the_drawn_frame() -> void:
	var aboard: bool = _scene.core.aboard()
	var whole := (_globe() != null) == aboard and _ground_is_drawn() != aboard
	_drawn.append([_cover_shows(), whole and (_scene.panel.tabs.get_node_or_null("Landing") != null) == aboard])


func _refuse_a_heavy_site(column: int) -> void:
	var core := _scene.core
	var by := "%s, a heavy body" % _by(column)
	var ship: Dictionary = core.ship()
	var at: PackedFloat64Array = ship["position"]
	if not core.aboard():
		_expect("%s: to the ship" % by, core.teleport(SLIP, at), "ok")
		_expect("%s: the take-off" % by, core.take_off(), "ok")
	_expect("%s: to over it" % by, core.teleport(ANVIL, PackedFloat64Array([1.1 * RADIUS, 0.0, 0.0])), "ok")
	await _frames(3)
	await _tap(column, "ship")
	var ids := _nearest_first()
	_expect("%s: its site is offered" % by, ids.has(SLAB), true)
	for i: int in ids.find(SLAB):
		await _tap(column, "down")
	var time := core.time()
	await _tap(column, "choose")
	_expect("%s: the reason" % by, _readout("Refused"), "the ship is too heavy to lift off from " + ANVIL)
	_expect("%s: still aboard" % by, core.aboard(), true)
	_expect("%s: no cover" % by, _cover_shows(), false)
	_expect("%s: only the steps pass" % by, core.time() - time, TAP)
	_expect("%s: the panel is closed" % by, _scene.panel.visible, false)
	_expect("%s: back over the home" % by, core.teleport(SLIP, _toward(at, 1.1 * RADIUS)), "ok")
	await _frames(3)


## Over a site it is the first row, wherever its ID stands among them.
func _put_the_nearest_first() -> void:
	var core := _scene.core
	var orders: Array[PackedStringArray] = []
	for over: String in [QUAY, BERTH]:
		var at := PackedFloat64Array()
		var sites: Array[Dictionary] = core.landing_sites()
		for site: Dictionary in sites:
			if site["id"] == over:
				at = site["position"]
		_expect("%s is offered" % over, at.is_empty(), false)
		if at.is_empty():
			return
		_expect("over %s" % over, core.teleport(SLIP, _toward(at, 1.1 * RADIUS)), "ok")
		await _frames(3)
		await _tap(0, "ship")
		var ids := _nearest_first()
		_expect("over %s: it is the nearest" % over, ids[0], over)
		_see_the_rows("over " + over, ids)
		await _tap(0, "close")
		orders.append(ids)
	_expect("the two orders differ", orders[0] == orders[1], false)
	var sorted := orders[0].duplicate()
	sorted.sort()
	_expect("and over the quay the order is not that of the IDs", orders[0] == sorted, false)


## A star has no ground and no site: the page says so, and choosing its line does nothing.
func _list_no_site_at_a_star() -> void:
	var core := _scene.core
	_expect("to the star", core.teleport(EMBER, PackedFloat64Array([45_000.0, 3_000.0, 2_000.0])), "ok")
	await _frames(3)
	_expect("there is no site at a star", core.landing_sites(), [] as Array[Dictionary])
	await _tap(0, "ship")
	_expect("at a star: the rows", _rows(), ["No site to land at"] as Array[String])
	var time := core.time()
	await _tap(0, "choose")
	_expect("at a star: still aboard", core.aboard(), true)
	_expect("at a star: nothing is refused", _readout("Refused").contains("site"), false)
	_expect("at a star: only the steps pass", core.time() - time, TAP)
	_expect("at a star: the panel is closed", _scene.panel.visible, false)
	var ship: Dictionary = core.ship()
	var at: PackedFloat64Array = ship["position"]
	_expect("back over the home", core.teleport(SLIP, _toward(at, 1.1 * RADIUS)), "ok")
	await _frames(3)


## A game that stopped under the cover stays stopped when it lifts.
func _stay_stopped() -> void:
	var core := _scene.core
	await _tap(0, "ship")
	await _tap(0, "choose")
	_expect("landed before the stop", core.aboard(), false)
	_expect("the cover is up", _cover_shows(), true)
	_scene._stop("the session stops the game")
	var time := core.time()
	for i: int in COVER + 5:
		await _watch.drawn
	_expect("stopped: the cover lifts", _cover_shows(), false)
	_expect("stopped: the scene takes no physics frame", _scene.is_physics_processing(), false)
	_expect("stopped: no time passes", core.time(), time)


## The page of the panel, in the window.
func _see_the_page(by: String) -> void:
	var panel := _scene.panel
	var window := _window()
	var at := Rect2(window.size.x + panel.offset_left, panel.offset_top, panel.size.x, panel.size.y)
	_expect("%s: the panel is in the window" % by, window.encloses(at), true)
	_expect("%s: the panel is beside the overlay" % by, at.intersects(_scene.overlay.get_global_rect()), false)
	var titles := panel.tabs.get_tab_bar()
	var outside: Array[String] = []
	for i: int in titles.tab_count:
		var place := titles.get_tab_rect(i)
		if place.position.x < 0 or place.end.x > titles.size.x:
			outside.append(titles.get_tab_title(i))
	# Godot hides a title that has no room, and gives it the place 0.
	_expect("%s: all titles of the pages fit, without scroll buttons" % by, [titles.get_offset_buttons_visible(), outside], [false, [] as Array[String]])


func _see_the_mark(by: String) -> void:
	var mark: Control = _scene.get_node_or_null("Features/TakeOff/Mark")
	if mark == null:
		_expect("%s: there is a mark" % by, false, true)
		return
	# A headless window is 64 by 64, so the places are worked out from the sizes, as in
	# `session_controls.gd`.
	var window := _window()
	var offset := root.get_visible_rect().end - mark.get_global_rect().end
	var at := Rect2(window.end - offset - mark.size, mark.size)
	var condition: PanelContainer = _scene.get_node("Features/Vitals/Panel")
	var beside := Rect2(window.end - condition.size - Vector2(24, 24), condition.size)
	_expect("%s: the mark is in the window" % by, window.encloses(at), true)
	_expect("%s: in its lower right" % by, at.get_center().x > window.size.x / 2 and at.get_center().y > window.size.y / 2, true)
	_expect("%s: beside the condition" % by, at.intersects(beside), false)
	_expect("%s: clear of the overlay" % by, at.intersects(_scene.overlay.get_global_rect()), false)
	print("mark %s, condition panel %s, overlay %s" % [at, beside, _scene.overlay.get_global_rect()])


## The cover is over the whole window, in front of the overlay and the panels, with its words.
func _see_the_cover(by: String, words: String) -> void:
	var cover: ColorRect = _scene.get_node_or_null("Features/TakeOff/Layer/Cover")
	if cover == null:
		_expect("%s: there is a cover" % by, false, true)
		return
	_expect("%s: the cover is over the whole window" % by, cover.get_global_rect(), root.get_visible_rect())
	var layer: CanvasLayer = cover.get_parent()
	var screen: CanvasLayer = _scene.get_node("Screen")
	_expect("%s: the cover is in front of the overlay" % by, layer.layer > screen.layer, true)
	_expect("%s: nothing shows through" % by, cover.color.a, 1.0)
	var text: Label = cover.get_child(0)
	_expect("%s: the words of the cover" % by, text.text, words)
	_expect("%s: the words are in its middle" % by, [text.get_global_rect().get_center(), text.horizontal_alignment, text.vertical_alignment], [cover.get_global_rect().get_center(), HORIZONTAL_ALIGNMENT_CENTER, VERTICAL_ALIGNMENT_CENTER])


func _cover_shows() -> bool:
	var cover: ColorRect = _scene.get_node_or_null("Features/TakeOff/Layer/Cover")
	return cover != null and cover.is_visible_in_tree()


func _mark_shows() -> bool:
	var mark: Control = _scene.get_node_or_null("Features/TakeOff/Mark")
	return mark != null and mark.is_visible_in_tree()


## Opens the panel with its key, sees which pages it has and that it opens on the first, goes to the
## last one, and closes it.
func _open_and_see_the_pages(column: int, when: String, names: Array[String]) -> void:
	await _tap(column, "panel")
	var found: Array[String] = []
	for page: Node in _scene.panel.tabs.get_children():
		found.append(str(page.name))
	_expect(when + ": the pages", found, names)
	_expect(when + ": the panel opens on the first", _page_title(), names[0])
	for i: int in names.size():
		await _tap(column, "right")
	_expect(when + ": the last page is reached", _page_title(), names[-1])
	await _tap(column, "panel")
	_expect(when + ": the panel closes", _scene.panel.visible, false)


func _page_title() -> String:
	return str(_scene.panel.page().name) if _scene.panel.visible else ""


func _rows() -> Array[String]:
	var rows: Array[String] = []
	var list := _scene.panel.page()
	for i: int in list.item_count:
		rows.append(list.get_item_text(i))
	return rows


## The IDs of what the core offers, by their distance from the ship, which the player is aboard.
func _nearest_first() -> PackedStringArray:
	var here := _scene.core.player_position()
	var sites: Array[Dictionary] = _scene.core.landing_sites()
	sites.sort_custom(func(a: Dictionary, b: Dictionary) -> bool: return _away(here, a) < _away(here, b))
	var ids := PackedStringArray()
	for site: Dictionary in sites:
		var id: String = site["id"]
		ids.append(id)
	return ids


## How far a site of `Core.landing_sites` is from `here`, in a straight line.
func _away(here: PackedFloat64Array, site: Dictionary) -> float:
	var at: PackedFloat64Array = site["position"]
	return _way(here, at).length()


## A row has the name that a pack gives a site, and else its kind and the last part of its ID.
func _see_the_rows(when: String, ids: PackedStringArray) -> void:
	var kinds: Dictionary[String, String] = {}
	var sites: Array[Dictionary] = _scene.core.landing_sites()
	for site: Dictionary in sites:
		var kind: String = site["kind"]
		kinds[site["id"]] = kind.trim_prefix("site/")
	var names: Dictionary[String, String] = {BERTH: "Berth", QUAY: "Quay", SLAB: "Slab"}
	var want: Array[String] = []
	for id: String in ids:
		want.append(names.get(id, "%s %s" % [kinds[id], id.get_file()]))
	_expect(when + ": the rows, the nearest first", _rows(), want)


## The text of the line `Time` of the overlay, in seconds.
func _clock_shown() -> int:
	var line := _readout("Time")
	var parts := line.get_slice(" d ", 1).split(":")
	return line.get_slice(" d ", 0).to_int() * 86400 + parts[0].to_int() * 3600 + parts[1].to_int() * 60 + parts[2].to_int() if parts.size() == 3 else 0


func _speed() -> float:
	var flight: Dictionary = _scene.core.flight(_scene.core.player_position())
	var velocity: Vector3 = flight.get("velocity", Vector3.ZERO)
	return velocity.length()


## The place so many metres beside the ship, level with it.
func _beside(metres: float) -> PackedFloat64Array:
	var ship: Dictionary = _scene.core.ship()
	var at: PackedFloat64Array = ship["position"]
	var up := _toward(at, 1.0)
	var way := PackedFloat64Array([-up[2] * up[0], -up[2] * up[1], 1.0 - up[2] * up[2]])
	var part := metres / _length(way)
	return PackedFloat64Array([at[0] + part * way[0], at[1] + part * way[1], at[2] + part * way[2]])


func _from_the_ship() -> float:
	var ship: Dictionary = _scene.core.ship()
	var at: PackedFloat64Array = ship["position"]
	return _way(at, _scene.core.player_position()).length()


func _place_of_the_ship() -> Vector3:
	var near: Array[Dictionary] = _scene.core.nearby(200.0, _scene.origin)
	for entity: Dictionary in near:
		if entity["id"] == SHIP:
			return entity["place"]
	return Vector3.ZERO


func _place_of_the_player() -> Vector3:
	return _scene.core.player_place(_scene.origin)


func _by(column: int) -> String:
	return "by key" if column == 0 else "on the pad"


## Presses or lets go of the key (`column` 0) or the control on a pad (`column` 1).
func _control(column: int, name: String, pressed: bool) -> void:
	var control: Variant = CONTROLS[name][column]
	var event: InputEvent
	if column == 0:
		var key := InputEventKey.new()
		key.physical_keycode = control
		key.keycode = control
		key.pressed = pressed
		event = key
	elif control is Array:
		var motion := InputEventJoypadMotion.new()
		motion.axis = control[0]
		var how_far: float = control[1]
		motion.axis_value = how_far if pressed else 0.0
		event = motion
	else:
		var button := InputEventJoypadButton.new()
		button.button_index = control
		button.pressed = pressed
		event = button
	event.device = 0 if column == 0 else 1
	_send(event)


## Presses or lets go of every key and control of an action of the input map.
func _act(action: String, pressed: bool) -> void:
	for own: InputEvent in InputMap.action_get_events(action):
		var event: InputEvent = own.duplicate()
		event.device = 1
		if event is InputEventJoypadMotion:
			var motion: InputEventJoypadMotion = event
			motion.axis_value = motion.axis_value if pressed else 0.0
		else:
			event.set("pressed", pressed)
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
