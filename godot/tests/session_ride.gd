## Riding a line from the client (ADR 0016, D14): the page "Trips" of the panel, by key and by pad,
## and the ride. It plays in a setting with two short lines at the ship of the ship fixture. No
## narrator.toml is beside the setting, so that a key of consulting that breaks reaches no narrator
## (ADR 0016, M6).
extends "res://tests/client_session.gd"

const PagedPanel := preload("res://panel.gd")

const SETTING := "res://tests/fixtures/ride/setting.toml"
## With three lines more: one to the moon that no trip can take, and two to a mole, which a trip of
## two rides gets to.
const NO_WAY := "res://tests/fixtures/ride/no_way/setting.toml"
const SLIP := "auth:/dock/home/slip"
const BERTH := "auth:/dock/home/slip/r0-32-32/berth"
const JETTY := "auth:/dock/home/slip/r0-32-32/jetty"
const MOLE := "auth:/dock/home/slip/r0-32-32/mole"
const PIER := "auth:/dock/home/slip/r0-32-32/pier"
const WHARF := "auth:/dock/home/slip/r0-32-32/wharf"
const MINUTE := 60 * Core.SECOND
## The demo, whose planet has generated lines between its ports. It has no narrator.toml beside it
## either.
const DEMO := "res://tests/fixtures/setting.toml"
const TANNEROW := "auth:/corrowan/dassery/tannerow"
## The site of `port-1` of the demo's planet for the seed 1, which each generated line joins, and
## those of the other three ports.
const HUB: Array[float] = [2048698.071221935, -2875037.0932551445, 1657251.6143990892]
const PORT_2 := "gen:/corrowan/dassery/tannerow/r1-1575-1921/site-3"
const PORT_3 := "gen:/corrowan/dassery/tannerow/r5-853-735/site-2"
const PORT_4 := "gen:/corrowan/dassery/tannerow/r3-1472-542/site-2"
## The line and the stop that the panel of a ride has, by where the ride goes.
const RIDES: Dictionary[String, Array] = {
	BERTH: ["Tram", "Berth"], WHARF: ["Tram", "Wharf"], JETTY: ["Ferry", "Jetty"], PIER: ["Ferry", "Pier"],
	PORT_4: ["Line 4", "r3-1472-542/site-2"],
}
## The key and the control on a pad of what the session presses, from the table of D8.
const CONTROLS: Dictionary[String, Array] = {
	"panel": [KEY_M, JOY_BUTTON_RIGHT_SHOULDER],
	"down": [KEY_DOWN, JOY_BUTTON_DPAD_DOWN],
	"right": [KEY_RIGHT, JOY_BUTTON_DPAD_RIGHT],
	"choose": [KEY_ENTER, JOY_BUTTON_A],
	"ship": [KEY_B, JOY_BUTTON_DPAD_UP],
	"anomaly": [KEY_U, JOY_BUTTON_RIGHT_STICK],
	"wait": [KEY_T, JOY_BUTTON_Y],
	"save": [KEY_F5, JOY_BUTTON_START],
	"load": [KEY_F9, JOY_BUTTON_BACK],
}
## The time between two departures at a stop: both legs of a line, a game minute each.
const HEADWAY := 2 * 60 * Core.SECOND
## Where the sites of the setting are on the ground, by their names.
var _places: Dictionary[String, PackedFloat64Array] = {}
## What the drawn frames showed: how many had the panel of a ride, and what was wrong in those
## that had it or should have had it.
var _panels := 0
## How many drawn frames of a ride had the player near enough to the ship to take off, were they not
## on it.
var _near_the_ship := 0
var _wrong: Array[String] = []
## Says when a frame is drawn: after every node of the scene has had its turn.
var _watch := Watch.new()


class Watch extends Node:
	signal drawn


	func _init() -> void:
		process_priority = 1000


	func _process(_delta: float) -> void:
		drawn.emit()


func _initialize() -> void:
	if DirAccess.dir_exists_absolute("user://saves"):
		print("user://saves is there, so this session does not run")
		quit(1)
		return
	var main_scene: PackedScene = load("res://main.tscn")
	_scene = main_scene.instantiate()
	_scene.setting = ProjectSettings.globalize_path(SETTING)
	_scene.save_file = "user://saves/ride.jsonl"
	root.add_child(_scene)
	if not _scene.is_node_ready():
		await _scene.ready
	await physics_frame
	_watch.drawn.connect(_see_the_ride_panel)
	root.add_child(_watch)
	_expect("no narrator.toml is beside the setting", FileAccess.file_exists(ProjectSettings.globalize_path(SETTING).get_base_dir().path_join("narrator.toml")), false)
	var places: Array[Dictionary] = _scene.core.destinations()
	for place: Dictionary in places:
		_places[place["name"]] = place["position"]
	_expect("at the stop by the ship, the mark", _mark_shows(), true)
	await _see_the_money_and_no_stop()
	await _see_the_departures()
	await _see_the_plans()
	await _buy_a_ticket()
	await _see_a_refusal()
	await _see_the_boarding()
	await _ride_in_real_time()
	await _let_go_of_the_game_before()
	# The ferry from the wharf on the pad, and back by key.
	await _skip_a_ride(1, "  walk ", "Pier", 10)
	await _skip_a_ride(0, "Ferry to Jetty", "Jetty", 4)
	await _have_too_little_money()
	await _ride_a_generated_line()
	await _buy_by_each_row_of_a_trip()
	await _see_a_suspended_line()
	await _show_why_there_is_no_answer()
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
	_expect("the pages", pages, ["Travel", "Saves", "Sleep", "Trips", "Jump", "Ship"] as Array[String])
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


## For each other stop of the lines here, the route, the times and the cost of the core's plan. From
## the wharf the pier is a walk to the jetty and a ride from there.
func _see_the_plans() -> void:
	await _open_trips(0)
	_see_a_plan(5, WHARF, "Wharf")
	var plan: Dictionary = _scene.core.trip(WHARF)
	var legs: Array[Dictionary] = plan["legs"]
	_expect("to the wharf: one ride, for its fare", [legs.size(), plan["fare"], plan["risk"]], [1, 4, 0])
	var departure: int = legs[0]["departure"]
	var arrival: int = legs[0]["arrival"]
	_expect("it leaves on an even minute and takes one", [legs[0]["name"], departure % HEADWAY, arrival - departure], ["Tram", 0, MINUTE])
	_see_the_page("the plans")
	await _tap(0, "panel")
	_expect("to the wharf", _scene.core.teleport(SLIP, _places["Wharf"]), "ok")
	await _open_trips(0)
	var next := _see_a_plan(5, BERTH, "Berth")
	_see_a_plan(next, PIER, "Pier")
	plan = _scene.core.trip(PIER)
	legs = plan["legs"]
	var walk_then_ferry: Array = legs.map(func(leg: Dictionary) -> Array: return [leg["name"], leg["to_name"]])
	_expect("to the pier: a walk to the jetty and the ferry", [walk_then_ferry, plan["fare"]], [[["", "Jetty"], ["Ferry", "Pier"]], 6])
	await _tap(0, "panel")
	_expect("back to the berth", _scene.core.teleport(SLIP, _places["Berth"]), "ok")
	await _frames(2)


## Choosing a departure by key, and the row of a walk on the pad, buys a ticket: the fare leaves the
## money that the page shows. The walk is not bought: the ticket is of the ride after it.
func _buy_a_ticket() -> void:
	for column: int in 2:
		_new_game()
		await _frames(2)
		var by := "by key" if column == 0 else "on the pad"
		var ticket := "Ticket: Tram to Wharf"
		var money := "Money: 16"
		if column == 0:
			await _choose(column, "0 d 00:02 Tram")
		else:
			_expect("to the wharf", _scene.core.teleport(SLIP, _places["Wharf"]), "ok")
			await _choose(column, "  walk ")
			ticket = "Ticket: Ferry to Pier"
			money = "Money: 14"
		_expect("%s: nothing is refused" % by, _readout("Refused"), "")
		await _open_trips(column)
		_expect("%s: the ticket" % by, _rows().has(ticket), true)
		_expect("%s: the money without the fare" % by, _rows().has(money), true)
		_see_the_page("%s, with a ticket" % by)
		await _tap(column, "panel")
	_new_game()
	await _frames(2)


## What the core refuses is on the page, which opens again for it, and changes nothing. The next
## opening does not have it.
func _see_a_refusal() -> void:
	var core := _scene.core
	await _choose(0, "0 d 00:02 Tram")
	var money := core.money()
	var ticket := core.ticket()
	await _choose(0, "0 d 00:04 Tram")
	_see_the_reason("a second ticket", "the player already holds a ticket for auth:/dock/home/slip/tram")
	_expect("a second ticket: nothing changes", [core.money(), core.ticket()], [money, ticket])
	await _tap(0, "panel")
	_expect("the panel closes after a refusal", _scene.panel.visible, false)
	await _open_trips(0)
	_expect("opened again: the reason is gone", "".join(_rows()).contains("already holds"), false)
	await _tap(0, "panel")


## With a ticket the page first has the departure and the arrival that boarding would give, or the
## reason why not.
func _see_the_boarding() -> void:
	var core := _scene.core
	await _open_trips(0)
	var boarding: Dictionary = core.boarding()
	var departure: int = boarding["departure"]
	var arrival: int = boarding["arrival"]
	_expect("the next tram, and a minute on it", [departure % HEADWAY, arrival - departure, departure > core.time()], [0, MINUTE, true])
	_expect("the first row is the boarding", _rows()[0], "Board: %s, there %s" % [_clock(departure), _clock(arrival)])
	_expect("then the ticket and the money", _rows().slice(1, 3), ["Ticket: Tram to Wharf", "Money: 16"] as Array[String])
	_see_the_page("with the boarding")
	await _tap(0, "panel")
	_expect("away from the stop", core.teleport(SLIP, _beside("Berth", 50.0)), "ok")
	await _open_trips(0)
	var reason := "no stop of auth:/dock/home/slip/tram is within 5 m of the player"
	var start := "".join(_rows().slice(0, 2)).replace(" ", "")
	_expect("why boarding is refused: %s" % start, start.begins_with(reason.replace(" ", "")), true)
	await _tap(0, "panel")
	_expect("back to the berth", core.teleport(SLIP, _places["Berth"]), "ok")
	await _frames(2)


## Choosing the boarding lets time pass to the departure, and the ride takes a live step for each of
## its time, to the stop of the ticket and the time of the timetable.
func _ride_in_real_time() -> void:
	var core := _scene.core
	await _open_trips(0)
	var boarding: Dictionary = core.boarding()
	await _tap(0, "panel")
	var departure: int = boarding["departure"]
	var arrival: int = boarding["arrival"]
	await _choose(0, "Board:")
	_expect("boarded at the departure", core.time() >= departure and core.time() < departure + 10 * STEP, true)
	_expect("the ride used the ticket up", core.ticket().is_empty(), true)
	_expect("it is a ride to the wharf", core.ride().get("to", ""), WHARF)
	await _send_nothing_of_play()
	await _save_and_load_on_the_ride()
	core = _scene.core
	var aboard := core.time()
	var seen := _panels
	var frames := 0
	while not core.ride().is_empty() and frames < 300:
		await physics_frame
		frames += 1
	_expect("the ride ends when the timetable says", core.time(), arrival)
	_expect("in real time", core.time() - aboard, frames * STEP)
	_expect("the ride had its panel on its frames: %d" % (_panels - seen), _panels - seen > 60, true)
	_expect("the player stands at the wharf", _from("Wharf") < 1.0, true)
	_expect("the ride began near the ship: %d frames" % _near_the_ship, _near_the_ship > 0, true)
	_expect("what the panel of the ride showed", _wrong.slice(0, 3), [] as Array[String])
	await _open_trips(0)
	_expect("with the fare gone", _rows()[0], "Money: 16")
	await _tap(0, "panel")


## A save made on a ride loads as that ride: the same line and stop, and the time that was left then,
## less the steps that have run since the load.
func _save_and_load_on_the_ride() -> void:
	var before := _scene.core
	await _tap(0, "save")
	var setting := ProjectSettings.globalize_path(SETTING)
	var read: Variant = Core.load(setting, ProjectSettings.globalize_path(_scene.save_file))
	_expect("a save was written on the ride", read is Core, true)
	if read is not Core:
		return
	var saved: Core = read
	var ride: Dictionary = saved.ride()
	_expect("it is on the ride", ride.get("to", ""), WHARF)
	await _frames(10)
	await _tap(0, "load")
	var core := _scene.core
	_expect("the save loaded in place of the game", core != before, true)
	var since := core.time() - saved.time()
	_expect("the clock went back to the save: %d units after it" % since, since >= 0 and since <= 10 * STEP, true)
	var now: Dictionary = core.ride()
	var left: int = now.get("left", 0)
	_expect("still on the ride, with the time that was left", [now.get("line"), now.get("to"), left + since], [ride.get("line"), ride.get("to"), ride.get("left")])


## After a ride, a game loaded in place of the one that rode leaves nothing holding that one.
func _let_go_of_the_game_before() -> void:
	await _tap(0, "save")
	var old: WeakRef = weakref(_scene.core)
	await _tap(0, "load")
	_expect("the game before the load is let go", old.get_ref(), null)


## On every drawn frame: the panel of the ride is there just on a ride, with the line, the stop
## that it goes to and the time left, where that of the flight is aboard.
func _see_the_ride_panel() -> void:
	_see_no_mark_on_a_ride()
	var panel: PanelContainer = _scene.get_node_or_null("Features/Ride/Panel")
	var ride: Dictionary = _scene.core.ride()
	if panel == null or not panel.is_visible_in_tree():
		if not ride.is_empty():
			_wrong.append("a ride without its panel")
		return
	_panels += 1
	if ride.is_empty():
		_wrong.append("the panel without a ride")
		return
	var names: Array = RIDES[ride["to"]]
	var left: int = ride["left"]
	@warning_ignore("integer_division")
	var seconds := left / Core.SECOND
	@warning_ignore("integer_division")
	var want := "LINE  %s\nTO    %s\nLEFT  %d d %02d:%02d:%02d" % [names[0], names[1], seconds / 86400, seconds / 3600 % 24, seconds / 60 % 60, seconds % 60]
	var text: Label = panel.get_child(0)
	if text.text != want:
		_wrong.append("%s, not %s" % [text.text, want])
	# A headless window is 64 by 64, so the place is worked out from the sizes.
	var window := _window()
	var offset := root.get_visible_rect().end - panel.get_global_rect().end
	var at := Rect2(window.end - offset - panel.size, panel.size)
	var flight: PanelContainer = _scene.get_node("Features/Flight/Panel")
	var condition: PanelContainer = _scene.get_node("Features/Vitals/Panel")
	var beside := Rect2(window.end - condition.size - Vector2(24, 24), condition.size)
	if not window.encloses(at) or at.intersects(beside) or at.intersects(_scene.overlay.get_global_rect()):
		_wrong.append("the panel at %s, beside the condition at %s and the overlay" % [at, beside])
	if panel.offset_right != flight.offset_right or flight.is_visible_in_tree():
		_wrong.append("the panel is not in the place of that of the flight")


## Buys the ferry with the row that has `row`, boards and waits: the ride is skipped, to the
## stop of the ticket and the time that the boarding gave.
func _skip_a_ride(column: int, row: String, stop: String, money: int) -> void:
	var core := _scene.core
	var by := "by key" if column == 0 else "on the pad"
	await _choose(column, row)
	await _open_trips(column)
	var boarding: Dictionary = core.boarding()
	await _tap(column, "panel")
	var arrival: int = boarding["arrival"]
	await _choose(column, "Board:")
	_expect("%s: on the ride to %s" % [by, stop], core.ride().is_empty(), false)
	await _tap(column, "wait")
	_expect("%s: the wait ends the ride" % by, core.ride().is_empty(), true)
	_expect("%s: at the arrival, and not an hour on" % by, core.time() >= arrival and core.time() < arrival + 10 * STEP, true)
	_expect("%s: the player stands at the %s" % [by, stop], _from(stop) < 1.0, true)
	_expect("%s: nothing is refused" % by, _readout("Refused"), "")
	await _open_trips(column)
	_expect("%s: the money that is left" % by, _rows()[0], "Money: %d" % money)
	await _tap(column, "panel")


## With less money than the fare the page shows why the core refuses, and nothing changes.
func _have_too_little_money() -> void:
	var core := _scene.core
	var money := core.money()
	var place := core.player_position()
	# The wharf is in reach too, whose tram costs no more than what is left.
	await _choose(0, "Ferry to Pier")
	_see_the_reason("too little money", "the player cannot pay the fare of auth:/dock/home/slip/ferry")
	_expect("too little money: the money stays", [money, core.money()], [4, 4])
	_expect("too little money: no ticket", core.ticket().is_empty(), true)
	_expect("too little money: no ride", core.ride().is_empty(), true)
	_expect("too little money: the player stands", core.player_position(), place)
	_expect("the money that the page shows", _rows().has("Money: 4"), true)
	await _tap(0, "panel")


## A generated stop has no name, so the page has its region and its slot. Its departures, the plans
## to the other ports and a ride work as those of a pack's lines do.
func _ride_a_generated_line() -> void:
	_scene.start(Core.new_game(ProjectSettings.globalize_path(DEMO), 1))
	var core := _scene.core
	_expect("to the port", core.teleport(TANNEROW, PackedFloat64Array(HUB)), "ok")
	await _frames(3)
	await _open_trips(0)
	var rows := "".join(_rows()).replace(" ", "")
	var leaving := "Line4tor3-1472-542/site-2,360"
	_expect("a generated departure: %s" % rows, rows.contains(leaving), true)
	var at := 0
	for goal: Array in [[PORT_2, "r1-1575-1921/site-3"], [PORT_3, "r5-853-735/site-2"], [PORT_4, "r3-1472-542/site-2"]]:
		var id: String = goal[0]
		var name: String = goal[1]
		var page: PagedPanel.Page = _scene.panel.page()
		page.fill()
		at = _row_with("To %s" % name)
		_see_a_plan(at, id, name)
	_see_the_page("at a generated port")
	await _tap(0, "panel")
	var money := core.money()
	await _choose(0, "Line 4 to")
	await _open_trips(0)
	var boarding: Dictionary = core.boarding()
	await _tap(0, "panel")
	var arrival: int = boarding["arrival"]
	await _choose(0, "Board:")
	await _watch.drawn
	_expect("on the generated line", core.ride().get("to", ""), PORT_4)
	await _tap(0, "wait")
	_expect("the ride is skipped to its arrival", core.ride().is_empty() and core.time() >= arrival and core.time() < arrival + 10 * STEP, true)
	_expect("for the fare of the line", money - core.money(), 360)
	_expect("what the panel of the ride showed", _wrong.slice(0, 3), [] as Array[String])


## The trip from the berth to the mole is a ride on the tram, a walk and a ride on the barge, and the
## mole's name is so long that rows of the trip are cut. Each row of the trip buys the ticket of the
## tram.
func _buy_by_each_row_of_a_trip() -> void:
	var setting := ProjectSettings.globalize_path(NO_WAY)
	_scene.start(Core.new_game(setting, 1))
	await _frames(2)
	await _open_trips(0)
	var at := _row_with("To Mole")
	var count := _row_with("To Wharf") - at
	_see_a_plan(at, MOLE, "Mole at the far end of the old basin")
	var plan: Dictionary = _scene.core.trip(MOLE)
	var legs: Array[Dictionary] = plan["legs"]
	var names: Array = legs.map(func(leg: Dictionary) -> String: return leg["name"])
	_expect("to the mole: two rides with a walk between them", names, ["Tram", "", "Barge"])
	_expect("the trip takes more rows than its heading and two for each leg: %d" % count, count > 1 + 2 * legs.size(), true)
	await _tap(0, "panel")
	for row: int in count:
		_scene.start(Core.new_game(setting, 1))
		await _frames(2)
		await _open_trips(0)
		var text := _rows()[at + row]
		await _choose_the_row(0, at + row)
		var got: Array = [_scene.core.ticket(), _scene.core.money(), _readout("Refused")]
		_expect("the row \"%s\" buys the first ride" % text, got, [{"name": "Tram", "to_name": "Wharf"}, 16, ""])


## A stop that the core has no plan to has the reason in the place of the trip.
func _show_why_there_is_no_answer() -> void:
	_scene.start(Core.new_game(ProjectSettings.globalize_path(NO_WAY), 1))
	await _frames(2)
	await _open_trips(0)
	var reason := "To Slab: no trip of at most 30 standard days gets to auth:/dock/home/anvil/r0-32-32/slab"
	var rows := "".join(_rows()).replace(" ", "")
	_expect("why there is no trip: %s" % rows, rows.contains(reason.replace(" ", "")), true)
	_expect("and the trip to the other stop", _rows().has("To Wharf: fare 4, risk 0.0%"), true)
	_see_the_page("no trip")
	# A word that is longer than a row, after the spaces that a row starts with.
	var page: PagedPanel.Page = _scene.panel.page()
	var before := page.item_count
	page.call("_add", "    to " + "x".repeat(90))
	var cut := _rows().slice(before)
	_expect("a long word is cut: %s" % [cut], cut.all(func(row: String) -> bool: return row.length() <= 38 and row.strip_edges() != ""), true)
	_expect("and none of it is lost", "".join(cut).replace(" ", ""), "to" + "x".repeat(90))
	await _tap(0, "panel")
	# Near the middle of the body a few metres reach all round it, and the core refuses to say what
	# is near. No live step may run before the page is filled: one puts the player on the ground.
	var middle := PackedFloat64Array([1.0, 0.0, 0.0])
	_expect("to the middle of the body", _scene.core.teleport(SLIP, middle), "ok")
	var why: Variant = _scene.core.departures(1)
	_expect("the core does not say what is near", why is String, true)
	_expect("the page has no answer", page.fill(), false)
	var shown := "".join(_rows()).replace(" ", "")
	_expect("the money and the reason: %s" % shown, shown, ("Money:20" + str(why)).replace(" ", ""))


func _row_with(text: String) -> int:
	var rows := _rows()
	for i: int in rows.size():
		if rows[i].contains(text):
			return i
	_expect("a row has \"%s\"" % text, false, true)
	return 0


## On a ride the keys and buttons of the ship and of an anomaly send nothing, which the core would
## refuse, but the view turns and the panel opens.
func _send_nothing_of_play() -> void:
	for column: int in 2:
		await _tap(column, "ship")
		await _tap(column, "anomaly")
		_expect("on a ride nothing is refused, for nothing is sent", _readout("Refused"), "")
		await _tap(column, "panel")
		_expect("on a ride the panel opens", _scene.panel.visible, true)
		await _tap(column, "panel")
		_expect("on a ride the panel closes", _scene.panel.visible, false)
	var heading := _scene.heading
	await _tap(0, "right")
	_expect("on a ride the view turns", _scene.heading > heading, true)
	_expect("still on the ride", _scene.core.ride().is_empty(), false)


## The mark of a take-off does not show on a ride, also where the ship is within the 15 m from which
## the player takes off.
func _see_no_mark_on_a_ride() -> void:
	var core := _scene.core
	if core.ride().is_empty():
		return
	var ship: Dictionary = core.ship()
	var at: PackedFloat64Array = ship["position"]
	var here := core.player_position()
	if sqrt((at[0] - here[0]) ** 2 + (at[1] - here[1]) ** 2 + (at[2] - here[2]) ** 2) > 15.0:
		return
	_near_the_ship += 1
	if core.at_ship() or _mark_shows():
		_wrong.append("the mark of a take-off on a ride")


func _mark_shows() -> bool:
	var mark: Control = _scene.get_node("Features/TakeOff/Mark")
	return mark.is_visible_in_tree()


## How far the player is from the middle of a site, in metres.
func _from(site: String) -> float:
	var at := _places[site]
	var here := _scene.core.player_position()
	return sqrt((at[0] - here[0]) ** 2 + (at[1] - here[1]) ** 2 + (at[2] - here[2]) ** 2)


## The panel is open on the page of the trips, and its first rows have the whole reason, cut where a
## row ends. The line of the overlay has it too.
func _see_the_reason(by: String, reason: String) -> void:
	_expect("%s: the panel is open" % by, _scene.panel.visible, true)
	if not _scene.panel.visible:
		return
	_expect("%s: on the page of the trips" % by, str(_scene.panel.page().name), "Trips")
	var start := "".join(_rows().slice(0, 3)).replace(" ", "")
	_expect("%s: the reason in the rows: %s" % [by, start], start.begins_with(reason.replace(" ", "")), true)
	_expect("%s: the reason in the overlay" % by, _readout("Refused"), reason)
	_see_the_page(by)


## At a stop of a line that is suspended the page says that no vehicle leaves, and not that no stop
## is here. The demo's market that supplies its line is dry after 56 days.
func _see_a_suspended_line() -> void:
	_scene.start(Core.new_game(ProjectSettings.globalize_path(DEMO), 1))
	await _frames(2)
	await _open_trips(0)
	var leaves := func(row: String) -> bool: return row.ends_with(" Margin Line to The Margin,")
	_expect("at Gantry Nine: a departure of the line", _rows().any(leaves), true)
	await _tap(0, "panel")
	for i: int in 2:
		_expect("30 days pass", _scene.core.wait(30 * 24 * 60 * MINUTE), "ok")
	await _frames(2)
	await _open_trips(0)
	_expect("at the stop of the suspended line: the rows", _rows(), ["Money: %d" % _scene.core.money(), "No vehicle leaves here"] as Array[String])
	_see_the_page("a suspended line")
	await _tap(0, "panel")


## Another game of the setting in place of the one before.
func _new_game() -> void:
	_scene.start(Core.new_game(ProjectSettings.globalize_path(SETTING), 1))


## Opens the page of the trips, marks the first row that has `text` and chooses it.
func _choose(column: int, text: String) -> void:
	await _open_trips(column)
	await _choose_the_row(column, _row_with(text))


## Marks the row that many rows below the first of the open page and chooses it.
func _choose_the_row(column: int, row: int) -> void:
	for i: int in row:
		await _tap(column, "down")
	await _tap(column, "choose")


## The rows of the page from `at` have the plan that the core gives now, whatever row a long text
## is cut at. Gives the row after them, where no text is cut.
func _see_a_plan(at: int, goal: String, name: String) -> int:
	var page: PagedPanel.Page = _scene.panel.page()
	# Filled anew, so that no step is between the page's plan and the one asked here: a walk starts
	# when the plan is asked.
	page.fill()
	var plan: Dictionary = _scene.core.trip(goal)
	var fare: int = plan["fare"]
	var risk: int = plan["risk"]
	var want: Array[String] = ["To %s: fare %d, risk %.1f%%" % [name, fare, risk / 10.0]]
	var legs: Array[Dictionary] = plan["legs"]
	for leg: Dictionary in legs:
		var departure: int = leg["departure"]
		var arrival: int = leg["arrival"]
		want.append("  %s  %s" % [leg["name"] if leg["name"] != "" else "walk", _clock(departure)])
		want.append("    to %s  %s" % [leg["to_name"], _clock(arrival)])
	var got := "".join(_rows().slice(at)).replace(" ", "")
	var text := "".join(want).replace(" ", "")
	_expect("the plan to %s on the page" % name, got.left(text.length()), text)
	return at + want.size()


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
	var outside: Array[String] = []
	for i: int in titles.tab_count:
		var place := titles.get_tab_rect(i)
		if place.position.x < 0 or place.end.x > titles.size.x:
			outside.append(titles.get_tab_title(i))
	# Godot hides a title that has no room, and gives it the place 0.
	_expect("%s: all titles of the pages fit, without scroll buttons" % by, [titles.get_offset_buttons_visible(), outside], [false, [] as Array[String]])
	var list := panel.page()
	var face := list.get_theme_font("font")
	var widest := 0.0
	for row: String in _rows():
		widest = maxf(widest, face.get_string_size(row, HORIZONTAL_ALIGNMENT_LEFT, -1, list.get_theme_font_size("font_size")).x)
	# The bar that a long list scrolls by takes its width from the rows.
	var bar := list.get_v_scroll_bar()
	var room := list.size.x - (bar.size.x if bar.visible else 0.0) - 8
	_expect("%s: the widest row fits the list, %d of %d px" % [by, widest, room], widest <= room, true)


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
		button.device = 1
		event = button
	# A key keeps the device that Godot gives a new one: its own `ui_down` hears no other.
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
