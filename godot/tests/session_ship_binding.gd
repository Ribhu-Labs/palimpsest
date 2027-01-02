## The binding of the ship and its flight (#302), and the sky, the view and the ground at any
## height, on a generated body and at a body without regions. What the binding answers is compared
## with what the records of the fixture say, with what another query of the core gives and with places
## that this script works out itself from the axes of ADR 0007, D1. On a generated planet it reads
## the axes off the places that the binding gives.
extends "res://tests/client_session.gd"

const SETTING := "res://tests/fixtures/ship/setting.toml"
const SLIP := "auth:/dock/home/slip"
const ANVIL := "auth:/dock/home/anvil"
const EMBER := "auth:/dock/home/ember"
const BERTH := "auth:/dock/home/slip/r0-32-32/berth"
const QUAY := "auth:/dock/home/slip/r0-40-32/quay"
const SLAB := "auth:/dock/home/anvil/r0-32-32/slab"
const SHIP := "auth:/dock/skiff"
## The generated system of the cell at a corner of the realm.
const SYSTEM := "gen:/dock/s0-0"
## The radius of the planet and of the star, as their records have them.
const RADIUS := 100_000.0
const STAR_RADIUS := 40_000.0
## How many regions the planet has along a side of a face.
const GRID := 64
## 30 game minutes, in time units.
const SEQUENCE := 1800 * Core.SECOND

## What `teleport` takes to put a player on foot on the ground of any body: far below it, where one
## step lifts them onto it. The gravity on foot is the same at every height.
const DEEP := 1000.0

## The records of a ship on the body `base` of the games that this session writes (`_game_of`).
const BASE_SHIP := """
site = [{ id = "auth:/bare/sun/base/r0-32-32/pad", name = "Pad", kind = "wild", position = [0.5, 0.5] }]
ship = [{ id = "auth:/bare/skiff", name = "Skiff", site = "auth:/bare/sun/base/r0-32-32/pad", position = [0.0, 0.0], mass = 1_000.0, bays = 1, modules = ["engine"] }]
module_kind = [{ id = "engine", name = "Engine", role = "engine", mass = 100.0, price = 1, size = [1, 1, 1], joins = ["front", "back"], thrust = 30_000.0 }]
"""


func _initialize() -> void:
	var main_scene: PackedScene = load("res://main.tscn")
	_scene = main_scene.instantiate()
	_scene.setting = ProjectSettings.globalize_path(SETTING)
	# It would give the ship the input of the controls over the input of this session.
	_scene.get_node("Features/Flight").free()
	root.add_child(_scene)
	if not _scene.is_node_ready():
		await _scene.ready
	_check_on_foot()
	await _take_off()
	await _fly()
	_answer_high_above()
	await _land_at_the_quay()
	_answer_over_a_heavy_body()
	await _answer_at_a_star()
	_answer_on_a_generated_body()
	_answer_without_a_ship()
	_refuse_the_dead()
	_say_why_without_a_region()
	if _failed:
		quit(1)
		return
	print("SESSION-OK")
	quit(0)


func _check_on_foot() -> void:
	var core := _scene.core
	var here := core.player_position()
	_expect("nobody is aboard at the start", core.aboard(), false)
	_expect("there is no flight on foot", core.flight(here), {})
	var ship: Dictionary = core.ship()
	_expect("the ship is that of the record", ship["id"], SHIP)
	_expect("the ship is on the planet", ship["body"], SLIP)
	_expect("the ship stands at the berth", ship["site"], BERTH)
	_expect("the ship has the modules of the record", ship["modules"], PackedStringArray(["engine", "tank"]))
	_expect("the tank of the ship is full", ship["fuel"], 25)
	var kinds := core.entity_kinds()
	_expect("the ship is a kind of entity of the setting", kinds.has("ship"), true)
	var vehicles := Array(kinds).filter(func(kind: String) -> bool: return kind.begins_with("vehicle/"))
	_expect("the vehicles of the generated lines are kinds of entities of the setting", vehicles, ["vehicle/tram", "vehicle/train", "vehicle/bus"])
	_expect("a take-off from far off is refused", core.take_off(), "the ship is more than 15 m away")
	_expect("a landing on foot is refused", core.land(BERTH), "the player is not aboard the ship")
	_expect("a refused command passes no time", core.time(), 0)
	_expect("no place from the centre of the body", core.player_place(PackedFloat64Array([0.0, 0.0, 0.0])), "the origin is in no region of the player's body")


## A take-off from beside the ship.
func _take_off() -> void:
	var core := _scene.core
	var stood: Dictionary = core.ship()
	var at: PackedFloat64Array = stood["position"]
	_expect("to the ship", core.teleport(SLIP, at), "ok")
	var before := core.time()
	_expect("the take-off", core.take_off(), "ok")
	_expect("the take-off passes 30 game minutes", core.time() - before, SEQUENCE)
	_expect("the player is aboard", core.aboard(), true)
	_expect("a second take-off is refused", core.take_off(), "the player is aboard the ship")
	var ship: Dictionary = core.ship()
	_expect("the ship that is flown stands at no site", ship["site"], "")
	_expect("the ship is where the player is", ship["position"], core.player_position())
	_expect("the ship is above where it stood", _length(core.player_position()) > _length(at) + 1000.0, true)
	await process_frame

	var origin := _scene.origin
	var flight: Dictionary = core.flight(origin)
	_expect("the readout has the body", flight["body"], SLIP)
	_expect("the readout has the kind of the body", flight["kind"], "planet")
	_expect("the readout has the radius of the body", flight["radius"], RADIUS)
	_expect("assistance is on", flight["assistance"], true)
	var velocity: Vector3 = flight["velocity"]
	_expect("the ship is at rest after a take-off", velocity, Vector3.ZERO)
	# The ground straight under the ship, as the patch has it from the ship's own place.
	var under: PackedVector3Array = core.ground(core.player_position(), PackedFloat64Array([0.0]))
	var height: float = flight["height"]
	_expect("the height is down to the ground", absf(height + under[0].y) < 0.1, true)
	_expect("the height is above the floor", height > 0.02 * RADIUS, true)
	# A place that is no number has no ground, and the one place left has.
	var here := core.player_position()
	_expect("no patch where only some places have ground", core.ground(here, PackedFloat64Array([0.0, NAN])), PackedVector3Array())
	# The ground is near the body, so from far enough it is out of the 32 bits of a `Vector3`.
	var far: PackedVector3Array = core.ground(_toward(here, 1.0e30), PackedFloat64Array([0.0]))
	_expect("a patch from very far", far.size(), 1)
	_expect("no patch too far for a Vector3", core.ground(_toward(here, 1.0e39), PackedFloat64Array([0.0])), PackedVector3Array())
	var up := _axes(origin) * _unit(core.player_position())
	var top := _attitude(flight).y
	_expect("the top of the level ship points away from the body", top.distance_to(up) < 1e-4, true)
	var near := _entity(core.nearby(200.0, origin), SHIP)
	_expect("the ship is near, with the kind of a ship", near.get("kind"), "ship")
	_expect("the attitude is the turn of the ship as an entity", flight["attitude"], near.get("turn"))


## Flight input for a number of physics frames, along and about each axis of the ship.
func _fly() -> void:
	var core := _scene.core
	var rest := core.player_position()
	# `_steps` counts from a physics frame, and the take-off ended in another frame.
	await physics_frame
	for axis: Array in [["right", Vector3(1, 0, 0)], ["forward", Vector3(0, 1, 0)], ["up", Vector3(0, 0, 1)]]:
		var name: String = axis[0]
		var thrust: Vector3 = axis[1]
		_expect("the ship is brought to rest", core.teleport(SLIP, rest), "ok")
		core.set_flight_input(thrust, Vector3.ZERO, true)
		var own := _attitude(_flight(_scene.origin))
		await _steps(60)
		var velocity := await _check_velocity("thrust " + name)
		# The node of a ship has its front at +Z and its left at +X.
		var way := Vector3(-own.x.dot(velocity), own.z.dot(velocity), own.y.dot(velocity))
		_expect("thrust %s moves the ship %s" % [name, name], way.dot(thrust) > 1.0, true)
		_expect("thrust %s moves it no other way" % name, (way - thrust * way.dot(thrust)).length() < 0.1, true)

	# What each number of the turn does: which axis of the ship it brings towards which.
	for turn: Array in [["lifts the nose", Vector3(1, 0, 0)], ["rolls the top to the right", Vector3(0, 1, 0)], ["turns the nose to the left", Vector3(0, 0, 1)]]:
		var what: String = turn[0]
		var about: Vector3 = turn[1]
		_expect("the ship is brought to rest", core.teleport(SLIP, rest), "ok")
		core.set_flight_input(Vector3.ZERO, about, true)
		var from := _attitude(_flight(_scene.origin))
		await _steps(30)
		var to := _attitude(_flight(_scene.origin))
		var turned: float
		if about.x > 0:
			turned = to.z.dot(from.y)
		elif about.y > 0:
			turned = to.y.dot(-from.x)
		else:
			turned = to.z.dot(from.x)
		# The turn rate is 1 radian a second, so half a second turns by half a radian.
		_expect("a turn " + what, absf(turned - sin(0.5)) < 1e-3, true)

	_expect("the ship is brought to rest", core.teleport(SLIP, rest), "ok")
	core.set_flight_input(Vector3.ZERO, Vector3.ZERO, false)
	await _steps(60)
	var flight: Dictionary = core.flight(_scene.origin)
	_expect("assistance is off", flight["assistance"], false)
	var falling := await _check_velocity("falling")
	_expect("without assistance the ship falls", falling.dot(_axes(_scene.origin) * _unit(rest)) < -0.5, true)
	_expect("a flight from no origin has the reason", core.flight(rest.slice(1)), "a position has three coordinates, not 2")


## The velocity of the readout is the way that the last step went, along the axes of the view.
func _check_velocity(when: String) -> Vector3:
	var core := _scene.core
	await physics_frame
	var from := core.player_position()
	await physics_frame
	var to := core.player_position()
	var flight: Dictionary = core.flight(_scene.origin)
	var velocity: Vector3 = flight["velocity"]
	var went := _axes(_scene.origin) * (_between(from, to) * 60.0)
	_expect(when + ": the velocity is the way of a step", velocity.distance_to(went) < 1e-3, true)
	_expect(when + ": the ship moves", velocity.length() > 0.5, true)
	return velocity


func _answer_high_above() -> void:
	var core := _scene.core
	core.set_flight_input(Vector3.ZERO, Vector3.ZERO, true)
	var high := _toward(core.player_position(), 10.0 * RADIUS)
	_expect("to the ceiling", core.teleport(SLIP, high), "ok")
	var from := _toward(high, 10.0 * RADIUS - 500.0)
	var place: Vector3 = core.player_place(from)
	_expect("the place of the player, high above", place.distance_to(_axes(from) * _between(from, high)) < 1e-3, true)
	_expect("the sky, high above", _kinds_of_sky(core.sky()), {EMBER: "star", ANVIL: "moon"} as Dictionary[String, String])
	_expect("what is near, high above", _entity(core.nearby(200.0, high), SHIP).get("place"), Vector3.ZERO)
	var ground: PackedVector3Array = core.ground(high, PackedFloat64Array([0.0]))
	_expect("the ground, far below", ground.size() == 1 and absf(ground[0].y + 9.0 * RADIUS) < 20.0, true)


func _land_at_the_quay() -> void:
	var core := _scene.core
	var stood := core.player_position()
	var ship: Dictionary = core.ship()
	_expect("over the berth again", core.teleport(SLIP, _toward(stood, 1.1 * RADIUS)), "ok")
	var ids := PackedStringArray()
	var sites: Array[Dictionary] = core.landing_sites()
	for site: Dictionary in sites:
		var id: String = site["id"]
		ids.append(id)
	_expect("the authored sites of the body are landing sites", ids.has(BERTH) and ids.has(QUAY), true)
	_expect("no site of another body is one", ids.has(SLAB), false)
	var sorted := ids.duplicate()
	sorted.sort()
	_expect("the landing sites are in the order of the IDs", ids, sorted)
	var quay := _entry(sites, QUAY)
	_expect("the site has its name", quay.get("name"), "Quay")
	_expect("the site has its kind", quay.get("kind"), "site/wild")
	_expect("a landing at a site of another body is refused", core.land(SLAB), SLAB + " is no site of the body that the ship is at")
	_expect("a landing at what is no path ID is refused", core.land("no path"), core.take("no path"))

	var before := core.time()
	_expect("the landing", core.land(QUAY), "ok")
	_expect("the landing passes 30 game minutes", core.time() - before, SEQUENCE)
	_expect("the player is on foot", core.aboard(), false)
	_expect("there is no flight after the landing", core.flight(core.player_position()), {})
	ship = core.ship()
	_expect("the ship stands at the quay", ship["site"], QUAY)
	_expect("the player stands where the ship does", ship["position"], core.player_position())
	_expect("the ship keeps its fuel", ship["fuel"], 25)
	await process_frame
	var origin := _scene.origin
	var at: PackedFloat64Array = quay["position"]
	var entity := _entity(core.nearby(200.0, origin), QUAY)
	var place: Vector3 = entity.get("place", Vector3.INF)
	_expect("the site is where it is as an entity", place.distance_to(_axes(origin) * _between(origin, at)) < 1e-2, true)
	_expect("the ship landed 50 m from the middle of the site", absf(_between(at, core.player_position()).length() - 50.0) < 1.0, true)


## Aboard over a body that the ship is too heavy for.
func _answer_over_a_heavy_body() -> void:
	var core := _scene.core
	var ship: Dictionary = core.ship()
	var at: PackedFloat64Array = ship["position"]
	_expect("to the ship at the quay", core.teleport(SLIP, at), "ok")
	_expect("off again", core.take_off(), "ok")
	_expect("over the heavy moon", core.teleport(ANVIL, PackedFloat64Array([1.2 * RADIUS, 0.0, 0.0])), "ok")
	_expect("a landing on it is refused", core.land(SLAB), "the ship is too heavy to lift off from " + ANVIL)


## Aboard at the star, which has no regions.
func _answer_at_a_star() -> void:
	var core := _scene.core
	var at := PackedFloat64Array([45_000.0, 3_000.0, 2_000.0])
	_expect("to the star", core.teleport(EMBER, at), "ok")
	await process_frame
	# The view stands over the ship: also from an origin that is 1 km beside it.
	var beside := PackedFloat64Array([at[0], at[1] + 1000.0, at[2]])
	var place: Vector3 = core.player_place(beside)
	_expect("the place of the ship at a star", place.distance_to(_axes_over(at) * _between(beside, at)) < 1e-3, true)
	_expect("the sky at a star", _kinds_of_sky(core.sky()), {SLIP: "planet", ANVIL: "moon"} as Dictionary[String, String])
	var flight: Dictionary = core.flight(at)
	_expect("the readout at a star has the body", flight["body"], EMBER)
	_expect("the readout has the kind of the star", flight["kind"], "star")
	_expect("the readout has the radius of the star", flight["radius"], STAR_RADIUS)
	var height: float = flight["height"]
	_expect("the radius is the ground there", absf(height - (_length(at) - STAR_RADIUS)) < 1e-6, true)
	_expect("the level ship has its top away from the star", _attitude(flight).y.distance_to(Vector3.UP) < 1e-4, true)
	var near := _entity(core.nearby(200.0, at), SHIP)
	_expect("the ship is near at a star", near.get("place"), Vector3.ZERO)
	_expect("and it is turned as the readout has it", near.get("turn"), flight["attitude"])
	_expect("there is no ground at a star", core.ground(at, _scene.terrain.offsets), PackedVector3Array())
	_expect("there is gravity at a star", core.gravity() is float, true)

	core.set_flight_input(Vector3(0, 1, 0), Vector3.ZERO, true)
	await physics_frame
	await _steps(60)
	await physics_frame
	var from := core.player_position()
	await physics_frame
	var to := core.player_position()
	flight = core.flight(to)
	var velocity: Vector3 = flight["velocity"]
	_expect("the velocity at a star is the way of a step", velocity.distance_to(_axes_over(to) * (_between(from, to) * 60.0)) < 1e-3, true)
	_expect("the ship flies at a star", velocity.length() > 0.5, true)
	await process_frame
	for caption: String in ["Ground", "Near", "Sky", "Step"]:
		_expect("the client has all answers at a star: the line " + caption, _readout(caption), "")
	core.set_flight_input(Vector3.ZERO, Vector3.ZERO, true)


## The star and a planet of a generated system, aboard.
func _answer_on_a_generated_body() -> void:
	var core := _scene.core
	_scene.set_physics_process(false)
	_scene.set_process(false)
	var star := SYSTEM + "/star"
	_expect("to the generated star", core.teleport(star, PackedFloat64Array([3.0e9, 0.0, 0.0])), "ok")
	var at := core.player_position()
	_expect("the place at a generated star", core.player_place(at), Vector3.ZERO)
	var flight: Dictionary = core.flight(at)
	_expect("the readout has the generated star", [flight["body"], flight["kind"]], [star, "star"])
	_expect("there is no ground at a generated star", core.ground(at, PackedFloat64Array([0.0])), PackedVector3Array())
	_expect("the ship is near at a generated star", _entity(core.nearby(200.0, at), SHIP).has("turn"), true)
	var kinds := _kinds_of_sky(core.sky())
	_expect_kinds_of_slots(kinds)

	# The planet of the first slot that the system has.
	var planet := ""
	for id: String in kinds:
		if kinds[id] == "planet":
			planet = id
			break
	_expect("the system has a planet", planet != "", true)
	_expect("to the generated planet", core.teleport(planet, PackedFloat64Array([1.0e9, 1.0e8, 1.0e8])), "ok")
	flight = core.flight(core.player_position())
	_expect("the readout has the generated planet", [flight["body"], flight["kind"]], [planet, "planet"])
	var radius: float = flight["radius"]
	# A flown ship stops at its floor, 2 percent of the radius above the ground. A step lifts it
	# there from just below. The hills of the setting are 10 m high.
	var floor_height := 0.02 * radius
	var below := radius + floor_height - 30.0
	_expect("to just below the floor", core.teleport(planet, _toward(core.player_position(), below)), "ok")
	_expect("a step", core.step(), "ok")
	var here := core.player_position()
	_expect("the radius of the readout is that of the ground", absf(_length(here) - floor_height - radius) < 20.0, true)
	var sky := _kinds_of_sky(core.sky())
	_expect_kinds_of_slots(sky)
	_expect("the sky of the planet has its star", sky.get(star), "star")
	_expect("the sky leaves the body of the player out", sky.has(planet), false)

	var offsets := PackedFloat64Array([-300.0, 0.0, 300.0])
	var origin := here
	var place: Vector3 = core.player_place(_moved(origin, Vector3(100, 0, 0)))
	_expect("the player's place on a generated planet, from 100 m beside", absf(place.length() - 100.0) < 1e-2, true)
	var ground: PackedVector3Array = core.ground(origin, offsets)
	_expect("a patch of ground on a generated planet", ground.size(), 9)
	if ground.size() != 9:
		return
	# The regions of a generated planet are not known here, so its axes are read off the places.
	var axes := _axes_seen(origin)
	for i: int in ground.size():
		var vertex := ground[i]
		var there := _moved(origin, axes.transposed() * vertex)
		# Straight under the place of the grid at the height of the origin.
		var asked := _moved(origin, axes.transposed() * Vector3(offsets[i % 3], 0, -offsets[i / 3]))
		_expect("vertex %d is at its place of the grid" % i, _angle(asked, there) * radius < 1.0, true)
		# The core's own ground there: the floor, where a step puts the ship from below it.
		_expect("under vertex %d" % i, core.teleport(planet, _toward(there, below)), "ok")
		core.set_flight_input(Vector3.ZERO, Vector3.ZERO, true)
		_expect("a step onto the ground", core.step(), "ok")
		var on := _toward(core.player_position(), _length(core.player_position()) - floor_height)
		var own := axes * _between(origin, on)
		_expect("vertex %d is on the ground that the core has" % i, own.distance_to(vertex) < 0.05, true)


## The kinds of a generated system follow the slots of its bodies.
func _expect_kinds_of_slots(kinds: Dictionary[String, String]) -> void:
	_expect("the sky has bodies", kinds.is_empty(), false)
	for id: String in kinds:
		var slot := id.get_file()
		var want := "star" if slot == "star" else "moon" if slot.contains("-moon-") else "planet"
		_expect("the kind of " + id, [id.get_base_dir(), kinds[id]], [SYSTEM, want])


## A game of a setting with no ship.
func _answer_without_a_ship() -> void:
	var core := _game_of("bare", "region_grid = 64")
	_expect("nobody is aboard without a ship", core.aboard(), false)
	_expect("there is no ship", core.ship(), {})
	_expect("there are no landing sites", core.landing_sites(), [] as Array[Dictionary])
	_expect("a take-off is refused", core.take_off(), "there is no ship")
	_expect("a landing is refused", core.land(BERTH), "the player is not aboard the ship")


## On foot on a body that has lost its regions, which a load can give. The game has a ship, which
## stands elsewhere.
func _say_why_without_a_region() -> void:
	var core := _game_of("lost", "region_grid = 64", BASE_SHIP)
	_expect("to the rock", core.teleport("auth:/bare/sun/rock", PackedFloat64Array([DEEP, 0.0, 0.0])), "ok")
	_expect("onto its ground", core.step(), "ok")
	var here := core.player_position()
	var save := ProjectSettings.globalize_path("user://lost/save.jsonl")
	_expect("the game is saved", core.save(save), "ok")
	_game_of("lost", "", BASE_SHIP)
	var loaded: Variant = Core.load(ProjectSettings.globalize_path("user://lost/setting.toml"), save)
	_expect("the save loads", loaded is Core, true)
	if loaded is not Core:
		return
	core = loaded
	var why := "the origin is in no region of the player's body"
	_expect("no place on foot without regions", core.player_place(here), why)
	_expect("nothing near on foot without regions", core.nearby(200.0, here), why)
	_expect("no ground on foot without regions", core.ground(here, PackedFloat64Array([0.0])), why)
	_expect("no sky on foot without regions", core.sky(), "auth:/bare/sun/rock has no region_grid of use")


## A player whom a body without air has killed. Nothing harms a player aboard, so they die on foot.
func _refuse_the_dead() -> void:
	var air := "environment = { pressure = 0.0, oxygen = 0.0, temperature = 290.0, radiation = 0.0, toxicity = 0.0 }"
	var core := _game_of("dead", "region_grid = 64, " + air, BASE_SHIP)
	_expect("to the rock without air", core.teleport("auth:/bare/sun/rock", PackedFloat64Array([DEEP, 0.0, 0.0])), "ok")
	_expect("an hour without air", core.wait(3600 * Core.SECOND), "ok")
	_expect("the take-off of a dead player is refused", core.take_off(), "the player is dead")
	_expect("the landing of a dead player is refused", core.land(BERTH), "the player is dead")


## A new game of a setting that this session writes, with no `narrator.toml` beside it. The player
## starts on the body `base`. `grid` is what the body `rock` has for its regions, and `more` are
## further records.
func _game_of(name: String, grid: String, more: String = "") -> Core:
	var directory := "user://" + name
	DirAccess.make_dir_recursive_absolute(directory + "/pack/records")
	_write(directory + "/setting.toml", 'id = "bare"\npacks = ["pack"]')
	_write(directory + "/pack/pack.toml", 'id = "bare"\nversion = "0.1.0"')
	_write(directory + "/pack/records/world.toml", """
realm = [{ id = "auth:/bare", name = "Bare" }]
system = [{ id = "auth:/bare/sun", name = "Sun" }]
body = [
  { id = "auth:/bare/sun/rock", name = "Rock", kind = "moon", parent = "auth:/bare/sun/base", orbit = { semi_major_axis = 1.0e6, eccentricity = 0.0, inclination = 0.0, ascending_node = 0.0, argument_of_periapsis = 0.0, mean_anomaly_at_epoch = 0.0 }, radius = 9_000.0, gm = 8.1e7, rotation_period = 40_000.0, axial_tilt = 0.0, %s },
  { id = "auth:/bare/sun/base", name = "Base", kind = "moon", radius = 9_000.0, gm = 8.1e7, rotation_period = 40_000.0, axial_tilt = 0.0, region_grid = 64 },
]
player = [{ id = "auth:/bare/player", body = "auth:/bare/sun/base", position = [1.0, 0.0, 0.0] }]
%s""" % [grid, more])
	var game: Core = Core.new_game(ProjectSettings.globalize_path(directory + "/setting.toml"), 1)
	return game


func _write(path: String, text: String) -> void:
	var file := FileAccess.open(path, FileAccess.WRITE)
	file.store_string(text)
	file.close()


## What `sky` gave: the kind of each body by its ID. Each direction is a way of length 1.
func _kinds_of_sky(sky: Variant) -> Dictionary[String, String]:
	var kinds: Dictionary[String, String] = {}
	_expect("the sky answers", sky is Array, true)
	if sky is Array:
		for body: Dictionary in sky:
			var id: String = body["id"]
			var direction: Vector3 = body["direction"]
			_expect("the direction of " + id, absf(direction.length() - 1.0) < 1e-5, true)
			kinds[id] = body["kind"]
	return kinds


## The entity with this ID in an answer of `nearby`, or an empty one.
func _entity(near: Variant, id: String) -> Dictionary:
	_expect("what is near answers", near is Array, true)
	if near is not Array:
		return {}
	var entries: Array = near
	return _entry(entries, id)


func _entry(entries: Array, id: String) -> Dictionary:
	for entry: Dictionary in entries:
		if entry["id"] == id:
			return entry
	_expect(id + " is in the answer", false, true)
	return {}


func _flight(origin: PackedFloat64Array) -> Dictionary:
	return _scene.core.flight(origin)


## The axes of a ship in the view, as its node has them.
func _attitude(flight: Dictionary) -> Basis:
	var attitude: Quaternion = flight["attitude"]
	return Basis(attitude)


## As `_axes`, from where the binding puts the player as seen from places around `origin`.
func _axes_seen(origin: PackedFloat64Array) -> Basis:
	var columns: Array[Vector3] = []
	for k: int in 3:
		var beside := origin.duplicate()
		beside[k] += 1.0
		var from_origin: Vector3 = _scene.core.player_place(origin)
		var from_beside: Vector3 = _scene.core.player_place(beside)
		columns.append(from_origin - from_beside)
	var axes := Basis(columns[0], columns[1], columns[2])
	_expect("the axes of the view are square", (axes * axes.transposed()).is_equal_approx(Basis.IDENTITY), true)
	_expect("up in the view is near the way from the body", (axes * _unit(origin)).y > 0.999, true)
	return axes


## Turns a way in the frame of the body into the axes of the view from `origin` on a body with
## regions: east is +X, up is +Y and north is -Z, in the middle of the region of the origin (ADR
## 0007, D1; ADR 0016, D2).
func _axes(origin: PackedFloat64Array) -> Basis:
	var axis := 0
	for k: int in 3:
		if absf(origin[k]) > absf(origin[axis]):
			axis = k
	var up := Vector3.ZERO
	up[axis] = signf(origin[axis])
	for side: int in [(axis + 1) % 3, (axis + 2) % 3]:
		var part := 0.5 + atan(origin[side] / absf(origin[axis])) / (PI / 2)
		up[side] = tan(((floorf(part * GRID) + 0.5) / GRID - 0.5) * PI / 2)
	return _level(up.normalized())


## As `_axes`, over a place itself, as on a body without regions.
func _axes_over(place: PackedFloat64Array) -> Basis:
	return _level(_unit(place))


func _level(up: Vector3) -> Basis:
	var east := Vector3(-up.y, up.x, 0).normalized()
	return Basis(east, up, east.cross(up)).transposed()


func _length(a: PackedFloat64Array) -> float:
	return sqrt(a[0] * a[0] + a[1] * a[1] + a[2] * a[2])


## The angle between the ways to two places that are near each other, in radians.
func _angle(a: PackedFloat64Array, b: PackedFloat64Array) -> float:
	var first := _length(a)
	var second := _length(b)
	var apart := PackedFloat64Array([a[0] / first - b[0] / second, a[1] / first - b[1] / second, a[2] / first - b[2] / second])
	return _length(apart)


## The unit vector towards a place. A `Vector3` rounds it to 1e-7.
func _unit(a: PackedFloat64Array) -> Vector3:
	var length := _length(a)
	return Vector3(a[0] / length, a[1] / length, a[2] / length)


## The place so far from the centre of the body on the way to `a`, in 64 bits.
func _toward(a: PackedFloat64Array, length: float) -> PackedFloat64Array:
	var part := length / _length(a)
	return PackedFloat64Array([a[0] * part, a[1] * part, a[2] * part])


func _between(a: PackedFloat64Array, b: PackedFloat64Array) -> Vector3:
	return Vector3(b[0] - a[0], b[1] - a[1], b[2] - a[2])


func _moved(a: PackedFloat64Array, way: Vector3) -> PackedFloat64Array:
	return PackedFloat64Array([a[0] + way.x, a[1] + way.y, a[2] + way.z])
