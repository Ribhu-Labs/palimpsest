## The ship is shown facing where it faces (ADR 0018, "The direction of an entity"): the +Z of its
## node, where a piece has its front, points where the nose of the ship points, its +Y away from the
## body, and no other node of its world is turned. This script works out both ways from the places
## of things, and takes neither from the binding's rotation. The ship stands beside a pole, so that
## the axes of the view turn by half a turn when the player crosses it.
extends "res://tests/client_session.gd"

## A pack that this session writes, with no `narrator.toml` beside its setting. The site lies 22 m
## from the north pole each way, and the ship 40 m from the middle of the site.
const WORLD := """
realm = [{ id = "auth:/turn", name = "Turn" }]
system = [{ id = "auth:/turn/dim", name = "Dim" }]
body = [{ id = "auth:/turn/dim/knob", name = "Knob", kind = "moon", radius = 9_000.0, region_grid = 64, gm = 8.1e7 }]
player = [{ id = "auth:/turn/player", body = "auth:/turn/dim/knob", position = [0.0, 0.0, 1.0] }]
site = [{ id = "auth:/turn/dim/knob/r4-32-32/pad", name = "Pad", kind = "wild", position = [0.1, 0.1] }]
building = [{ id = "auth:/turn/dim/knob/r4-32-32/pad/hut", kind = "ruin", position = [10.0, 0.0], footprint = [6.0, 6.0] }]
ship = [{ id = "auth:/turn/tern", name = "Tern", site = "auth:/turn/dim/knob/r4-32-32/pad", position = [0.0, 40.0], mass = 1_000.0, bays = 1, modules = ["engine"] }]
module_kind = [{ id = "engine", name = "Engine", role = "engine", mass = 2_000.0, price = 1, size = [1, 1, 1], joins = ["front"], thrust = 30_000.0 }]
generator_params = [{ id = "terrain", params = { amplitude = 10.0, wavelength = 2_000.0, octaves = 1 } }]
"""
const BODY := "auth:/turn/dim/knob"
const PAD := "auth:/turn/dim/knob/r4-32-32/pad"
const HUT := "auth:/turn/dim/knob/r4-32-32/pad/hut"
const SHIP := "auth:/turn/tern"
const RADIUS := 9000.0
## How many regions the body has along a side of a face.
const GRID := 64


func _initialize() -> void:
	await _show()
	var start := _look("at the start")
	var node: Node3D = _scene.nodes.get(SHIP)
	var region := _scene.core.region(BODY, _scene.origin)
	# Across the pole: into the region that lies corner to corner with that of the start.
	var across := PackedFloat64Array([-30.0, -30.0, sqrt(RADIUS * RADIUS - 1800.0)])
	_expect("the answer to the teleport", _scene.core.teleport(BODY, across), "ok")
	await process_frame
	_expect("the origin moved to another region", _scene.core.region(BODY, _scene.origin) != region, true)
	_expect("the ship still has its node", _scene.nodes.get(SHIP) == node, true)
	var moved := _look("across the pole")
	_expect("the view turned far enough to tell an old rotation", start.distance_to(moved) > 1.9, true)
	if _failed:
		quit(1)
		return
	print("SESSION-OK")
	quit(0)


func _show() -> void:
	DirAccess.make_dir_recursive_absolute("user://turn/pack/records")
	_write("user://turn/setting.toml", 'id = "turn"\npacks = ["pack"]')
	_write("user://turn/pack/pack.toml", 'id = "turn"\nversion = "0.1.0"')
	_write("user://turn/pack/records/world.toml", WORLD)
	var path: String = ProjectSettings.get_setting("application/run/main_scene")
	var main_scene: PackedScene = load(path)
	_scene = main_scene.instantiate()
	_scene.setting = "user://turn/setting.toml"
	root.add_child(_scene)
	if not _scene.is_node_ready():
		await _scene.ready
	# No step moves the player.
	_scene.set_physics_process(false)
	await process_frame


func _write(path: String, text: String) -> void:
	var file := FileAccess.open(path, FileAccess.WRITE)
	file.store_string(text)
	file.close()


## Checks the nodes, and gives the way that the nose of the ship has in the view.
func _look(when: String) -> Vector3:
	var origin := _scene.origin
	var near: Variant = _scene.core.nearby(200.0, origin)
	var answers: Dictionary[String, Dictionary] = {}
	if near is Array:
		for entity: Dictionary in near:
			answers[entity["id"]] = entity
	for id: String in [PAD, HUT, SHIP]:
		if not (answers.has(id) and _scene.nodes.has(id)):
			_expect(when + ": " + id + " is near and has a node", false, true)
			return Vector3.ZERO
	# Up is the way from the centre of the body to the middle of the ship's site, which is where the
	# binding says the site is.
	var axes := _axes(origin)
	var place: Vector3 = answers[PAD]["place"]
	var from_origin := axes.transposed() * place
	var up := Vector3(origin[0] + from_origin.x, origin[1] + from_origin.y, origin[2] + from_origin.z).normalized()
	# A level ship has its nose where the second axis of the body goes when the third one is turned
	# straight up the shortest way (ADR 0020, D20, for the northern half).
	var nose := Vector3(0, 1, 0) - (up + Vector3(0, 0, 1)) * (up.y / (1.0 + up.z))
	var ship := _scene.nodes[SHIP]
	_expect(when + ": the front of the ship's piece points along its nose", ship.global_basis.z.distance_to(axes * nose) < 1e-4, true)
	_expect(when + ": the top of the ship's piece points away from the body", ship.global_basis.y.distance_to(axes * up) < 1e-4, true)
	_expect(when + ": the ship's answer has a turn", answers[SHIP].has("turn"), true)
	if answers[SHIP].has("turn"):
		var turn: Quaternion = answers[SHIP]["turn"]
		_expect(when + ": the ship's node has the rotation of the answer", ship.basis.is_equal_approx(Basis(turn)), true)
	for id: String in answers:
		if id == SHIP:
			continue
		_expect(when + ": no turn for " + id, answers[id].has("turn"), false)
		if _scene.nodes.has(id):
			_expect(when + ": no rotation for " + id, _scene.nodes[id].global_basis, Basis.IDENTITY)
	return axes * nose


## Turns a way in the frame of the body into the axes of the view from `origin`: east is +X, up is
## +Y and north is -Z, in the middle of the region of the origin (ADR 0007, D1; ADR 0016, D2).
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
	up = up.normalized()
	var east := Vector3(-up.y, up.x, 0).normalized()
	return Basis(east, up, east.cross(up)).transposed()
