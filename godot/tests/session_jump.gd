## Jumping from the client (ADR 0016, D15): the page "Jump" of the panel, by key and by pad, and the
## jumps. It plays in a setting with systems around the ship of the ship fixture, which has a jump
## drive there. It extends the session of take-off for the controls, the cover and the drawn frames.
## No narrator.toml is beside the setting, so that a key of consulting that breaks reaches no
## narrator (ADR 0016, M6).
extends "res://tests/session_take_off.gd"

const PagedPanel := preload("res://panel.gd")
const JUMP := "res://tests/fixtures/jump/setting.toml"
## The ship fixture itself, whose ship has no jump drive.
const NO_DRIVE := "res://tests/fixtures/ship/setting.toml"
## With cells so small that the map reads the range of the ship and not 1.25 times the range.
const WIDE := "res://tests/fixtures/jump/wide/setting.toml"
const HOME := "auth:/dock/home"
## The demo without a narrator.toml beside it. Its realm has generated systems, and its ship a drive.
const DEMO := "res://tests/fixtures/setting.toml"
const HOUR := 3600 * Core.SECOND
const ROCK := "auth:/dock/lode/rock"
const GULF := "auth:/dock/gulf/sun"
## A body that no ship can arrive at.
const DUST := "auth:/dock/gulf/dust"
const MINUTE := 60 * Core.SECOND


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
	await _fit_two_pages_more()
	await _jump_to(0, "Anvil", ANVIL)
	await _jump_to(1, "Slip", SLIP)
	for column: int in 2:
		await _choose_the_body_here(column)
	for column: int in 2:
		await _see_the_systems(column)
	for column: int in 2:
		await _see_a_system_and_go_back(column)
		await _choose_rows_without_a_choice(column)
	for column: int in 2:
		await _choose_a_refused_system(column)
		await _choose_a_refused_body_of_a_system(column)
	await _jump_to(0, "Rock", ROCK, "Lode")
	for column: int in 2:
		await _choose_a_system_short_of_fuel(column)
	await _wait_for_the_fuel(0)
	await _save_and_load_in_the_other_system(0)
	await _jump_to_a_generated_system(1)
	await _save_and_load_in_the_other_system(1)
	for column: int in 2:
		await _choose_rows_out_of_date(column)
	await _list_where_no_system_is_in_range()
	await _fly_without_a_drive()
	await _list_where_the_farther_cells_are_too_many()
	await _fit_the_list_of_the_demo()
	if _failed:
		quit(1)
		return
	print("SESSION-OK")
	quit(0)


## Off the ship the page has one line, and choosing it does nothing.
func _see_the_page_on_foot(column: int) -> void:
	await _open_jump(column)
	_expect("%s, on foot: the rows" % _by(column), _rows(), ["The player is not aboard the ship"] as Array[String])
	await _choose_nothing(column, "The player is not aboard")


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


## The other systems, nearest first, each with its distance and what a jump to one of its bodies
## takes by the core's plan, or its reason. One without a body to jump to is not there.
func _see_the_systems(column: int) -> void:
	var by := "%s, the systems" % _by(column)
	var core := _scene.core
	await _open_jump(column)
	var systems: Array[Dictionary] = core.systems_near()
	var want: Array[String] = ["Systems:"]
	var last := 0.0
	var generated := 0
	for system: Dictionary in systems:
		var id: String = system["id"]
		var distance: float = system["distance"]
		_expect("%s: %s is no nearer than the one before" % [by, id], distance >= last, true)
		last = distance
		generated += int(id.begins_with("gen:"))
		want.append(_system_line(system))
	var at := _lines().find("Systems:")
	_see_the_lines(by, at, want)
	_expect("%s: and no line after them" % by, _lines().size(), at + want.size())
	_expect("%s: generated systems are there" % by, generated > 0, true)
	# The drive reaches 15 light years. A system up to 1.25 times that far is there with the core's
	# reason: Edge is 18.6 light years away, and Past 18.9.
	for line: String in ["Lode, 4.90 ly: 1 d 17:24, fuel 5", "Gulf, 4.90 ly: 1 d 17:24, fuel 5", "Edge, 18.60 ly: auth:/dock/edge/sun is 18.60 light years away, and the drive reaches 15"]:
		_expect("%s: %s is there" % [by, line], _lines().has(line.replace(" ", "")), true)
	for name: String in ["Home,", "Bare,", "Past,"]:
		_expect("%s: no system %s" % [by, name], _lines().any(func(line: String) -> bool: return line.begins_with(name)), false)
	_see_the_fit(by)
	await _tap(column, "close")


## The row of a system of `Core.systems_near`, as the page has it.
func _system_line(system: Dictionary) -> String:
	var what := "%s, %.2f ly" % [system["name"], system["distance"]]
	var body: String = system["body"]
	var plan: Variant = _scene.core.jump_plan(body)
	if plan is not Dictionary:
		return "%s: %s" % [what, plan]
	var time: int = plan["time"]
	return "%s: %s, fuel %d" % [what, _clock(time), plan["fuel"]]


## Choosing a system lists its bodies, in the order of the IDs, after a first row that goes back.
func _see_a_system_and_go_back(column: int) -> void:
	var by := "%s, the bodies of Lode" % _by(column)
	var time := _scene.core.time()
	await _open_jump(column)
	await _mark_row(column, "Lode,")
	await _tap(column, "choose")
	_expect("%s: on the page of the jumps" % by, _page_title(), "Jump")
	if _page_title() != "Jump":
		return
	var want: Array[String] = ["< Back", "Fuel: 13", "Bodies of Lode:", "Rock, planet: 1 d 17:24, fuel 5", "Lode Sun, star: 1 d 17:24, fuel 5"]
	_see_the_lines(by, 0, want)
	_expect("%s: and no other" % by, _lines().size(), want.size())
	_see_the_fit(by)
	await _tap(column, "choose")
	_expect("%s: back on the page of the jumps" % by, _page_title(), "Jump")
	_see_the_lines(by + ", after back", 0, ["Fuel: 13", "Bodies here:"])
	await _mark_row(column, "Lode,")
	await _tap(column, "choose")
	await _tap(column, "close")
	await _open_jump(column)
	_see_the_lines(by + ", closed and opened", 0, ["Fuel: 13", "Bodies here:"])
	await _tap(column, "close")
	_expect("%s: nothing is refused" % by, _readout("Refused"), "")
	_expect("%s: no time passes but that of the steps" % by, _scene.core.time() - time < HOUR, true)
	_expect("%s: the player is where they were" % by, _scene.core.player_body(), SLIP)


## Chooses the row of a body, of the system `system` if one is named, and jumps: under the cover the
## place is the core's, the game time and the fuel went by what the row said, and no frame without the
## cover shows the body that was left. The body is chosen by the row `down` of its text, from 0.
func _jump_to(column: int, name: String, body: String, system: String = "", down: int = 0) -> void:
	var core := _scene.core
	var by := "%s, the jump to %s" % [_by(column), name]
	await _open_jump(column)
	if system != "":
		await _mark_row(column, system + ",")
		await _tap(column, "choose")
	var said := await _mark_row(column, name + ",", down)
	await _see_the_jump(column, by, body, said)


## Chooses the marked row of a body, whose line is `said`, and holds what `_jump_to` says of it.
func _see_the_jump(column: int, by: String, body: String, said: String) -> void:
	var core := _scene.core
	var ship: Dictionary = core.ship()
	var fuel: int = ship["fuel"]
	_control(column, "choose", true)
	await physics_frame
	var time := core.time()
	_drawn.clear()
	await physics_frame
	await _watch.drawn
	print("FRAME %d: the cover, %s" % [Engine.get_process_frames(), by])
	_expect("%s: the player is at the body" % by, core.player_body(), body)
	_expect("%s: still aboard" % by, core.aboard(), true)
	_expect("%s: the panel is closed" % by, _scene.panel.visible, false)
	_expect("%s: the cover" % by, _cover_shows(), true)
	_see_the_cover(by, "JUMPING")
	_expect("%s: nothing is refused" % by, _readout("Refused"), "")
	var took := core.time() - time
	ship = core.ship()
	var burnt: int = fuel - ship["fuel"]
	var want := ":%s,fuel%d" % [_clock(took).replace(" ", ""), burnt]
	_expect("%s: the row said what the jump took, %s: %s" % [by, want, said], said.ends_with(want), true)
	await _lift()
	_control(column, "choose", false)
	await _frames(2)
	_see_the_drawn_frames(by)
	_expect("%s: the overlay names the body" % by, _readout("Body"), body)
	_expect("%s: the scene stands at the body" % by, _scene.origin_body, body)
	var flight: Dictionary = core.flight(_scene.origin)
	var radius: float = flight["radius"]
	# The axes that the session works out are those of the fixture's own bodies; a star has no regions.
	var axes := _axes_over(_scene.origin) if body.ends_with("/sun") else _axes(_scene.origin)
	_see_the_globe(by, radius, axes, body.begins_with("auth:"))


## A game that was saved in another system, and loaded after a jump from where it was saved, has the
## player there.
func _save_and_load_in_the_other_system(column: int) -> void:
	var by := "%s, save and load" % _by(column)
	var body := _scene.core.player_body()
	_expect("%s: in another system than at the start" % by, body.begins_with(HOME + "/"), false)
	var place := _scene.core.player_position()
	var ship: Dictionary = _scene.core.ship()
	await _press_for(column, KEY_F5, JOY_BUTTON_START)
	_expect("%s: nothing is refused" % by, _readout("Refused"), "")
	var other := _other_body(body)
	var there: String = other["id"]
	var name_of: String = other["name"]
	_expect("%s: a jump from there" % by, _scene.core.jump_to(there), "ok")
	await _frames(3)
	var core := _scene.core
	await _press_for(column, KEY_F9, JOY_BUTTON_BACK)
	await _frames(3)
	_expect("%s: the game is a new one" % by, _scene.core != core, true)
	_expect("%s: aboard at the body of the save" % by, [_scene.core.aboard(), _scene.core.player_body()], [true, body])
	_expect("%s: where the save had the player" % by, _way(place, _scene.core.player_position()).length() < 1.0, true)
	var loaded: Dictionary = _scene.core.ship()
	_expect("%s: with the fuel of the save, or more" % by, loaded["fuel"] >= ship["fuel"], true)
	_expect("%s: the overlay names the body" % by, _readout("Body"), body)
	await _open_jump(column)
	var start := name_of.replace(" ", "") + ","
	_expect("%s: the page is that of this system" % by, _lines().any(func(line: String) -> bool: return line.begins_with(start)), true)
	await _tap(column, "close")


## Another body of the system of `body`.
func _other_body(body: String) -> Dictionary:
	var bodies: Array[Dictionary] = _scene.core.system_bodies(body.get_base_dir())
	for other: Dictionary in bodies:
		if other["id"] != body:
			return other
	return {}


## The nearest generated system, by its first body, and then another body there. The text of each
## of the two bodies takes two rows, and the second one is chosen.
func _jump_to_a_generated_system(column: int) -> void:
	var systems: Array[Dictionary] = _scene.core.systems_near()
	var generated: Array[Dictionary] = systems.filter(func(system: Dictionary) -> bool: return str(system["id"]).begins_with("gen:"))
	var system: Dictionary = generated[0]
	var id: String = system["id"]
	var bodies: Array[Dictionary] = _scene.core.system_bodies(id)
	var body: Dictionary = bodies[0]
	var name_of: String = body["name"]
	var body_id: String = body["id"]
	var system_name: String = system["name"]
	await _jump_to(column, name_of, body_id, system_name, 1)
	var other := _other_body(body_id)
	var other_name: String = other["name"]
	var other_id: String = other["id"]
	await _jump_to(column, other_name, other_id, "", 1)


## Without a drive the page still lists the bodies of this system, because a jump to one of them
## takes no fuel and needs no drive, and in the place of the systems it has the core's reason.
func _fly_without_a_drive() -> void:
	_scene.start(Core.new_game(ProjectSettings.globalize_path(NO_DRIVE), 1))
	await _frames(2)
	await _take_off_to_jump(0)
	await _open_jump(0)
	var want: Array[String] = [
		"Fuel: 25",
		"Bodies here:",
		"Anvil, moon: 0 d 02:00, fuel 0",
		"Ember, star: 0 d 02:00, fuel 0",
		"Slip, planet: the ship is already at " + SLIP,
		"Systems:",
		"the ship has no jump drive",
	]
	_see_the_lines("without a drive", 0, want)
	_expect("without a drive: and no other line", _lines().size(), want.size())
	await _choose_nothing(0, "no jump drive")
	await _jump_to(0, "Anvil", ANVIL)


## Where the map does not read so far as 1.25 times the range, the page has the systems in the range
## and not the map's reason.
func _list_where_the_farther_cells_are_too_many() -> void:
	_scene.start(Core.new_game(ProjectSettings.globalize_path(WIDE), 1))
	await _frames(2)
	await _take_off_to_jump(0)
	await _open_jump(0)
	var want: Array[String] = ["Systems:", "Lode, 4.90 ly: 1 d 17:24, fuel 5"]
	var at := _lines().find("Systems:")
	_see_the_lines("with small cells", at, want)
	_expect("with small cells: and no other system", _lines().size(), at + want.size())
	await _tap(0, "close")


## Where no system is in range, the heading of the systems stands with nothing after it. A teleport
## aboard takes the ship to such a place.
func _list_where_no_system_is_in_range() -> void:
	var far := PackedFloat64Array([50_000.0, 0.0, 0.0])
	_expect("to a system far from every other", _scene.core.teleport("auth:/dock/far/sun", far), "ok")
	await _frames(3)
	await _open_jump(0)
	var want: Array[String] = ["Systems:"]
	var at := _lines().find("Systems:")
	_see_the_lines("with no system in range", at, want)
	_expect("with no system in range: and no line after it", _lines().size(), at + 1)
	await _tap(0, "close")


## The list of the demo is long, and its generated systems have long names and path IDs. No row is
## wider than the list, and the last one is reached.
func _fit_the_list_of_the_demo() -> void:
	_scene.start(Core.new_game(ProjectSettings.globalize_path(DEMO), 1))
	var core := _scene.core
	var ship: Dictionary = core.ship()
	var body: String = ship["body"]
	var at: PackedFloat64Array = ship["position"]
	_expect("to the ship of the demo", core.teleport(body, at), "ok")
	await _frames(3)
	await _tap(0, "ship")
	await _lift()
	_expect("aboard in the demo", core.aboard(), true)
	await _open_jump(0)
	var systems: Array[Dictionary] = core.systems_near()
	var names := _lines().slice(_lines().find("Systems:") + 1)
	_expect("in the demo, a line for each system: %d" % systems.size(), names.size(), systems.size())
	_expect("and they are many", systems.size() > 40, true)
	_see_the_fit("in the demo")
	var list := _scene.panel.page()
	for i: int in list.item_count:
		_control(0, "down", true)
		await _frames(1)
		_control(0, "down", false)
		await _frames(1)
	_expect("in the demo: the last row is reached", list.get_selected_items(), PackedInt32Array([list.item_count - 1]))
	_see_the_fit("in the demo, at the end of the list")
	await _tap(0, "close")
	await _choose_a_long_system_by_its_second_row(systems)


## A system that the ship can jump to, whose text takes more than one row: its second row lists the
## bodies of the system, as its first one would.
func _choose_a_long_system_by_its_second_row(systems: Array[Dictionary]) -> void:
	var long := systems.filter(func(system: Dictionary) -> bool:
		var body: String = system["body"]
		return _scene.core.jump_plan(body) is Dictionary and _system_line(system).length() > 38
	)
	_expect("in the demo: a system to jump to has a long text", long.size() > 0, true)
	if long.is_empty():
		return
	var name_of: String = long[0]["name"]
	await _open_jump(0)
	await _mark_row(0, name_of + ",", 1)
	await _tap(0, "choose")
	_expect("in the demo, the second row of a system: on the page of the jumps", _page_title(), "Jump")
	var want := ("Bodies of %s:" % name_of).replace(" ", "")
	_expect("in the demo, the second row of a system: its bodies, in %s" % [_lines().slice(0, 3)], _lines().has(want), true)
	await _tap(0, "close")


## Presses the key or the button on a pad for two steps.
func _press_for(column: int, key: Key, button: JoyButton) -> void:
	await physics_frame
	for pressed: bool in [true, false]:
		var event: InputEvent
		if column == 0:
			var press := InputEventKey.new()
			press.physical_keycode = key
			press.keycode = key
			press.pressed = pressed
			event = press
		else:
			var press := InputEventJoypadButton.new()
			press.button_index = button
			press.device = 1
			press.pressed = pressed
			event = press
		_send(event)
		await _frames(2)


## As that of take-off, but a key keeps the device that Godot gives a new one: its own `ui_down`
## hears no other.
func _control(column: int, name: String, pressed: bool) -> void:
	if column != 0:
		super(column, name, pressed)
		return
	var key := InputEventKey.new()
	key.physical_keycode = CONTROLS[name][0]
	key.keycode = CONTROLS[name][0]
	key.pressed = pressed
	_send(key)


func _see_the_drawn_frame() -> void:
	super()
	# Also not the scene of the body that was left.
	_drawn[-1][1] = _drawn[-1][1] and _scene.origin_body == _scene.core.player_body()


## The core refuses the body that the ship is at.
func _choose_the_body_here(column: int) -> void:
	await _open_jump(column)
	await _mark_row(column, "Slip,", column)
	await _see_a_refusal(column, "%s, the body here" % _by(column), "the ship is already at " + SLIP)


## A system out of the range, and one that a full tank does not take the ship to, cannot be chosen:
## choosing it shows the reason and nothing changes.
## Their texts take three rows: by key the first row of each is chosen, on the pad the third one of
## Edge and the second one of Vast.
func _choose_a_refused_system(column: int) -> void:
	for system: Array in [
		["Edge", "auth:/dock/edge/sun is 18.60 light years away, and the drive reaches 15", 2],
		["Vast", "the jump needs 14 units of fuel, and the tank has 13, and never holds so many", 1],
	]:
		var name: String = system[0]
		var reason: String = system[1]
		var down: int = system[2]
		await _open_jump(column)
		await _mark_row(column, name + ",", down * column)
		await _see_a_refusal(column, "%s, %s" % [_by(column), name], reason)


## From Lode, whose jump took 5 of the 13 units, Gulf takes 10. The core's reason says what there is,
## and the binding adds how long a wait gets the tank there: 2 units at 13 in 10 days.
func _choose_a_system_short_of_fuel(column: int) -> void:
	var by := "%s, short of fuel" % _by(column)
	await _open_jump(column)
	var said := await _mark_row(column, "Gulf,", 2 * column)
	var want := "Gulf, 9.80 ly: the jump needs 10 units of fuel, and the tank has 8; it has 10 after a wait of 1 d 12:5"
	_expect("%s: the row: %s" % [by, said], said.begins_with(want.replace(" ", "")), true)
	var reason: Variant = _scene.core.jump_plan(GULF)
	await _see_a_refusal(column, by, str(reason))


## The wait that the reason states is long enough, and a minute less is not. The live steps stop, so
## that no time passes between the reading and the waits.
func _wait_for_the_fuel(column: int) -> void:
	var by := "%s, the wait" % _by(column)
	var core := _scene.core
	await _open_jump(column)
	var said := await _mark_row(column, "Gulf,")
	await _tap(column, "close")
	_scene.set_physics_process(false)
	var reason := str(core.jump_plan(GULF))
	var wait := _wait_of(reason.replace(" ", "")) * MINUTE
	_expect("%s: a wait is stated: %s, on the row %s" % [by, reason, said], wait > 0 and said.contains("waitof"), true)
	_expect("%s: to a minute before" % by, core.wait(wait - MINUTE), "ok")
	_expect("%s: still too little" % by, core.jump_plan(GULF) is String, true)
	_expect("%s: the last minute" % by, core.wait(MINUTE), "ok")
	_expect("%s: enough" % by, core.jump_plan(GULF) is Dictionary, true)
	_scene.set_physics_process(true)
	await _open_jump(column)
	said = await _mark_row(column, "Gulf,")
	_expect("%s: the row then: %s" % [by, said], said.ends_with(",fuel10"), true)
	await _tap(column, "close")


## The minutes of the wait that a reason states, in a text without spaces; 0 if it states none.
func _wait_of(text: String) -> int:
	var stated := text.get_slice("waitof", 1) if text.contains("waitof") else ""
	return stated.get_slice("d", 0).to_int() * 1440 + stated.get_slice("d", 1).get_slice(":", 0).to_int() * 60 + stated.get_slice(":", 1).to_int()


## Game time goes on while the panel is open, and the rows stay as the panel filled them. A choice
## asks the core anew.
func _choose_rows_out_of_date(column: int) -> void:
	_scene.start(Core.new_game(ProjectSettings.globalize_path(JUMP), 1))
	await _frames(2)
	await _take_off_to_jump(column)
	await _jump_to(column, "Rock", ROCK, "Lode")
	var by := "%s, out of date" % _by(column)
	var core := _scene.core
	await _open_jump(column)
	var said := await _mark_row(column, "Gulf,")
	var rows := _rows()
	var time := core.time()
	await _frames(60)
	_expect("%s: time goes on under the panel" % by, core.time() - time, 60 * STEP)
	_expect("%s: and an hour more" % by, core.wait(HOUR), "ok")
	_expect("%s: the rows stay" % by, _rows(), rows)
	# Still too little fuel: the choice shows the reason of now.
	await _tap(column, "choose")
	var now := _lines()[0]
	_expect("%s: a wait shorter by the hour: %s, the row said %s" % [by, now, said], _wait_of(now) > 0 and _wait_of(said) - _wait_of(now) >= 60, true)
	await _mark_row(column, "Gulf,")
	rows = _rows()
	_expect("%s: until the tank is full" % by, core.wait(240 * HOUR), "ok")
	_expect("%s: the rows stay, with the fuel and the refusal of before" % by, [_rows(), rows.has("Fuel: 8")], [rows, true])
	_expect("%s: which are no longer so" % by, [core.ship()["fuel"], core.jump_plan(GULF) is Dictionary], [13, true])
	# Allowed by now: the row that still refuses lists the bodies.
	await _tap(column, "choose")
	_see_the_lines(by + ", allowed by now", 0, ["< Back", "Fuel: 13", "Bodies of Gulf:"])
	_expect("%s: nothing is refused" % by, _readout("Refused"), "")
	# The time and the fuel of a jump are not out of date.
	said = await _mark_row(column, "Gulf Sun,")
	_expect("%s: a day more" % by, core.wait(24 * HOUR), "ok")
	await _see_the_jump(column, by + ", the jump a day later", GULF, said)


## A body that the core refuses, chosen from the list of another system: the page opens again on its
## first list, with the reason in its first rows.
func _choose_a_refused_body_of_a_system(column: int) -> void:
	await _open_jump(column)
	await _mark_row(column, "Gulf,")
	await _tap(column, "choose")
	await _mark_row(column, "Gulf Dust,", column)
	await _see_a_refusal(column, "%s, Gulf Dust" % _by(column), DUST + " has no gm")


## The rows that have no choice: the fuel, the headings, and the reason of a refusal, of that both
## of its rows.
func _choose_rows_without_a_choice(column: int) -> void:
	for text: String in ["Fuel:", "Bodies here:", "Systems:"]:
		await _open_jump(column)
		await _choose_nothing(column, text)
	for text: String in ["Fuel:", "Bodies of Lode:"]:
		await _open_jump(column)
		await _mark_row(column, "Lode,")
		await _tap(column, "choose")
		await _choose_nothing(column, text)
	for down: int in 2:
		await _open_jump(column)
		await _mark_row(column, "Slip,")
		await _tap(column, "choose")
		await _choose_nothing(column, "the ship is", down)


## Chooses a row of the open page that has no choice: the panel closes, as on every choice, and
## nothing else happens.
func _choose_nothing(column: int, text: String, down: int = 0) -> void:
	var by := "%s, choosing row %d of \"%s\"" % [_by(column), down, text]
	var core := _scene.core
	await _mark_row(column, text, down)
	var body := core.player_body()
	var ship: Dictionary = core.ship()
	var refused := _readout("Refused")
	var time := core.time()
	await _tap(column, "choose")
	_expect("%s: the panel is closed" % by, _page_title(), "")
	_expect("%s: no cover" % by, _cover_shows(), false)
	_expect("%s: only the steps pass" % by, core.time() - time, TAP)
	_expect("%s: nothing more is refused" % by, _readout("Refused"), refused)
	_expect("%s: the player is at the same body" % by, core.player_body(), body)
	_expect("%s: the ship is as it was" % by, core.ship(), ship)


## Chooses the marked row, which is refused: the panel is open again on the first list of the page,
## with the reason in its first rows, the overlay has it, and nothing changed. The next opening does
## not have it.
func _see_a_refusal(column: int, by: String, reason: String) -> void:
	var core := _scene.core
	var body := core.player_body()
	var place := core.player_position()
	var ship: Dictionary = core.ship()
	var time := core.time()
	await _tap(column, "choose")
	_expect("%s: the panel is open on the page of the jumps" % by, _page_title(), "Jump")
	if _page_title() != "Jump":
		return
	_see_the_lines(by, 0, [reason, "Fuel: %d" % ship["fuel"], "Bodies here:"])
	_see_the_fit(by)
	_expect("%s: the reason in the overlay" % by, _readout("Refused"), reason)
	_expect("%s: no cover" % by, _cover_shows(), false)
	_expect("%s: only the steps pass" % by, core.time() - time, TAP)
	_expect("%s: the player stands" % by, [core.player_body(), core.player_position()], [body, place])
	_expect("%s: the ship is as it was" % by, core.ship(), ship)
	await _tap(column, "close")
	await _open_jump(column)
	_expect("%s: opened again, the reason is gone" % by, _lines()[0] == reason.replace(" ", ""), false)
	await _tap(column, "close")


## Moves the mark to the first row that has `text`, or `down` rows below it, which its text takes
## too. Gives the line.
func _mark_row(column: int, text: String, down: int = 0) -> String:
	var rows := _rows()
	for i: int in rows.size():
		if rows[i].contains(text):
			for row: String in rows.slice(i + 1, i + down + 1):
				_expect("\"%s\" goes on in the row \"%s\"" % [text, row], row.begins_with("  "), true)
			for step: int in i + down:
				await _tap(column, "down")
			var start := rows[i].replace(" ", "")
			for line: String in _lines():
				if line.begins_with(start):
					return line
	_expect("a row has \"%s\": %s" % [text, rows], false, true)
	return ""


## A game time, or a length of it, as a row of the page has it.
func _clock(units: int) -> String:
	@warning_ignore("integer_division")
	var minutes := units / Core.SECOND / 60
	@warning_ignore("integer_division")
	return "%d d %02d:%02d" % [minutes / 1440, minutes / 60 % 24, minutes % 60]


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


## Aboard the panel has room for two pages more than it has: "Skills" and "Refit" are to come (#324,
## #326).
func _fit_two_pages_more() -> void:
	var tabs := _scene.panel.tabs
	var added: Array[Node] = []
	for title: String in ["Skills", "Refit"]:
		var more := PagedPanel.Page.new()
		more.name = title
		tabs.add_child(more)
		added.append(more)
	await _tap(0, "panel")
	var titles := range(tabs.get_tab_count()).map(func(i: int) -> String: return tabs.get_tab_title(i))
	_expect("with two pages more: the titles", titles, ["Travel", "Saves", "Sleep", "Trips", "Jump", "Landing", "Skills", "Refit"])
	_see_the_page("with two pages more")
	await _tap(0, "close")
	for more: Node in added:
		tabs.remove_child(more)
		more.free()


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
