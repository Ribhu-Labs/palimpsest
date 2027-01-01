## The node of the ship: a piece or a labelled box for each module, where the core has it (ADR 0018,
## D2). The world is one that this script writes under `user://`, and what it expects is worked out
## from those records by hand. The ride is in the setting `godot/tests/fixtures/ride/`.
extends "res://tests/client_session.gd"

const Kit := preload("res://kit.gd")

const SHIP := "auth:/dock/skiff"
## How much shorter than its module a box is along the ship, in metres, so that two can be told apart.
const SEAM := 0.1
const SLIP := "auth:/dock/home/slip"
const BERTH := "auth:/dock/home/slip/r0-32-32/berth"
## The world of the fixture. What fills it in are the modules of its ship and the module kinds of its
## pack.
const WORLD := """
realm = [{ id = "auth:/dock", name = "Dock" }]
system = [{ id = "auth:/dock/home", name = "Home" }]
body = [{ id = "auth:/dock/home/slip", name = "Slip", kind = "moon", radius = 100_000.0, region_grid = 64, gm = 1.0e10, rotation_period = 40_000.0, axial_tilt = 0.0 }]
player = [{ id = "auth:/dock/player", body = "auth:/dock/home/slip", position = [1.0, 0.0, 0.0] }]
site = [{ id = "auth:/dock/home/slip/r0-32-32/berth", name = "Berth", kind = "wild", position = [0.5, 0.5] }]
ship = [{ id = "auth:/dock/skiff", name = "Skiff", site = "auth:/dock/home/slip/r0-32-32/berth", position = [0.0, 40.0], mass = 1_000.0, bays = 3, modules = [%s] }]
module_kind = [%s]
"""
const MODULE := '{ id = "%s", name = "%s", role = "%s", mass = 500.0, price = 1, size = %s, joins = ["front", "back"]%s }'
## The name, the role, the size in cells along right, forward and up, and what else the record of each
## module kind has. The tank has three sides of three lengths, so a mix-up of two axes shows.
const KINDS: Dictionary[String, Array] = {
	"cockpit": ["Cockpit", "cockpit", "[1, 1, 1]", ""],
	"tank": ["Long tank", "fuel-tank", "[1, 2, 3]", ", fuel_capacity = 25"],
	"engine": ["Wide engine", "engine", "[2, 1, 1]", ", thrust = 600_000.0"],
}
## What the binding gives for the modules of the first ship: the kind, the name, the place and the size
## along the axes of the node of the ship, whose +X is the ship's left and +Z its forward. The row is
## 12 m long, and its middle is the place of the ship.
const FIRST: Array[Array] = [
	["module/cockpit", "Cockpit", Vector3(0, 0, 4.5), Vector3(3, 3, 3)],
	["module/tank", "Long tank", Vector3(0, 0, 0), Vector3(3, 9, 6)],
	["module/engine", "Wide engine", Vector3(0, 0, -4.5), Vector3(6, 3, 3)],
]
## The same for the ship of the second game, whose modules are fewer and in another order.
const SECOND: Array[Array] = [
	["module/engine", "Wide engine", Vector3(0, 0, 1.5), Vector3(6, 3, 3)],
	["module/cockpit", "Cockpit", Vector3(0, 0, -1.5), Vector3(3, 3, 3)],
]
## The same for the first ship where no pack has its tank, which then takes no room in the row.
const WITHOUT_TANK: Array[Array] = [
	["module/cockpit", "Cockpit", Vector3(0, 0, 1.5), Vector3(3, 3, 3)],
	["module/engine", "Wide engine", Vector3(0, 0, -1.5), Vector3(6, 3, 3)],
]


func _initialize() -> void:
	var main_scene: PackedScene = load("res://main.tscn")
	_scene = main_scene.instantiate()
	_scene.setting = _world("first", ["cockpit", "tank", "engine"], KINDS.keys())
	# Beside the fixture, so that no key pressed in a window writes over a save of the demo.
	_scene.save_file = "user://dock/client.jsonl"
	root.add_child(_scene)
	if not _scene.is_node_ready():
		await _scene.ready
	_scene.set_physics_process(false)
	await _stand_at_the_ship()
	_hold_the_layout()
	_hold_the_modules("at the start", FIRST)
	await _change_the_modules()
	await _show_files()
	await _look_from_behind()
	await _hold_the_names_in_flight()
	await _load_a_ship_with_kinds_that_are_gone()
	await _see_the_names_on_a_ride()
	if _failed:
		quit(1)
		return
	print("SESSION-OK")
	quit(0)


## Writes a setting of one pack under `user://dock/<name>`, and gives the path of its setting.
func _world(name: String, modules: Array, kinds: Array) -> String:
	var directory := "user://dock/" + name
	var records := PackedStringArray()
	for id: String in kinds:
		var kind: Array = KINDS[id]
		records.append(MODULE % [id, kind[0], kind[1], kind[2], kind[3]])
	var named := modules.map(func(id: String) -> String: return '"%s"' % id)
	_write(directory + "/setting.toml", 'id = "dock"\npacks = ["pack"]')
	_write(directory + "/pack/pack.toml", 'id = "dock"\nversion = "0.1.0"')
	_write(directory + "/pack/records/world.toml", WORLD % [", ".join(named), ", ".join(records)])
	return directory + "/setting.toml"


func _write(path: String, what: Variant) -> void:
	DirAccess.make_dir_recursive_absolute(path.get_base_dir())
	var bytes: PackedByteArray = str(what).to_utf8_buffer() if what is String else what
	FileAccess.open(path, FileAccess.WRITE).store_buffer(bytes)


## Puts the player of the scene's game beside its ship, and lets the scene show it. Not on its place,
## where a node that was never moved would be right by chance.
func _stand_at_the_ship() -> void:
	var ship: Dictionary = _scene.core.ship()
	var at: PackedFloat64Array = ship["position"]
	at[0] += 5.0
	_expect("to the ship", _scene.core.teleport(SLIP, at), "ok")
	await process_frame
	await process_frame


## The binding has no refit yet, so a second game whose ship has other modules takes the place of the
## first, without `start`, which would make every node anew.
func _change_the_modules() -> void:
	var node: Node3D = _scene.nodes.get(SHIP)
	var children := _ids(node)
	await process_frame
	_expect("with the same modules the ship keeps its node", _scene.nodes.get(SHIP) == node, true)
	node = _scene.nodes.get(SHIP)
	_expect("and its children", _ids(node), children)

	var first := _scene.core
	var path := _world("second", ["engine", "cockpit"], KINDS.keys())
	_scene.core = Core.new_game(ProjectSettings.globalize_path(path), Main.SEED)
	await _stand_at_the_ship()
	_hold_the_modules("changed", SECOND)
	_see_the_node_where_the_core_has_it("changed")
	_scene.core = first
	await process_frame
	await process_frame
	_hold_the_modules("changed back", FIRST)
	_see_the_node_where_the_core_has_it("changed back")


## A file for a module kind is its module, without a name on it, and the others stay boxes. A file for
## `module` is every module that has none of its own.
func _show_files() -> void:
	var pieces := "user://dock/first/pack/pieces/"
	# A triangle each, and where its box then is from the place of the module.
	var engine := _glb(PackedVector3Array([Vector3(0, 0, 0), Vector3(1, 0, 0), Vector3(0, 1, 0.5)]))
	var of_engine := AABB(Vector3(0, 0.5, 0), Vector3(1, 1, 0.5))
	var any := _glb(PackedVector3Array([Vector3(0, 0, 0), Vector3(0, 0, 1), Vector3(0.5, 1, 0)]))
	var of_any := AABB(Vector3(0, 0.5, 0), Vector3(0.5, 1, 1))
	_write(pieces + "module/engine.glb", engine)
	await _show_the_game_anew()
	_hold_files("a file for the engine", [null, null, of_engine])
	_write(pieces + "module.glb", any)
	await _show_the_game_anew()
	_hold_files("and a file for every module", [of_any, of_any, of_engine])
	for file: String in ["module/engine.glb", "module.glb"]:
		DirAccess.remove_absolute(pieces + file)
	await _show_the_game_anew()
	_hold_the_modules("without the files again", FIRST)


func _show_the_game_anew() -> void:
	_scene.start(_scene.core)
	await process_frame
	await process_frame


## `files` has for each module of the first ship the box of its file, or `null` where it is a box of
## the kit.
func _hold_files(when: String, files: Array) -> void:
	_expect(when + ": no file was refused", _readout("Pieces"), "")
	var node: Node3D = _scene.nodes.get(SHIP)
	if node == null or node.get_child_count() != files.size():
		_expect(when + ": the ship has its modules", false, true)
		return
	for i: int in files.size():
		var child: Node3D = node.get_child(i)
		var what := "%s: %s" % [when, FIRST[i][0]]
		_expect(what + " is at its place", child.position, FIRST[i][2])
		_expect(what + ": the names on it", _labels(child).size(), int(files[i] == null))
		if files[i] != null:
			var box: AABB = files[i]
			_expect(what + " is its file", _box_of(child).is_equal_approx(box), true)


## A binary glTF 2.0 file of one triangle, whose node is half a metre up.
func _glb(corners: PackedVector3Array) -> PackedByteArray:
	var data := corners.to_byte_array()
	var text := JSON.stringify({
		"asset": {"version": "2.0"}, "scene": 0, "scenes": [{"nodes": [0]}], "nodes": [{"mesh": 0, "translation": [0, 0.5, 0]}],
		"meshes": [{"primitives": [{"attributes": {"POSITION": 0}}]}],
		"accessors": [{"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"}],
		"bufferViews": [{"buffer": 0, "byteLength": data.size()}], "buffers": [{"byteLength": data.size()}],
	}).to_utf8_buffer()
	while text.size() % 4 != 0:
		text.append(32)
	var head := PackedInt32Array([0x46546C67, 2, 28 + text.size() + data.size(), text.size(), 0x4E4F534A]).to_byte_array()
	return head + text + PackedInt32Array([data.size(), 0x004E4942]).to_byte_array() + data


## Aboard, the camera is behind the place of the ship by half its length and 8 m more, and 2 m above
## its tallest module. The first ship is 12 m long, and its tank 9 m high.
func _look_from_behind() -> void:
	_expect("off", _scene.core.take_off(), "ok")
	await process_frame
	await process_frame
	_hold_the_camera("aboard", Vector3(0, 11, -14))
	_hold_the_modules("aboard", FIRST, false)


## Aboard, the camera looks along the row and the names would lie on each other, so none is seen: also
## not those of a node that is made in flight. Lands and takes off again.
func _hold_the_names_in_flight() -> void:
	var first := _scene.core
	var path := _world("second", ["engine", "cockpit"], KINDS.keys())
	var second: Core = Core.new_game(ProjectSettings.globalize_path(path), Main.SEED)
	var ship: Dictionary = second.ship()
	var at: PackedFloat64Array = ship["position"]
	_expect("to the other ship", second.teleport(SLIP, at), "ok")
	_expect("off in it", second.take_off(), "ok")
	_scene.core = second
	await process_frame
	await process_frame
	_hold_the_modules("changed in flight", SECOND, false)
	_scene.core = first
	await process_frame
	await process_frame
	_expect("landed", first.land(BERTH), "ok")
	await process_frame
	await process_frame
	_hold_the_modules("landed", FIRST)
	_expect("off again", first.take_off(), "ok")
	await process_frame
	await process_frame
	_hold_the_modules("aboard again", FIRST, false)


## `from` is along the axes of the node of the ship.
func _hold_the_camera(when: String, from: Vector3) -> void:
	var node: Node3D = _scene.nodes.get(SHIP)
	if node == null:
		_expect(when + ": the ship has a node", false, true)
		return
	var way := node.global_basis.inverse() * (_scene.camera.global_position - node.global_position)
	_expect(when + ": the camera is where it is from the ship", way.distance_to(from) < 0.01, true)
	if way.distance_to(from) >= 0.01:
		print(when + ": the camera is ", way, " from the ship, not ", from)


## A save can name a module kind that no pack has now: that module has no box, and a ship of which
## nothing can be shown keeps the plain box.
func _load_a_ship_with_kinds_that_are_gone() -> void:
	var save := ProjectSettings.globalize_path("user://dock/skiff.jsonl")
	_expect("saved", _scene.core.save(save), "ok")
	await _load(_world("no-tank", ["cockpit"], ["cockpit", "engine"]), save)
	_hold_the_modules("without the tank", WITHOUT_TANK, false)
	_hold_the_camera("without the tank", Vector3(0, 5, -11))
	await _load(_world("none", [], []), save)
	var node: Node3D = _scene.nodes.get(SHIP)
	if node == null:
		_expect("with no kind left the ship has a node", false, true)
		return
	_expect("with no kind left: one part and no name", [node.find_children("*", "MeshInstance3D", true, false).size(), _labels(node).size()], [1, 0])
	_expect("with no kind left: the plain box", _box_of(node).is_equal_approx(AABB(Vector3(-0.5, 0, -0.5), Vector3.ONE)), true)
	_hold_the_camera("with no kind left", Vector3(0, 2, -8))
	await process_frame
	_expect("with no kind left the node is kept", _scene.nodes.get(SHIP) == node, true)


## On a ride the player looks about from the vehicle, and the names are seen as on foot. The ship
## stands at the stop that the ride starts at.
func _see_the_names_on_a_ride() -> void:
	_scene.start(Core.new_game(ProjectSettings.globalize_path("res://tests/fixtures/ride/setting.toml"), Main.SEED))
	_expect("a ticket", _scene.core.buy_ticket("auth:/dock/home/slip/tram", "auth:/dock/home/slip/r0-32-32/wharf"), "ok")
	_expect("on board", _scene.core.board(), "ok")
	await process_frame
	await process_frame
	_expect("it is a ride", _scene.core.ride().is_empty(), false)
	var node: Node3D = _scene.nodes.get(SHIP)
	var seen := [] if node == null else _labels(node).map(func(label: Label3D) -> bool: return label.is_visible_in_tree() and label.layers & _scene.camera.cull_mask != 0)
	_expect("on a ride: the names of the two modules are seen", seen, [true, true])


func _load(setting: String, save: String) -> void:
	_scene.start(Core.load(ProjectSettings.globalize_path(setting), save))
	await process_frame
	await process_frame


func _ids(node: Node3D) -> Array:
	return node.get_children().map(func(child: Node) -> int: return child.get_instance_id()) if node != null else []


func _see_the_node_where_the_core_has_it(when: String) -> void:
	var node: Node3D = _scene.nodes.get(SHIP)
	_expect(when + ": one node under the entities for the ship", node != null and node.get_parent() == _scene.get_node("Entities"), true)
	var near: Array[Dictionary] = _scene.core.nearby(200.0, _scene.origin)
	for entity: Dictionary in near:
		if entity["id"] == SHIP and node != null:
			_expect(when + ": the node is at the place of the ship", node.position, entity["place"])
			var turn: Quaternion = entity["turn"]
			_expect(when + ": the node is turned as the ship", node.quaternion.is_equal_approx(turn), true)


func _hold_the_layout() -> void:
	var ship: Dictionary = _scene.core.ship()
	var layout: Array = ship.get("layout", [])
	var found := layout.map(func(module: Dictionary) -> Array: return [module["kind"], module["name"], module["place"], module["size"]])
	_expect("the modules that the binding gives", found, Array(FIRST))


## The ship's node has one child for each module, at its place, with a box of its size that stands
## there and its name over it. `seen` is whether the camera sees the names.
func _hold_the_modules(when: String, modules: Array, seen := true) -> void:
	var node: Node3D = _scene.nodes.get(SHIP)
	if node == null:
		_expect(when + ": the ship has a node", false, true)
		return
	_expect(when + ": a child for each module", node.get_child_count(), modules.size())
	for i: int in mini(node.get_child_count(), modules.size()):
		var kind: String = modules[i][0]
		var size: Vector3 = modules[i][3]
		var child: Node3D = node.get_child(i)
		var what := "%s: %s" % [when, kind]
		_expect(what + " is at its place", child.position, modules[i][2])
		var place: Vector3 = modules[i][2]
		_expect(what + " turns with the ship", child.global_transform.is_equal_approx(node.global_transform * Transform3D(Basis.IDENTITY, place)), true)
		var box := size - Vector3(0, 0, SEAM)
		var stands := AABB(Vector3(-box.x / 2, 0, -box.z / 2), box)
		_expect(what + " is a box of its size that stands there", _box_of(child).is_equal_approx(stands), true)
		var labels := _labels(child)
		_expect(what + " has its name on it", labels.map(func(label: Label3D) -> String: return label.text), [modules[i][1]])
		for label: Label3D in labels:
			# The lower the name, the farther off its own box hides it from a player who stands beside it.
			_expect(what + ": the name is a metre over the box", label.position.y >= size.y + 1.0, true)
			_expect(what + ": the name faces the camera", label.billboard, BaseMaterial3D.BILLBOARD_ENABLED)
			_expect(what + ": the name is seen", label.is_visible_in_tree() and label.layers & _scene.camera.cull_mask != 0, seen)


func _labels(node: Node3D) -> Array[Label3D]:
	var labels: Array[Label3D] = []
	labels.assign(node.find_children("*", "Label3D", true, false))
	return labels


## The box around what is drawn of a module, from its place.
func _box_of(module: Node3D) -> AABB:
	var box := AABB()
	var first := true
	for part: MeshInstance3D in module.find_children("*", "MeshInstance3D", true, false):
		var drawn := module.global_transform.affine_inverse() * part.global_transform * part.get_aabb()
		box = drawn if first else box.merge(drawn)
		first = false
	return box
