## The node of the ship: a piece or a labelled box for each module, where the core has it (ADR 0018,
## D1). The world is one that this script writes under `user://`, and what it expects is worked out
## from those records by hand.
extends "res://tests/client_session.gd"

const Kit := preload("res://kit.gd")

const SHIP := "auth:/dock/skiff"
const SLIP := "auth:/dock/home/slip"
## The world of the fixture, but for its ship and the module kinds that its pack has.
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


func _initialize() -> void:
	var main_scene: PackedScene = load("res://main.tscn")
	_scene = main_scene.instantiate()
	_scene.setting = _world("first", ["cockpit", "tank", "engine"], KINDS.keys())
	root.add_child(_scene)
	if not _scene.is_node_ready():
		await _scene.ready
	_scene.set_physics_process(false)
	await _stand_at_the_ship()
	_hold_the_layout()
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


func _stand_at_the_ship() -> void:
	var ship: Dictionary = _scene.core.ship()
	var at: PackedFloat64Array = ship["position"]
	_expect("to the ship", _scene.core.teleport(SLIP, at), "ok")
	await process_frame
	await process_frame


func _hold_the_layout() -> void:
	var ship: Dictionary = _scene.core.ship()
	var layout: Array = ship.get("layout", [])
	var found := layout.map(func(module: Dictionary) -> Array: return [module["kind"], module["name"], module["place"], module["size"]])
	_expect("the modules that the binding gives", found, Array(FIRST))
