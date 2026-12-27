## Goes to a generated settlement in the main scene and checks that each resident is a figure at the
## place that the core gives, before and after a wait. It stops the scene's live steps, so that only its
## own commands change the game. Its last frames show a resident by day.
extends SceneTree

const Kit := preload("res://kit.gd")
const Main := preload("res://main.gd")

const PLANET := "auth:/corrowan/dassery/tannerow"
const STAR := "auth:/corrowan/dassery/dassery-prime"
## One game hour, in time units.
const HOUR := 3600 * 60

var _failed := false
var _scene: Main
var _core: Core


func _initialize() -> void:
	var path: String = ProjectSettings.get_setting("application/run/main_scene")
	var main_scene: PackedScene = load(path)
	_scene = main_scene.instantiate()
	root.add_child(_scene)
	if not _scene.is_node_ready():
		await _scene.ready
	_core = _scene.core
	_scene.set_physics_process(false)
	await _go_to_a_settlement()
	var before := _residents()
	_expect("residents are near", before.size() > 0, true)
	_look("at the start", before)

	_expect("the answer to a wait", _core.wait(8 * HOUR), "ok")
	await process_frame
	var after := _residents()
	_look("8 hours later", after)
	var moved := ""
	for id: String in before:
		if after.has(id) and after[id] != before[id]:
			moved = id
	_expect("a resident is at a new place", moved != "", true)
	if moved != "":
		await _show_by_day(moved)
	if _failed:
		quit(1)
		return
	print("SESSION-OK")
	quit(0)


## Every resident near has a node of its own kind where the core has it now.
func _look(when: String, residents: Dictionary[String, Vector3]) -> void:
	for id: String in residents:
		var node: Node3D = _scene.nodes.get(id)
		_expect("%s: a node for %s" % [when, id], node != null, true)
		if node == null:
			continue
		_expect("%s: the node is where the core has %s" % [when, id], node.global_position, residents[id])
		_expect("%s: it is drawn: %s" % [when, id], node.is_visible_in_tree(), true)
		var figure := Kit.make("resident")
		var plain := Kit.make("no-such-kind")
		_expect("%s: it is the figure of the kit: %s" % [when, id], _boxes(node), _boxes(figure))
		_expect("%s: the figure is no plain box" % when, _boxes(figure) == _boxes(plain), false)
		figure.free()
		plain.free()


func _residents() -> Dictionary[String, Vector3]:
	var residents: Dictionary[String, Vector3] = {}
	var near: Array[Dictionary] = _core.nearby(200.0, _scene.origin)
	for entity: Dictionary in near:
		if entity["kind"] == "resident":
			residents[entity["id"]] = entity["place"]
	return residents


## The generated settlement that is nearest to a place 120 km from the start.
func _go_to_a_settlement() -> void:
	var start := _core.player_position()
	await _teleport(_moved(start, Vector3(120_000, 0, 30_000)))
	var from := _core.player_position()
	var near: Array[Dictionary] = _core.nearby(10_000.0, from)
	var best := Vector3.INF
	for entity: Dictionary in near:
		var place: Vector3 = entity["place"]
		if entity["kind"] == "site/settlement" and place.length() < best.length():
			best = place
	_expect("a settlement is near", best.is_finite(), true)
	if best.is_finite():
		await _teleport(_moved(from, best + Vector3(20, 0, 0)))


## Stands 4 m south of a resident, when the star is up, and looks north.
func _show_by_day(id: String) -> void:
	for hour: int in 48:
		if _star().y > 0.4:
			break
		_expect("the answer to an hour's wait", _core.wait(HOUR), "ok")
	var place: Vector3 = _residents().get(id, Vector3.INF)
	_expect("the resident is still near", place.is_finite(), true)
	if place.is_finite():
		await _teleport(_moved(_scene.origin, place + Vector3(0, 0, 4)))
		_scene.heading = 0.0
		for i: int in 10:
			await process_frame
		_expect("the camera sees the resident", _scene.camera.is_position_in_frustum(_scene.nodes[id].global_position + Vector3.UP), true)


func _star() -> Vector3:
	var bodies: Array[Dictionary] = _core.sky()
	for body: Dictionary in bodies:
		if body["id"] == STAR:
			return body["direction"]
	return Vector3.DOWN


func _teleport(place: PackedFloat64Array) -> void:
	_expect("the answer to a teleport", _core.teleport(PLANET, place), "ok")
	await process_frame


## The place of the core that is `way` from `origin` along Godot's axes. How the axes lie comes from
## the binding: it says where the player is after a step of 1 km along each axis of the body.
func _moved(origin: PackedFloat64Array, way: Vector3) -> PackedFloat64Array:
	var here := _core.player_position()
	var axes: Array[Vector3] = []
	for k: int in 3:
		var there := origin.duplicate()
		there[k] += 1000
		_core.teleport(PLANET, there)
		var place: Vector3 = _core.player_place(origin)
		axes.append(place / 1000)
	_core.teleport(PLANET, here)
	return PackedFloat64Array([origin[0] + axes[0].dot(way), origin[1] + axes[1].dot(way), origin[2] + axes[2].dot(way)])


func _boxes(piece: Node3D) -> Array:
	var boxes := []
	for part: MeshInstance3D in piece.find_children("*", "MeshInstance3D", true, false):
		var box: BoxMesh = part.mesh
		var material: StandardMaterial3D = box.material
		boxes.append([box.size, part.position, material.albedo_color])
	return boxes


func _expect(what: String, got: Variant, want: Variant) -> void:
	if got != want:
		print("%s: got %s, not %s" % [what, got, want])
		_failed = true
