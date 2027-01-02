## Changing the modules of the ship from the client (ADR 0016, D16): the page "Ship" of the panel, by
## key and by pad, what it says of each change, and the ship's node after it. It plays in the setting of
## `godot/tests/fixtures/refit/`, whose numbers the lines here are worked out from by hand, and on the
## demo. It extends the session of the jumps for the controls, the panel and its rows. No
## narrator.toml is beside the setting (ADR 0016, M6).
extends "res://tests/session_jump.gd"

const REFIT := "res://tests/fixtures/refit/setting.toml"
## A setting whose game has no ship.
const NO_SHIP := "res://tests/fixtures/wildlife/setting.toml"
const SKIFF := "auth:/dock/skiff"
const HERE := "auth:/dock/home/slip"
const DOCK := "auth:/dock/home/slip/r0-32-32/dock"
const WILD := "auth:/dock/home/slip/r0-40-32/quay"
## How much shorter than its module a box of the kit is along the ship, in metres.
const SEAM := 0.1

## The first list of the page for the ship as the fixture has it.
const BAYS: Array[String] = [
	"Money: 100",
	"Mass 2500 kg, thrust 30000 N",
	"Fuel capacity 25, range none",
	"Bay 1: Cockpit",
	"Bay 2: Tank",
	"Bay 3: Engine",
	"Bay 4: empty",
]
## What the page says of bay 3 at the ship: the rows of each option are one line here. The hull has
## 1000 kg, and a ship lifts off with 3 m/s² of thrust over its mass.
const THIRD: Array[String] = [
	"< Back",
	"Money: 100",
	"Mass 2500 kg, thrust 30000 N",
	"Fuel capacity 25, range none",
	"Bay 3: Engine",
	"Ballast, price 1 pay 1, get 10, money 109 mass 22000 kg, thrust 0 N fuel capacity 25, range none WARNING: could not take off here",
	"Cockpit, price 5: the module cockpit does not join behind the module tank",
	"Drive, price 8 pay 8, get 10, money 102 mass 2500 kg, thrust 0 N fuel capacity 25, range 15.0 ly WARNING: could not take off here",
	"Engine, price 10: the bay has the module engine already",
	"Gilded tank, price 1000: the player cannot pay for the module gilded",
	"Heavy engine, price 20 pay 20, get 10, money 90 mass 3500 kg, thrust 60000 N fuel capacity 25, range none",
	"Tank, price 3 pay 3, get 10, money 107 mass 2500 kg, thrust 0 N fuel capacity 50, range none WARNING: could not take off here",
	"Take it out pay 0, get 10, money 110 mass 2000 kg, thrust 0 N fuel capacity 25, range none WARNING: could not take off here",
]


func _initialize() -> void:
	if DirAccess.dir_exists_absolute("user://saves"):
		print("user://saves is there, so this session does not run")
		quit(1)
		return
	var main_scene: PackedScene = load("res://main.tscn")
	_scene = main_scene.instantiate()
	_scene.setting = ProjectSettings.globalize_path(REFIT)
	# Beside the fixture, so that no key pressed in a window writes over a save of the demo.
	_scene.save_file = "user://dock/refit.jsonl"
	root.add_child(_scene)
	if not _scene.is_node_ready():
		await _scene.ready
	await physics_frame
	# A member of the session of take-off, which is leaked outside the tree. Nothing here asks it.
	root.add_child(_watch)
	_expect("no narrator.toml is beside the setting", FileAccess.file_exists(ProjectSettings.globalize_path(REFIT).get_base_dir().path_join("narrator.toml")), false)
	for column: int in 2:
		await _see_the_refusals_away_from_the_ship(column)
		await _see_the_numbers(column)
		await _swap_add_and_take_out(column)
	await _see_the_refusals_of_the_place()
	await _refuse_a_bay_that_is_none()
	await _see_no_empty_bay_in_a_full_ship()
	await _see_no_empty_bay_without_the_ship_record()
	await _see_no_ship()
	await _fit_the_page_of_the_demo()
	if _failed:
		quit(1)
		return
	print("SESSION-OK")
	quit(0)


## A game of the fixture, whose player starts far from the ship.
func _start() -> void:
	_scene.start(Core.new_game(ProjectSettings.globalize_path(REFIT), 1))
	await _frames(3)


func _to_the_ship() -> void:
	var ship: Dictionary = _scene.core.ship()
	var at: PackedFloat64Array = ship["position"]
	_expect("to the ship", _scene.core.teleport(HERE, at), "ok")
	await _frames(3)


## Away from the ship the bays are listed, and each change has the core's reason. Choosing one shows
## it and changes nothing.
func _see_the_refusals_away_from_the_ship(column: int) -> void:
	var by := "%s, away from the ship" % _by(column)
	await _start()
	await _open_ship(column)
	_see_the_lines(by, 0, BAYS)
	_expect("%s: and no other line" % by, _lines().size(), BAYS.size())
	_see_the_fit(by)
	await _choose_row(column, "Bay 3:")
	var reason := "the ship is more than 15 m away"
	_see_the_lines(by + ", bay 3", 4, ["Bay 3: Engine", "Ballast, price 1: " + reason, "Cockpit, price 5: " + reason])
	_see_the_fit(by + ", bay 3")
	await _see_a_refused_choice(column, by, "Heavy engine,", reason)


## The first list and that of a bay, with the core's numbers. A header row does nothing, and "< Back"
## goes back.
func _see_the_numbers(column: int) -> void:
	var by := "%s, at the ship" % _by(column)
	await _to_the_ship()
	await _open_ship(column)
	_see_the_lines(by, 0, BAYS)
	await _choose_row(column, "Bay 3:")
	_expect("%s: on the page of the ship" % by, _page_title(), "Ship")
	_see_the_lines(by + ", bay 3", 0, THIRD)
	_expect("%s: and no other line" % by, _lines().size(), THIRD.size())
	_see_the_fit(by + ", bay 3")
	await _choose_row(column, "< Back")
	_see_the_lines(by + ", back", 0, BAYS)
	_expect("%s: back, and no other line" % by, _lines().size(), BAYS.size())
	for text: String in ["Money:", "Mass"]:
		await _choose_nothing(column, text)
		await _open_ship(column)
	await _choose_row(column, "Bay 3:")
	await _choose_nothing(column, "Bay 3:")


## Puts a module in the place of another, adds one and takes one out: the ship has the numbers that the
## row said, the mark is on the row of the changed bay, and the ship's node follows.
func _swap_add_and_take_out(column: int) -> void:
	var by := "%s, the changes" % _by(column)
	await _start()
	await _to_the_ship()
	# Another size, so another box. Chosen by the second row of the option.
	await _change(column, "Bay 3:", "Heavy engine,", "Bay 3: Heavy engine", 1)
	_see_the_ship(by + ", the swap", ["cockpit", "tank", "heavy-engine"], 90, 3500.0, 60000.0, 25, "none")
	_see_the_module(by + ", the swap", 2, "Heavy engine", Vector3(3, 3, 6))
	# The last module: its bay is then the empty one. Chosen by the warning, its fifth row.
	await _change(column, "Bay 3:", "Take it out", "Bay 3: empty", 4)
	_see_the_ship(by + ", the last one out", ["cockpit", "tank"], 110, 2000.0, 0.0, 25, "none")
	await _open_ship(column)
	# Two bays are empty now, and only the first takes a module.
	var bays := _lines().filter(func(line: String) -> bool: return line.begins_with("Bay"))
	_expect("%s: one empty bay is listed" % by, bays, ["Bay1:Cockpit", "Bay2:Tank", "Bay3:empty"])
	# Into the empty bay, which has nothing to take out. The drive is chosen by the third row of its option.
	await _choose_row(column, "Bay 3:")
	_expect("%s: nothing to take out of an empty bay" % by, _rows().any(func(row: String) -> bool: return row.begins_with("Take it out")), false)
	await _tap(column, "close")
	await _change(column, "Bay 3:", "Drive,", "Bay 3: Drive", 2)
	_see_the_ship(by + ", added", ["cockpit", "tank", "drive"], 102, 2500.0, 0.0, 25, "15.0 ly")
	# One in the middle: the drive moves forward into its bay, where the mark is.
	await _change(column, "Bay 2:", "Take it out", "Bay 2: Drive")
	_see_the_ship(by + ", the middle one out", ["cockpit", "drive"], 105, 2000.0, 0.0, 0, "15.0 ly")
	_see_the_module(by + ", the middle one out", 1, "Drive", Vector3(3, 3, 3))
	# Refused: nothing changes.
	await _open_ship(column)
	await _choose_row(column, "Bay 2:")
	await _see_a_refused_choice(column, by, "Gilded tank,", "the player cannot pay for the module gilded", 1)
	# The same size, and as many modules as before. Chosen by the fourth row of the option.
	await _change(column, "Bay 2:", "Tank,", "Bay 2: Tank", 3)
	_see_the_ship(by + ", a swap of one size", ["cockpit", "tank"], 110, 2000.0, 0.0, 25, "none")
	_see_the_module(by + ", a swap of one size", 1, "Tank", Vector3(3, 3, 3))


## On the page: the bay that starts with `bay`, and there the option that starts with `option`. The
## panel is then open on the bays, with `marked` marked, and it is closed here. The option is chosen by
## the row `down` of its text, from 0.
func _change(column: int, bay: String, option: String, marked: String, down: int = 0) -> void:
	var by := "%s, %s in %s" % [_by(column), option, bay]
	await _open_ship(column)
	await _choose_row(column, bay)
	await _mark_start(column, option, down)
	var start := option.replace(" ", "")
	var said := _lines().filter(func(line: String) -> bool: return line.begins_with(start))
	var time := _scene.core.time()
	await _tap(column, "choose")
	_expect("%s: the panel is open on the page of the ship" % by, _page_title(), "Ship")
	_expect("%s: on the list of the bays" % by, _rows()[0].begins_with("Money:"), true)
	var list := _scene.panel.page()
	var mark := list.get_selected_items()
	_expect("%s: the mark" % by, _rows()[mark[0]] if not mark.is_empty() else "", marked)
	_expect("%s: nothing is refused" % by, _readout("Refused"), "")
	_expect("%s: no cover" % by, _cover_shows(), false)
	_expect("%s: only the steps pass" % by, _scene.core.time() - time, TAP)
	var ship: Dictionary = _scene.core.ship()
	var has := "money%dmass%.0fkg,thrust%.0fNfuelcapacity%d,range%s" % [_scene.core.money(), ship["mass"], ship["thrust"], ship["fuel_capacity"], _range_of(ship).replace(" ", "")]
	_expect("%s: the row said what the ship then has, %s: %s" % [by, has, said], said.size() == 1 and str(said[0]).contains(has), true)
	await _tap(column, "close")


## Chooses an option that the core refuses: the panel opens again on the same bay with the reason in
## its first rows, the overlay has it, and nothing changed.
func _see_a_refused_choice(column: int, by: String, option: String, reason: String, down: int = 0) -> void:
	var core := _scene.core
	var ship: Dictionary = core.ship()
	var money := core.money()
	var bay := _lines().filter(func(line: String) -> bool: return line.begins_with("Bay"))
	await _mark_start(column, option, down)
	await _tap(column, "choose")
	_expect("%s, refused: the panel is open on the page of the ship" % by, _page_title(), "Ship")
	_see_the_lines(by + ", refused", 0, [reason, "< Back"])
	_expect("%s, refused: the same bay" % by, _lines().filter(func(line: String) -> bool: return line.begins_with("Bay")), bay)
	_see_the_fit(by + ", refused")
	_expect("%s, refused: the reason in the overlay" % by, _readout("Refused"), reason)
	_expect("%s, refused: the ship is as it was" % by, [core.ship(), core.money()], [ship, money])
	await _tap(column, "close")
	await _open_ship(column)
	_expect("%s, refused: opened again, the reason is gone" % by, _lines()[0].begins_with("Money:"), true)
	await _tap(column, "close")


## What the core then says of the ship, and that the first list of the page says the same.
func _see_the_ship(by: String, modules: Array, money: int, mass: float, thrust: float, fuel: int, reach: String) -> void:
	var ship: Dictionary = _scene.core.ship()
	var got: PackedStringArray = ship["modules"]
	_expect("%s: the modules" % by, Array(got), modules)
	_expect("%s: the money" % by, _scene.core.money(), money)
	_expect("%s: the numbers of the ship" % by, [ship["mass"], ship["thrust"], ship["fuel_capacity"], _range_of(ship)], [mass, thrust, fuel, reach])


func _range_of(ship: Dictionary) -> String:
	return "%.1f ly" % ship["jump_range"] if ship.has("jump_range") else "none"


## The child of the ship's node for the module in bay `at` has a box of the size `size` and the name,
## and no other name.
func _see_the_module(by: String, at: int, name: String, size: Vector3) -> void:
	var node: Node3D = _scene.nodes.get(SKIFF)
	var ship: Dictionary = _scene.core.ship()
	var modules: PackedStringArray = ship["modules"]
	_expect("%s: a child of the node for each module" % by, node.get_child_count() if node != null else 0, modules.size())
	if node == null or node.get_child_count() <= at:
		return
	var module: Node3D = node.get_child(at)
	var names: Array = module.find_children("*", "Label3D", true, false).map(func(label: Label3D) -> String: return label.text)
	_expect("%s: the name on the module" % by, names, [name])
	var box := AABB()
	var parts := module.find_children("*", "MeshInstance3D", true, false)
	for i: int in parts.size():
		var part: MeshInstance3D = parts[i]
		var drawn := module.global_transform.affine_inverse() * part.global_transform * part.get_aabb()
		box = drawn if i == 0 else box.merge(drawn)
	var want := size - Vector3(0, 0, SEAM)
	_expect("%s: the box of the module, %s" % [by, box], box.is_equal_approx(AABB(Vector3(-want.x / 2, 0, -want.z / 2), want)), true)


## Aboard, and landed where there is no settlement, each change has the core's reason.
func _see_the_refusals_of_the_place() -> void:
	await _start()
	await _to_the_ship()
	_expect("off", _scene.core.take_off(), "ok")
	await _frames(3)
	await _open_ship(0)
	await _choose_row(0, "Bay 3:")
	await _see_a_refused_choice(0, "aboard", "Heavy engine,", "the player is aboard the ship")
	_expect("to the quay", _scene.core.land(WILD), "ok")
	await _frames(3)
	await _open_ship(0)
	await _choose_row(0, "Bay 3:")
	await _see_a_refused_choice(0, "at the quay", "Heavy engine,", "the ship is at no settlement")


## The binding refuses a number that no bay has, and changes nothing.
func _refuse_a_bay_that_is_none() -> void:
	await _start()
	await _to_the_ship()
	var core := _scene.core
	var ship: Dictionary = core.ship()
	var plan: Variant = core.refit_plan(-1, "tank")
	_expect("a bay below 0: the plan", str(plan), "the ship has no bay -1 to change")
	_expect("a bay below 0: the refit", core.refit(-1, "tank"), "the ship has no bay -1 to change")
	_expect("a bay below 0: nothing changed", core.ship(), ship)
	_expect("the module kinds of the setting", core.module_kinds().map(func(kind: Dictionary) -> Array: return [kind["id"], kind["name"], kind["price"]]), [
		["ballast", "Ballast", 1], ["cockpit", "Cockpit", 5], ["drive", "Drive", 8], ["engine", "Engine", 10],
		["gilded", "Gilded tank", 1000], ["heavy-engine", "Heavy engine", 20], ["tank", "Tank", 3],
	])


## With a module in each of its four bays the page lists no empty one.
func _see_no_empty_bay_in_a_full_ship() -> void:
	await _start()
	await _to_the_ship()
	_expect("a drive for the engine", _scene.core.refit(2, "drive"), "ok")
	_expect("and an engine behind it", _scene.core.refit(3, "engine"), "ok")
	await _open_ship(0)
	var rows := _lines().filter(func(line: String) -> bool: return line.begins_with("Bay"))
	_expect("with four modules: the bays", rows, ["Bay1:Cockpit", "Bay2:Tank", "Bay3:Drive", "Bay4:Engine"])
	await _tap(0, "close")


## A save loaded where no pack has the record of the ship: its modules are listed, and no empty bay.
func _see_no_empty_bay_without_the_ship_record() -> void:
	await _start()
	var save := ProjectSettings.globalize_path("user://dock/gone.jsonl")
	await _to_the_ship()
	_expect("a change, so that the save has the ship", _scene.core.refit(2, "heavy-engine"), "ok")
	_expect("saved", _scene.core.save(save), "ok")
	var from := REFIT.get_base_dir()
	var world := FileAccess.get_file_as_string(from + "/pack/records/world.toml")
	var at := world.find("[[ship]]")
	world = world.left(at) + world.substr(world.find("[[module_kind]]", at))
	for file: Array in [
		["setting.toml", FileAccess.get_file_as_string(REFIT)],
		["pack/pack.toml", FileAccess.get_file_as_string(from + "/pack/pack.toml")],
		["pack/records/world.toml", world],
	]:
		var name: String = file[0]
		var text: String = file[1]
		var path := "user://dock/gone/" + name
		DirAccess.make_dir_recursive_absolute(path.get_base_dir())
		FileAccess.open(path, FileAccess.WRITE).store_string(text)
	_scene.start(Core.load(ProjectSettings.globalize_path("user://dock/gone/setting.toml"), save))
	await _frames(3)
	await _open_ship(0)
	var rows := _lines().filter(func(line: String) -> bool: return line.begins_with("Bay"))
	_expect("without the record of the ship: the bays", rows, ["Bay1:Cockpit", "Bay2:Tank", "Bay3:Heavyengine"])
	await _tap(0, "close")


func _see_no_ship() -> void:
	_scene.start(Core.new_game(ProjectSettings.globalize_path(NO_SHIP), 1))
	await _frames(3)
	await _open_ship(0)
	_expect("without a ship: the rows", _rows(), ["There is no ship"] as Array[String])
	await _tap(0, "close")


## The demo's lists, whose bay is long: no row is wider than the list, and the last one is reached.
func _fit_the_page_of_the_demo() -> void:
	_scene.start(Core.new_game(ProjectSettings.globalize_path(DEMO), 1))
	await _frames(3)
	var core := _scene.core
	var ship: Dictionary = core.ship()
	var body: String = ship["body"]
	var at: PackedFloat64Array = ship["position"]
	_expect("to the ship of the demo", core.teleport(body, at), "ok")
	await _frames(3)
	await _open_ship(0)
	_see_the_fit("in the demo")
	await _choose_row(0, "Bay 5:")
	_see_the_fit("in the demo, bay 5")
	var list := _scene.panel.page()
	for i: int in list.item_count:
		await _tap(0, "down")
	_expect("in the demo: the last row is reached", list.get_selected_items(), PackedInt32Array([list.item_count - 1]))
	_expect("in the demo: the last option takes a module out", _lines()[-1].begins_with("Takeitout"), true)
	_see_the_fit("in the demo, at the end of the list")
	await _tap(0, "close")


func _open_ship(column: int) -> void:
	await _tap(column, "panel")
	for i: int in _scene.panel.tabs.get_tab_count():
		if _page_title() == "Ship":
			break
		await _tap(column, "right")
	_expect("the page of the ship", _page_title(), "Ship")


func _choose_row(column: int, text: String) -> void:
	await _mark_start(column, text)
	await _tap(column, "choose")


## Moves the mark, which is on the first row, to the first row that starts with `text`, or `down` rows
## below it, which its text takes too.
func _mark_start(column: int, text: String, down: int = 0) -> void:
	var rows := _rows()
	for i: int in rows.size():
		if rows[i].begins_with(text):
			for row: String in rows.slice(i + 1, i + down + 1):
				_expect("\"%s\" goes on in the row \"%s\"" % [text, row], row.begins_with("  "), true)
			for step: int in i + down:
				await _tap(column, "down")
			return
	_expect("a row starts with \"%s\": %s" % [text, rows], false, true)
