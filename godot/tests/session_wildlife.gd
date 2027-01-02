## Wildlife built from rigid parts (ADR 0018, D11). What the scene shows is compared with what the core
## says of the animals and with the numbers of the species in the records of the fixture.
extends "res://tests/client_session.gd"

const Pieces := preload("res://pieces.gd")
const Wildlife := preload("res://wildlife.gd")

const SETTING := "res://tests/fixtures/wildlife/setting.toml"
const BODY := "auth:/range/home/steppe"
## The most animals that the core gives.
const MOST := 64
## Of each species of the records: its body plan, size, proportions (girth, limb and head), colour
## and how many parts an animal of it has.
const SPECIES: Dictionary[String, Array] = {
	"strider": ["quadruped", 1.2, Vector3(0.4, 0.6, 0.3), 0x886644, 6],
	"stander": ["biped", 0.8, Vector3(0.45, 0.9, 0.4), 0x3366aa, 4],
	"crawler": ["hexapod", 2.0, Vector3(0.3, 0.25, 0.2), 0xaa3322, 8],
	"skimmer": ["winged", 0.7, Vector3(0.25, 0.35, 0.3), 0xddcc33, 6],
}
## How many parts an animal of each body plan has.
const PARTS: Dictionary[String, int] = {"biped": 4, "quadruped": 6, "hexapod": 8, "winged": 6}
## The kinds that a setting with wildlife has for pieces of animals.
const ANIMAL_KINDS: Array[String] = [
	"animal",
	"animal/biped-trunk", "animal/biped-head", "animal/biped-limb",
	"animal/quadruped-trunk", "animal/quadruped-head", "animal/quadruped-limb",
	"animal/hexapod-trunk", "animal/hexapod-head", "animal/hexapod-limb",
	"animal/winged-trunk", "animal/winged-head", "animal/winged-limb", "animal/winged-wing",
]
## The most that a frame of the scene takes here, in microseconds, with the debug library that the
## runner builds: one in which the animals move, and one in which all are made. Several times what
## was measured, so that a busy machine does not turn it red.
const MOVING := 100_000
const MAKING := 500_000
## The time of a drawn frame where there is one to each live step.
const FRAME := 1.0 / 60

var _wildlife: Wildlife


func _initialize() -> void:
	var main_scene: PackedScene = load("res://main.tscn")
	_scene = main_scene.instantiate()
	_scene.setting = ProjectSettings.globalize_path(SETTING)
	root.add_child(_scene)
	if not _scene.is_node_ready():
		await _scene.ready
	# The frames and the live steps are this session's alone.
	_scene.set_physics_process(false)
	_scene.set_process(false)
	_wildlife = _scene.get_node("Wildlife")
	_scene.core.step()
	_ask_the_binding()
	_see_each_animal()
	_measure()
	_walk()
	_swing_by_the_time()
	_draw_without_a_step()
	_move_the_origin()
	_keep_and_free()
	_walk_away()
	_load_a_save()
	_show_files()
	await _look()
	_see_generated_species()
	if _failed:
		quit(1)
		return
	print("SESSION-OK")
	quit(0)


func _ask_the_binding() -> void:
	var core := _scene.core
	var kinds := Array(core.entity_kinds()).filter(func(kind: String) -> bool: return kind.begins_with("animal") or kind.begins_with("vehicle/"))
	# The three vehicles of the generator `line` are before the animal.
	_expect("the kinds of animals", kinds.slice(3), ANIMAL_KINDS)
	var barren: Core = Core.new_game(ProjectSettings.globalize_path("res://tests/fixtures/wildlife/barren/setting.toml"), Main.SEED)
	_expect("no animal and no part of one without wildlife", Array(barren.entity_kinds()).filter(func(kind: String) -> bool: return kind.begins_with("animal")), [])
	var species: Variant = core.species(BODY)
	var want := {}
	for name: String in SPECIES:
		var of: Array = SPECIES[name]
		want[name] = {"body_plan": of[0], "size": of[1], "proportions": of[2], "colour": of[3]}
	_expect("the species of the body", species, want)
	_expect("no species of no body", core.species("auth:/range/home/none"), {})
	_expect("no species of no path ID", core.species("") is String, true)
	var animals := _animals(200.0)
	_expect("as many animals as the core gives", animals.size(), MOST)
	var seen := {}
	for animal: Dictionary in animals:
		seen[animal["species"]] = true
	_expect("each species is near", seen.size(), SPECIES.size())


## The animals that the core gives within a radius.
func _animals(radius: float) -> Array[Dictionary]:
	var animals: Array[Dictionary] = []
	var near: Array[Dictionary] = _scene.core.nearby(radius, _scene.origin)
	animals.assign(near.filter(func(entity: Dictionary) -> bool: return entity["kind"] == "animal"))
	return animals


func _see_each_animal() -> void:
	# Made anew, so that no limb has turned yet.
	_scene.pieces = Pieces.new(_scene.core.pack_directories())
	_scene._process(0)
	var animals := _animals(200.0)
	_see_the_nodes("at the start", animals)
	for animal: Dictionary in animals:
		var id: String = animal["id"]
		if _wildlife.nodes.has(id):
			var species: String = animal["species"]
			_see_the_parts(species, _wildlife.nodes[id])
	_expect("no line for a refused piece", _readout("Pieces"), "")


## One node for each of these animals and no other, at its place and turned as the core says.
func _see_the_nodes(when: String, animals: Array[Dictionary]) -> void:
	var ids := animals.map(func(animal: Dictionary) -> String: return animal["id"])
	ids.sort()
	var have := _wildlife.nodes.keys()
	have.sort()
	_expect(when + ": one node for each animal", have, ids)
	_expect(when + ": no other node of an animal", _wildlife.get_child_count(), len(ids))
	_expect(when + ": no animal is among the other entities", ids.filter(func(id: String) -> bool: return _scene.nodes.has(id)), [])
	for animal: Dictionary in animals:
		var id: String = animal["id"]
		if not _wildlife.nodes.has(id):
			continue
		var node := _wildlife.nodes[id]
		var turn: Quaternion = animal["turn"]
		_expect(when + ": the place of " + id, node.position, animal["place"])
		# Not the quaternions: one and its negative are the same turn.
		_expect(when + ": the way that it faces, " + id, node.basis.is_equal_approx(Basis(turn)), true)
		_expect(when + ": visible is " + id, node.is_visible_in_tree(), true)


## The parts of an animal at rest: how many they are, how large, where and of which colour.
func _see_the_parts(species: String, node: Node3D) -> void:
	var of: Array = SPECIES[species]
	var size: float = of[1]
	var shares: Vector3 = of[2]
	var girth := shares.x * size
	var limb := shares.y * size
	var head := shares.z * size
	var parts := _parts(node)
	_expect("the parts of a " + species, parts.size(), of[4])
	var boxes: Array[AABB] = []
	for part: MeshInstance3D in parts:
		boxes.append(_in(node, part) * part.mesh.get_aabb())
		var material: StandardMaterial3D = part.material_override
		_expect("the colour of a " + species, material.albedo_color.to_html(false) if material != null else "", "%06x" % of[3])
	var trunks := boxes.filter(func(box: AABB) -> bool: return box.size.is_equal_approx(Vector3(girth, girth, size)))
	_expect("one trunk as long and as thick as the species, " + species, trunks.size(), 1)
	var heads := boxes.filter(func(box: AABB) -> bool: return box.size.is_equal_approx(Vector3.ONE * head) and box.get_center().z > size / 2)
	_expect("one head in front, " + species, heads.size(), 1)
	# On the ground, and up to the trunk.
	var limbs := boxes.filter(func(box: AABB) -> bool: return is_equal_approx(box.size.y, limb) and absf(box.position.y) < 1e-5)
	var wings: Array[AABB] = boxes.filter(func(box: AABB) -> bool: return is_equal_approx(box.size.x, size))
	var winged: bool = of[0] == "winged"
	_expect("the wings of a " + species, wings.size(), 2 if winged else 0)
	_expect("the limbs of a " + species, limbs.size(), parts.size() - 2 - wings.size())
	if winged and wings.size() == 2:
		_expect("a wing on each side", signf(wings[0].get_center().x) + signf(wings[1].get_center().x), 0.0)
	if trunks.size() == 1:
		var trunk: AABB = trunks[0]
		_expect("the trunk rests on the limbs, " + species, is_equal_approx(trunk.position.y, limb), true)


func _parts(node: Node3D) -> Array[Node]:
	return node.find_children("*", "MeshInstance3D", true, false)


## Where a part is in its animal.
func _in(node: Node3D, part: Node3D) -> Transform3D:
	var place := part.transform
	var above: Node3D = part.get_parent()
	while above != node:
		place = above.transform * place
		above = above.get_parent()
	return place


## The up of each part of an animal, which tells how its joint is turned.
func _pose(id: String) -> Array[Vector3]:
	var node := _wildlife.nodes[id]
	var ups: Array[Vector3] = []
	for part: Node3D in _parts(node):
		ups.append(_in(node, part).basis.y.normalized())
	return ups


func _poses() -> Dictionary:
	var poses := {}
	for id: String in _wildlife.nodes:
		poses[id] = _pose(id)
	return poses


## Lets so many live steps pass, with a drawn frame after each.
func _live(steps: int) -> void:
	for i: int in steps:
		_expect("a step", _scene.core.step(), "ok")
		_scene._process(FRAME)


## 64 animals where four regions meet: a frame in which they move, and one in which all are made,
## with the question for their species.
func _measure() -> void:
	var core := _scene.core
	var here := core.player_position()
	var regions := {}
	for east: float in [-10.0, 10.0]:
		for north: float in [-10.0, 10.0]:
			regions[core.region(BODY, PackedFloat64Array([here[0], here[1] + east, here[2] + north]))] = true
	_expect("four regions meet where the player is", regions.size(), 4)
	var moving: Array[int] = []
	var making: Array[int] = []
	for i: int in 60:
		core.step()
		moving.append(_time_a_frame())
		_expect("the animals in a timed frame", _wildlife.nodes.size(), MOST)
	for i: int in 10:
		core.step()
		var old: Array = _wildlife.nodes.values()
		# New pieces, so every animal is made anew.
		_scene.pieces = Pieces.new(core.pack_directories())
		making.append(_time_a_frame())
		_expect("the animals in a frame that makes them", _wildlife.nodes.size(), MOST)
		_expect("they are all new", old.filter(is_instance_valid), [])
	moving.sort()
	making.sort()
	print("A frame with %d animals: median %d us, most %d us of %d. One that makes them: median %d us, most %d us of %d. Debug library, headless." % [MOST, moving[30], moving[-1], moving.size(), making[5], making[-1], making.size()])
	_expect("a frame in which they move is within %d us" % MOVING, moving[-1] < MOVING, true)
	_expect("a frame that makes them is within %d us" % MAKING, making[-1] < MAKING, true)


func _time_a_frame() -> int:
	var start := Time.get_ticks_usec()
	_scene._process(FRAME)
	return Time.get_ticks_usec() - start


## The limbs of an animal that goes swing, and one that stands keeps them still.
func _walk() -> void:
	# One that fled the player stands when it is far enough. A teleport, also to where they are, puts
	# every animal back where it roams (ADR 0022, N1), so that each one that can go does.
	_expect("a teleport", _scene.core.teleport(BODY, _scene.core.player_position()), "ok")
	_scene._process(0)
	var species := {}
	for animal: Dictionary in _animals(200.0):
		species[animal["id"]] = animal["species"]
	var poses := _poses()
	var places := {}
	for id: String in _wildlife.nodes:
		places[id] = _wildlife.nodes[id].position
	_live(5)
	var widest := {}
	for id: String in poses:
		if not _wildlife.nodes.has(id) or not species.has(id):
			continue
		var name: String = species[id]
		var now := _pose(id)
		var before: Array[Vector3] = poses[id]
		if name == "stander":
			_expect("one that stands goes nowhere", _wildlife.nodes[id].position, places[id])
			_expect("and keeps its limbs still", now, before)
			_expect("upright", now.all(func(up: Vector3) -> bool: return up.is_equal_approx(Vector3.UP)), true)
			continue
		_expect("one that goes has moved, " + id, _wildlife.nodes[id].position != places[id], true)
		_expect("and its limbs with it, " + id, now != before, true)
		# The trunk and the head do not turn. Of the others, those of a pair turn against each other.
		var turned := now.filter(func(up: Vector3) -> bool: return not up.is_equal_approx(Vector3.UP))
		var sum := Vector3.ZERO
		for up: Vector3 in turned:
			sum += Vector3(up.x, 0, up.z)
			var so_far: float = widest.get(name, 0.0)
			widest[name] = maxf(so_far, Vector2(up.x, up.z).length())
			_expect("no limb swings farther than to 35 degrees, " + id, up.y > cos(deg_to_rad(35)), true)
		_expect("the limbs of a pair swing against each other, " + id, sum.length() < 1e-4, true)
		_expect("at most all but the trunk and the head turn, " + id, turned.size() <= now.size() - 2, true)
	for name: String in SPECIES:
		if name != "stander":
			_expect("a %s swings its limbs widely" % name, widest.get(name, 0.0) > 0.2, true)
	_see_the_legs()
	# In one step an animal goes a large part of the way of a swing, and its limbs turn by little.
	poses = _poses()
	_live(1)
	for id: String in poses:
		if not _wildlife.nodes.has(id):
			continue
		var before: Array[Vector3] = poses[id]
		var now := _pose(id)
		var widest_turn := 0.0
		for i: int in now.size():
			widest_turn = maxf(widest_turn, now[i].angle_to(before[i]))
		_expect("no limb turns far in one step, " + id, widest_turn < 0.2, true)


## The wings of a winged animal that goes swing to the side, and its legs forth and back.
func _see_the_legs() -> void:
	var widest := Vector2.ZERO
	for animal: Dictionary in _animals(200.0):
		var id: String = animal["id"]
		if animal["species"] != "skimmer" or not _wildlife.nodes.has(id):
			continue
		for up: Vector3 in _pose(id):
			widest = widest.max(Vector2(absf(up.x), absf(up.z)))
	_expect("wings flap to the side and legs swing forth and back", widest.x > 0.2 and widest.y > 0.2, true)


## An animal that goes fast swings its limbs by the time that passes, in few drawn frames as in many.
func _swing_by_the_time() -> void:
	# A twelfth of a second, in which the limbs of one that goes fast go through a quarter of a swing:
	# with a frame to each live step, with more frames than steps, and with fewer.
	var even := _pose_after(5, FRAME, [1, 2, 3, 4, 5])
	_expect("a quarter of a swing takes a leg to its farthest", is_equal_approx(absf(even[2].z), sin(0.5)), true)
	var many := _pose_after(12, 1.0 / 144, [3, 5, 8, 10, 12])
	_expect("the same at 144 frames a second, got %s for %s" % [many[2], even[2]], _alike(many, even), true)
	var few := _pose_after(2, 1.0 / 24, [1, 2])
	_expect("the same at 24 frames a second, got %s for %s" % [few[2], even[2]], _alike(few, even), true)
	# One second without going, and then one step.
	var stood := _pose_after(61, FRAME, [61])
	var going := _pose_after(2, FRAME, [2])
	_expect("one that stood starts like one that paused for a step, got %s for %s" % [stood[2], going[2]], _alike(stood, going), true)
	_expect("and it starts", absf(going[2].z) > 0.1, true)
	_scene._process(0)


## The pose of a strider that is made in one frame and then drawn in so many frames of `seconds`. In
## those of `steps` it has gone on, 2.5 m over them all, which is farther than its limbs follow.
func _pose_after(frames: int, seconds: float, steps: Array[int]) -> Array[Vector3]:
	var animal: Dictionary = {"id": "one", "kind": "animal", "species": "strider", "place": Vector3.ZERO, "turn": Quaternion.IDENTITY}
	var one: Array[Dictionary] = [animal]
	var none: Array[Dictionary] = []
	_wildlife.show_animals(one, one, 0.0)
	var place := Vector3.ZERO
	for frame: int in range(1, frames + 1):
		if frame in steps:
			place.x += 2.5 / steps.size()
			animal["place"] = place
		_wildlife.show_animals(one, one, seconds)
	var pose := _pose("one")
	_wildlife.show_animals(none, none, 0.0)
	return pose


func _alike(pose: Array[Vector3], other: Array[Vector3]) -> bool:
	return range(pose.size()).all(func(i: int) -> bool: return pose[i].is_equal_approx(other[i]))


func _draw_without_a_step() -> void:
	var poses := _poses()
	_scene._process(FRAME)
	_scene._process(FRAME)
	_expect("a frame with no step in between moves no limb", _poses(), poses)


## The origin moves to the player, who was teleported: every place in the view changes, and no
## animal has gone anywhere.
func _move_the_origin() -> void:
	var core := _scene.core
	var time := core.time()
	var here := core.player_position()
	var origin := _scene.origin
	_expect("a teleport", core.teleport(BODY, PackedFloat64Array([here[0], here[1] + 20.0, here[2]])), "ok")
	_expect("it passes no time", core.time(), time)
	var poses := _poses()
	var places := {}
	for id: String in _wildlife.nodes:
		places[id] = _wildlife.nodes[id].position
	# As in another region: the origin moves to the player.
	_scene.origin_body = ""
	_scene._process(FRAME)
	_expect("the origin moved", _scene.origin != origin, true)
	var kept := 0
	for id: String in poses:
		if not _wildlife.nodes.has(id):
			continue
		kept += 1
		_expect("its place in the view changed, " + id, _wildlife.nodes[id].position != places[id], true)
		_expect("its limbs did not, " + id, _pose(id), poses[id])
	_expect("many animals stayed near", kept > MOST / 2, true)


## A node is made for what is within the first distance of `main.gd`, and freed for what is not within
## the second.
func _keep_and_free() -> void:
	var animal: Dictionary = {"id": "one", "kind": "animal", "species": "strider", "place": Vector3(1, 0, 0), "turn": Quaternion.IDENTITY}
	var none: Array[Dictionary] = []
	var one: Array[Dictionary] = [animal]
	_wildlife.show_animals(none, one, FRAME)
	_expect("no node for an animal that is only within the wider distance", _wildlife.nodes.size(), 0)
	_wildlife.show_animals(one, one, FRAME)
	_expect("a node for one within the narrower", _wildlife.nodes.keys(), ["one"] as Array[String])
	var node: Node3D = _wildlife.nodes.get("one")
	_wildlife.show_animals(none, one, FRAME)
	_expect("it stays between the two", _wildlife.nodes.get("one") == node and node != null, true)
	_wildlife.show_animals(none, none, FRAME)
	_expect("and goes beyond the wider", [_wildlife.nodes.size(), is_instance_valid(node)], [0, false])
	_scene._process(0)


func _walk_away() -> void:
	var core := _scene.core
	var old_ids := _wildlife.nodes.keys()
	var old := _wildlife.nodes.values()
	var here := core.player_position()
	_expect("3 km on", core.teleport(BODY, PackedFloat64Array([here[0], here[1] + 3000.0, here[2]])), "ok")
	_scene._process(0)
	_expect("none of the animals from before has a node", old_ids.filter(func(id: String) -> bool: return _wildlife.nodes.has(id)), [])
	_expect("their nodes are freed", old.filter(is_instance_valid), [])
	_see_the_nodes("3 km on", _animals(200.0))


## A load makes every node anew: the same ID can be another animal in the loaded game.
func _load_a_save() -> void:
	var file := ProjectSettings.globalize_path("user://wildlife/save.jsonl")
	DirAccess.make_dir_recursive_absolute(file.get_base_dir())
	_expect("a save", _scene.core.save(file), "ok")
	var old := _wildlife.nodes.values()
	_expect("there are animals", old.is_empty(), false)
	_expect("a load", _scene.take_load(Core.load(_scene.setting, file)), true)
	_expect("it leaves no old node of an animal", old.filter(is_instance_valid), [])
	_see_the_nodes("after the load", _animals(200.0))


## A part is the piece of a pack for its body plan and part, or else that of every part, or else the
## box of the kit. Any file will do to tell the two apart.
func _show_files() -> void:
	var pack := ProjectSettings.globalize_path("user://wildlife/pack")
	var piece := ProjectSettings.globalize_path("res://../packs/demo/pieces/container.glb")
	DirAccess.make_dir_recursive_absolute(pack.path_join("pieces/animal"))
	var limb := pack.path_join("pieces/animal/quadruped-limb.glb")
	_expect("a file for a limb", DirAccess.copy_absolute(piece, limb), OK)
	_scene.pieces = Pieces.new([pack])
	_scene._process(0)
	_expect("no line with a file for a limb", _readout("Pieces"), "")
	_see_the_files("with a file for the limbs of a quadruped", {"strider": 2, "stander": 4, "crawler": 8, "skimmer": 6})
	DirAccess.remove_absolute(limb)
	_expect("a file for every part", DirAccess.copy_absolute(piece, pack.path_join("pieces/animal.glb")), OK)
	_scene.pieces = Pieces.new([pack])
	_scene._process(0)
	_see_the_files("with a file for every part", {"strider": 0, "stander": 0, "crawler": 0, "skimmer": 0})
	_scene.pieces = Pieces.new(_scene.core.pack_directories())
	_scene._process(0)


## `boxes` has how many parts of an animal of each species are still boxes of the kit. The file has
## one mesh to each part, and it too takes the colour of the species.
func _see_the_files(when: String, boxes: Dictionary) -> void:
	for animal: Dictionary in _animals(200.0):
		var id: String = animal["id"]
		var name: String = animal["species"]
		if not _wildlife.nodes.has(id):
			continue
		var parts := _parts(_wildlife.nodes[id])
		var of_the_kit := parts.filter(func(part: MeshInstance3D) -> bool: return part.mesh is BoxMesh)
		_expect("%s: the boxes of a %s" % [when, name], of_the_kit.size(), boxes[name])
		_expect("%s: the parts of a %s" % [when, name], parts.size(), SPECIES[name][4])
		for part: MeshInstance3D in parts:
			var material: StandardMaterial3D = part.material_override
			_expect("%s: the colour of a %s" % [when, name], material.albedo_color.to_html(false) if material != null else "", "%06x" % SPECIES[name][3])


## Species that the core generates are shown as those of records are.
func _see_generated_species() -> void:
	var setting := ProjectSettings.globalize_path("res://tests/fixtures/wildlife/generated/setting.toml")
	_scene.start(Core.new_game(setting, Main.SEED))
	var species: Dictionary = _scene.core.species(BODY)
	var animals := _animals(200.0)
	_expect("generated species have animals near", animals.is_empty(), false)
	_see_the_nodes("with generated species", animals)
	var plans := {}
	for animal: Dictionary in animals:
		var id: String = animal["id"]
		var name: String = animal["species"]
		if not species.has(name) or not _wildlife.nodes.has(id):
			_expect("a generated species and a node for " + id, false, true)
			return
		var plan: String = species[name]["body_plan"]
		plans[plan] = true
		_expect("the parts of a generated " + plan, _parts(_wildlife.nodes[id]).size(), PARTS[plan])
	print("Generated species near: %d animals, body plans %s" % [animals.size(), ", ".join(plans.keys())])


## The last frames, for whoever writes them: two animals of different species beside each other, and
## one that walks at two moments, with its legs apart and with them straight. Each is printed with the
## number of its frame.
func _look() -> void:
	var core := _scene.core
	_expect("back to the start", core.teleport(BODY, PackedFloat64Array([100_000.0, 0.0, 0.0])), "ok")
	_live(30)
	_scene.overlay.hide()
	var animals := _animals(200.0)
	# The strider and the stander or crawler that are nearest to each other.
	var pair: Array[Dictionary] = []
	var least := INF
	for a: Dictionary in animals:
		var at: Vector3 = a["place"]
		for b: Dictionary in animals:
			if a["species"] == "strider" and b["species"] in ["stander", "crawler"] and _apart(at, b) < least:
				least = _apart(at, b)
				pair = [a, b]
	var first: Vector3 = pair[0]["place"]
	var second: Vector3 = pair[1]["place"]
	var middle := (first + second) / 2
	var sunny: Vector3 = _scene.sky.light.global_basis.z
	# From across the line between the two, on the side that the star lights.
	var across := (second - first).cross(Vector3.UP).normalized()
	across *= signf(across.dot(sunny))
	_scene.camera.fov = 40
	_see_from(middle + across * least + Vector3(0, least * 0.25, 0), middle + Vector3(0, 0.6, 0))
	await _write_a_frame("a %s and a %s, %.1f m apart" % [pair[0]["species"], pair[1]["species"], least])
	var walker: String = pair[0]["id"]
	_scene.camera.fov = 75
	# One side for both moments, the one that the star lights at the first.
	var side := signf(_wildlife.nodes[walker].basis.x.dot(sunny))
	for apart: bool in [true, false]:
		var step := 0
		# By the first leg, the part after the trunk and the head.
		while step < 600 and not (absf(_pose(walker)[2].z) > 0.4 if apart else absf(_pose(walker)[2].z) < 0.1):
			_live(1)
			step += 1
		var node := _wildlife.nodes[walker]
		_see_from(node.position + node.basis.x * side * 2.5 + Vector3(0, 0.8, 0), node.position + Vector3(0, 0.6, 0))
		await _write_a_frame("the strider walks, seen from its side, leg %.2f rad, game time %d" % [_pose(walker)[2].z, core.time()])


func _see_from(place: Vector3, at: Vector3) -> void:
	_scene.camera.position = place
	_scene.camera.look_at(at)


func _apart(from: Vector3, animal: Dictionary) -> float:
	var place: Vector3 = animal["place"]
	return from.distance_to(place)


func _write_a_frame(what: String) -> void:
	for i: int in 3:
		await process_frame
	print("Frame %d: %s" % [Engine.get_frames_drawn() - 1, what])
