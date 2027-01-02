## Checks the pieces that the packs of this repository have, by the rules of `docs/pieces.md`. And it
## proves the loader, `pieces.gd`, and its own rules with files that it makes itself under `user://`, so
## that it checks something also when no pack has a piece. Then it prints which kinds have a file, and
## shows all of them side by side in its last frames.
extends "res://tests/client_session.gd"

const Kit := preload("res://kit.gd")
const Palette := preload("res://palette.gd")
const Pieces := preload("res://pieces.gd")

const PACKS := "res://../packs"
## The box that a piece has to be in, by the part of its kind before the `/`, and its most triangles.
## `module/<kind>` has the box of its record instead.
const LIMITS: Dictionary[String, Array] = {
	"animal": [Vector3(-0.5, -0.5, -0.5), Vector3(0.5, 0.5, 0.5), 500],
	"site": [Vector3(-2, -0.5, -2), Vector3(2, 0.1, 2), 2000],
	"building": [Vector3(-4.5, -0.5, -4.5), Vector3(4.5, 6, 4.5), 5000],
	"container": [Vector3(-0.7, -0.1, -0.7), Vector3(0.7, 1.2, 0.7), 1000],
	"item": [Vector3(-0.3, -0.05, -0.3), Vector3(0.3, 0.6, 0.3), 500],
	"resident": [Vector3(-0.5, -0.05, -0.5), Vector3(0.5, 1.9, 0.5), 2000],
	"module": [Vector3(-1.5, 0, -1.5), Vector3(1.5, 3, 1.5), 3000],
	"vehicle": [Vector3(-1.5, -0.5, -6), Vector3(1.5, 4, 6), 5000],
}
## The same numbers for the cases at the limits, typed from the table in `docs/pieces.md` and in its
## order, so that a change of `LIMITS` alone is seen.
const TABLE: Dictionary[String, Array] = {
	"animal": [0.5, 0.5, -0.5, 0.5, 500], "site": [2, 2, -0.5, 0.1, 2000], "building": [4.5, 4.5, -0.5, 6, 5000],
	"container": [0.7, 0.7, -0.1, 1.2, 1000], "item": [0.3, 0.3, -0.05, 0.6, 500],
	"resident": [0.5, 0.5, -0.05, 1.9, 2000], "module": [1.5, 1.5, 0, 3, 3000],
	"vehicle": [1.5, 6, -0.5, 4, 5000],
}
## How far outside of its box a corner can be, in metres: a number is rounded when a node moves it.
const SLACK := 0.001
const MOST_BYTES := 64 * 1024 * 1024
const TEXTS: Array[String] = ["inputs", "made", "terms", "tool"]
## A `.json` that breaks no rule.
const ANY_TEXTS := '{"made":"x","tool":"x","inputs":"x","terms":"x"}'
## Why a file is refused whose ID is neither a kind that the core lists nor a key of the kit's pieces.
const UNLISTED := "no setting with this pack has such a kind"

## The world that the made files are shown in. The setting names the packs in another order than the
## one that they load in: the second needs the first.
const YARD := "user://yard/setting.toml"
const FILES: Dictionary[String, String] = {
	"setting.toml": 'id = "yard"\npacks = ["second", "first", "world"]',
	"second/pack.toml": 'id = "second"\nversion = "0.1.0"\ndependencies = [{ id = "first", version = "0.1.0" }]',
	"first/pack.toml": 'id = "first"\nversion = "0.1.0"',
	"world/pack.toml": 'id = "world"\nversion = "0.1.0"',
	"world/records/world.toml": """
realm = [{ id = "auth:/yard", name = "Yard" }]
system = [{ id = "auth:/yard/air", name = "Air" }]
body = [{ id = "auth:/yard/air/stone", name = "Stone", kind = "moon", radius = 9_000.0, region_grid = 32 }]
site = [{ id = "auth:/yard/air/stone/r4-16-16/site-0", name = "Lot", kind = "settlement", position = [0.01, 0.01] }]
building = [
	{ id = "auth:/yard/air/stone/r4-16-16/site-0/hut", kind = "house", position = [10.0, 0.0], footprint = [8.0, 8.0] },
	{ id = "auth:/yard/air/stone/r4-16-16/site-0/shed", kind = "workshop", position = [0.0, 10.0], footprint = [8.0, 8.0] },
]
item_kind = [{ id = "lamp", name = "Lamp" }]
item = [{ id = "auth:/yard/air/stone/r4-16-16/site-0/lamp", kind = "lamp", position = [2.0, 2.0] }]
player = [{ id = "auth:/yard/player", body = "auth:/yard/air/stone", position = [0.0, 0.0, 1.0] }]
""",
}
## The corners of a made file, which is two triangles. One of them is not at a side of their box.
const CORNERS: Array[Vector3] = [
	Vector3(-0.2, 0, -0.2), Vector3(0.2, 0, 0.2), Vector3(0.123, 0.0345, 0.0567),
	Vector3(-0.2, 0.1, 0.2), Vector3(0.2, 0.1, 0.2), Vector3(0.2, 0, -0.2),
]
## Where the outer node of a made file is. The one with the mesh is in it. With this number a corner
## of a `container` at -0.1 m comes out a little lower.
const SHIFT := Vector3(0, 0.45, 0)
## The colours of the table in `docs/pieces.md`.
const COLOURS: Dictionary[Color, Array] = {
	Palette.WARM_WHITE: [0.8879, 0.8632, 0.7913], Palette.LIGHT_GREY: [0.5841, 0.6038, 0.6240],
	Palette.GRAPHITE: [0.0273, 0.0296, 0.0331], Palette.BARE_METAL: [0.2542, 0.2664, 0.2831],
	Palette.SAFETY_ORANGE: [0.8879, 0.1441, 0.0110], Palette.SIGNAL_YELLOW: [0.9131, 0.5520, 0.0000],
	Palette.DEEP_BLUE: [0.0060, 0.0423, 0.1470], Palette.SPACE_BLACK: [0.0015, 0.0018, 0.0024],
}
## In a change of a made file: there is no such key.
const GONE := "gone"
const MESH := "meshes/0/primitives/0/"
## Changes of one value in the JSON of a good file. Each breaks a rule, and the last text is in the
## reason, which tells that rule from another one that would refuse the file too.
const BAD_VALUES: Array[Array] = [
	["animations", [], "it has `animations`"],
	["images", [], "it has `images`"],
	["textures", [], "it has `textures`"],
	["samplers", [], "it has `samplers`"],
	["buffers/0/uri", "beside.bin", "it has `uri`"],
	["materials/0/extensions", {"KHR_materials_unlit": {}}, "it has `extensions`"],
	["accessors/0/sparse", {}, "it has `sparse`"],
	[MESH + "targets", [], "it has `targets`"],
	["nodes/0/odd", {"a": [[{"uri": 1}]]}, "it has `uri`"],
	["asset/extras", {}, "it has `extras`"],
	["nodes/0/extras", {}, "it has `extras`"],
	["meshes/0/extras", {}, "it has `extras`"],
	["materials/0/extras", {}, "it has `extras`"],
	["materials", {}, "`materials` is no list of objects"],
	["materials/1", 1, "`materials` is no list of objects"],

	["asset", GONE, "no glTF 2.0"],
	["asset/version", "1.0", "no glTF 2.0"],
	["scenes", GONE, "no scene"],
	["scene", -1, "no scene"],
	["scene", 1, "no scene"],
	["scenes/0/nodes", GONE, "`nodes` in `scenes` is wrong"],
	["scenes/0/nodes/0", 9, "`nodes` in `scenes` is wrong"],
	["scenes/0/nodes/0", 0.5, "`nodes` in `scenes` is wrong"],
	["nodes/1/children", [9], "`children` in `nodes` is wrong"],
	["nodes/1/children", [0], "a node is in more than one place"],
	["scenes/0/nodes/1", 1, "a node is in more than one place"],
	["nodes/0/children", [], "a node is not in the scene"],

	["nodes/0/mesh", 9, "`mesh` in `nodes` is wrong"],
	["nodes/0/mesh", -1, "`mesh` in `nodes` is wrong"],
	["nodes/0/mesh", "0", "`mesh` in `nodes` is wrong"],
	["nodes/0/camera", 0, "it has `camera`"],
	["nodes/1/skin", 0, "it has `skin`"],
	["nodes/0/matrix", [1, 2, 3], "`matrix` in `nodes` is wrong"],
	["nodes/0/translation", [1, 2], "`translation` in `nodes` is wrong"],
	["nodes/0/rotation", [1, 2, 3], "`rotation` in `nodes` is wrong"],
	["nodes/0/scale", 2, "`scale` in `nodes` is wrong"],

	["meshes/0/primitives", GONE, "`primitives` in `meshes` is wrong"],
	["meshes/0/primitives", [], "a mesh has no `primitives`"],
	[MESH + "attributes", GONE, "`primitives` in `meshes` is wrong"],
	[MESH + "attributes/POSITION", GONE, "`primitives` in `meshes` is wrong"],
	[MESH + "indices", 99, "`primitives` in `meshes` is wrong"],
	[MESH + "material", 9, "`primitives` in `meshes` is wrong"],
	[MESH + "mode", 1, "something other than triangles"],
	[MESH + "attributes/JOINTS_0", 1, "a mesh has `JOINTS_0`"],
	[MESH + "attributes/COLOR_0", 99, "`COLOR_0` is wrong"],
	[MESH + "attributes/TANGENT", 4, "`TANGENT` does not fit"],
	[MESH + "attributes/TEXCOORD_0", 1, "`TEXCOORD_0` does not fit"],
	[MESH + "indices", 3, "the `indices` are no single whole numbers"],
	["accessors/2", {"bufferView": 5, "componentType": 5123, "count": 6, "type": "VEC2"}, "the `indices` are no single whole numbers"],
	["accessors/2/componentType", 5122, "the `indices` are no single whole numbers"],
	["accessors/2/count", 5, "a part of a triangle"],

	["materials/0/emissiveFactor", [1], "`emissiveFactor` in `materials` is wrong"],
	["materials/0/normalTexture", {"index": 0}, "it has `normalTexture`"],
	["materials/0/occlusionTexture", {"index": 0}, "it has `occlusionTexture`"],
	["materials/0/emissiveTexture", {"index": 0}, "it has `emissiveTexture`"],
	["materials/0/pbrMetallicRoughness/baseColorFactor", [1, 1, 1], "`pbrMetallicRoughness` in `materials` is wrong"],
	["materials/0/pbrMetallicRoughness/baseColorTexture", {"index": 0}, "it has `baseColorTexture`"],
	["materials/0/pbrMetallicRoughness/metallicRoughnessTexture", {"index": 0}, "it has `metallicRoughnessTexture`"],

	["accessors/0/bufferView", GONE, "`bufferView` in `accessors` is wrong"],
	["accessors/0/bufferView", 99, "`bufferView` in `accessors` is wrong"],
	["accessors/0/byteOffset", -4, "an accessor is not in its `bufferView`"],
	["accessors/4/count", 2, "an accessor is not in its `bufferView`"],
	["accessors/4/count", 0, "a `count` is not from 1 to 65536"],
	["accessors/0/type", "VEC9", "the `type` of an accessor is wrong"],
	["accessors/0/componentType", 5124, "a `componentType` is wrong"],
	["bufferViews/0/buffer", GONE, "`buffer` in `bufferViews` is wrong"],
	["bufferViews/0/buffer", 1, "`buffer` in `bufferViews` is wrong"],
	["bufferViews/0/byteOffset", -4, "a `bufferView` is not in the data"],
	["bufferViews/0/byteOffset", 1_000_000, "a `bufferView` is not in the data"],
	["bufferViews/0/byteLength", 1_000_000, "a `byteLength` is wrong"],
	["bufferViews/4/byteStride", 18, "a `byteStride` is wrong"],
	["bufferViews/4/byteStride", 256, "a `byteStride` is wrong"],
	["bufferViews/0/byteStride", 8, "a `byteStride` is wrong"],
]
## How long each list of a file can be.
const MOST: Dictionary[String, int] = {
	"scenes": 1, "buffers": 1, "nodes": 64, "meshes": 64, "materials": 8, "accessors": 512,
	"bufferViews": 512, "meshes/0/primitives": 16,
}

## The chunk with the data of the file that is being made.
var _data := PackedByteArray()
## The kinds that the made packs under `user://trial` are checked against.
var _trial := PackedStringArray()
## The box of each module kind, by the ID of its piece, of the settings whose kinds were asked last.
var _module_boxes := {}


func _initialize() -> void:
	_check_the_repository()
	_find_faults()
	await _open_the_yard()
	_check_the_kinds()
	_show_boxes()
	_show_pieces()
	_choose()
	_read_once()
	_show_the_palette()
	_refuse_values()
	_refuse_lists()
	_refuse_bytes()
	_look_at_the_indices()
	_refuse_links()
	_go_on_after_a_refusal()
	_try_the_row()

	var packs := _packs()
	var names := Array(packs).map(func(pack: String) -> String: return pack.get_file())
	names.sort()
	_expect("the packs that the list is of", names, Array(DirAccess.get_directories_at(ProjectSettings.globalize_path(PACKS))))
	var lines := _line_up(packs)
	# So that the row is in the last frames, for whoever writes them.
	for i: int in 10:
		await process_frame
	_look_at_the_row("the pieces of the repository", lines, packs)
	if _failed:
		quit(1)
		return
	for line: String in lines:
		print(line)
	print("SESSION-OK")
	quit(0)


func _check_the_repository() -> void:
	var root_of_packs := ProjectSettings.globalize_path(PACKS)
	var packs := DirAccess.get_directories_at(root_of_packs)
	_expect("the repository has the demo pack", packs.has("demo"), true)
	var total := 0
	for pack: String in packs:
		var directory := root_of_packs.path_join(pack)
		_expect("what is wrong with the pieces of the pack " + pack, _faults_in(directory, _settings()), [] as Array[String])
		total += _bytes(directory)
	_expect("all pieces together are at most 64 MiB", _fits(total), true)


func _fits(total: int) -> bool:
	return total <= MOST_BYTES


## The settings of this repository.
func _settings() -> PackedStringArray:
	var root_of_settings := ProjectSettings.globalize_path("res://../settings")
	var files := PackedStringArray()
	for name: String in DirAccess.get_directories_at(root_of_settings):
		files.append(root_of_settings.path_join(name).path_join("setting.toml"))
	return files


## The kinds that the core lists for those of these settings that list a pack.
func _kinds(pack: String, settings: PackedStringArray) -> PackedStringArray:
	var directory := ProjectSettings.globalize_path(pack).simplify_path()
	var kinds := PackedStringArray()
	_module_boxes.clear()
	for setting: String in settings:
		var core: Core = Core.new_game(setting, Main.SEED)
		if Array(core.pack_directories()).any(func(of: String) -> bool: return of.simplify_path() == directory):
			kinds.append_array(core.entity_kinds())
			_module_boxes.merge(core.module_boxes())
	return kinds


func _faults_in(pack: String, settings: PackedStringArray) -> Array[String]:
	return _faults(pack, _kinds(pack, settings))


## What breaks a rule of `docs/pieces.md` in the directory `pieces` of a pack. On a Mac, `Pieces` is the
## same directory as `pieces`. `kinds` are those that an entity can have where the pack is.
func _faults(pack: String, kinds: PackedStringArray) -> Array[String]:
	var faults: Array[String] = []
	for name: String in DirAccess.get_files_at(pack) + DirAccess.get_directories_at(pack):
		if name != "pieces" and name.nocasecmp_to("pieces") == 0:
			faults.append(name + ": it is not called pieces")
	var files := _list(pack.path_join("pieces"))
	for file: String in files:
		var id := file.get_basename()
		var why := "it is no .glb and no .json"
		match file.get_extension():
			"glb":
				why = _fault_of_a_piece(pack, id, kinds) if files.has(id + ".json") else "it has no .json"
			"json":
				why = _fault_of_texts(pack.path_join("pieces").path_join(file)) if files.has(id + ".glb") else "it has no .glb"
		if why != "ok":
			faults.append("%s: %s" % [file, why])
	return faults


## The files below a directory, hidden ones too, by their paths from there.
func _list(directory: String) -> PackedStringArray:
	var files := PackedStringArray()
	var here := DirAccess.open(directory)
	if here == null:
		return files
	here.include_hidden = true
	files.append_array(here.get_files())
	for below: String in here.get_directories():
		for file: String in _list(directory.path_join(below)):
			files.append(below.path_join(file))
	return files


func _bytes(pack: String) -> int:
	var total := 0
	for file: String in _list(pack.path_join("pieces")):
		total += FileAccess.open(pack.path_join("pieces").path_join(file), FileAccess.READ).get_length()
	return total


func _fault_of_a_piece(pack: String, id: String, kinds: PackedStringArray) -> String:
	var plain := RegEx.create_from_string("^[a-z0-9]+(-[a-z0-9]+)*$")
	var names := id.split("/")
	for part: String in names:
		if plain.search(part) == null or part.length() > 64:
			return "it has no plain name"
	if names.size() > 2 or not Kit.PIECES.has(names[0]):
		return "the client has no such kind"
	if not Kit.PIECES.has(id) and not kinds.has(id):
		return UNLISTED
	var pieces := Pieces.new([pack])
	var piece := pieces.make(id)
	var limits: Array = LIMITS[names[0]]
	# The box of the module of one kind is that of its record (ADR 0018, D6).
	if _module_boxes.has(id):
		var size: Vector3 = _module_boxes[id]
		limits = [Vector3(-size.x / 2, 0, -size.z / 2), Vector3(size.x / 2, size.y, size.z / 2), limits[2]]
	var why := pieces.refused if pieces.refused != "" else _fault_of_a_size(piece, limits)
	piece.free()
	return why


func _fault_of_a_size(piece: Node3D, limits: Array) -> String:
	var low: Vector3 = limits[0] - Vector3.ONE * SLACK
	var high: Vector3 = limits[1] + Vector3.ONE * SLACK
	var triangles := 0
	for part: Array in _look_of(piece):
		var corners: PackedVector3Array = part[0]
		for corner: Vector3 in corners:
			# A corner that is no number is not equal to itself.
			if corner.clamp(low, high) != corner:
				return "a corner is outside its box, at %s" % corner
		triangles += part[1]
	if triangles == 0:
		return "it has no triangle"
	return "ok" if triangles <= limits[2] else "it has %d triangles, more than %d" % [triangles, limits[2]]


func _fault_of_texts(path: String) -> String:
	var json := JSON.new()
	if json.parse(FileAccess.get_file_as_string(path)) != OK or json.data is not Dictionary:
		return "it is no JSON object"
	var texts: Dictionary = json.data
	var keys := texts.keys()
	keys.sort()
	if keys != TEXTS:
		return "it has not just the four texts"
	for key: String in TEXTS:
		if texts[key] is not String or str(texts[key]).strip_edges() == "":
			return "`%s` is no text or empty" % key
	return "ok"


## The rules above, on a pack of one good piece and one change at a time.
func _find_faults() -> void:
	_trial = _kinds(PACKS.path_join("demo"), _settings())
	# No pack of the repository has an item kind with the longest name.
	_trial.append("item/" + "a".repeat(64))
	var texts := {"made": "today", "tool": "this session", "inputs": "none", "terms": "ours"}
	var good := {"container.glb": _file(_good()), "container.json": JSON.stringify(texts)}
	_expect_fault("a good piece", good, {}, "")
	_expect_fault("a scene", good, {"container.tscn": "x"}, "container.tscn: it is no .glb and no .json")
	_expect_fault("a hidden file", good, {".DS_Store": "x"}, ".DS_Store: it is no .glb and no .json")
	_expect_fault("no texts", good, {"container.json": null}, "container.glb: it has no .json")
	_expect_fault("texts alone", good, {"container.glb": null}, "container.json: it has no .glb")
	_expect_fault("a file that the client refuses", good, {"container.glb": "x"}, "container.glb: trial/pieces/container.glb: it is no binary glTF 2.0")
	var names: Dictionary[String, String] = {
		"Container": "it has no plain name", "building/bunk house": "it has no plain name", "item/a--b": "it has no plain name",
		"item/" + "a".repeat(65): "it has no plain name", "building/house/roof": "the client has no such kind",
		"hat": "the client has no such kind", "building/house": "", "item/hand-lamp": "", "item/" + "a".repeat(64): "",
		"building/hosue": UNLISTED, "building/shed": UNLISTED, "item/lamp": UNLISTED,
		# The parts of the body plans, which the core has for the generated systems of the demo.
		"animal": "", "animal/quadruped-limb": "", "animal/winged-wing": "",
		"animal/quadruped-wing": UNLISTED, "animal/biped-tail": UNLISTED, "animal/serpent-trunk": UNLISTED,
		"beast/biped-limb": "the client has no such kind",
		# The module kinds of the demo, also one that its ship does not have.
		"module": "", "module/engine": "", "module/heavy-engine": "",
		"module/warp-core": UNLISTED, "module/engine/nozzle": "the client has no such kind",
		# A vehicle of the kind of the demo's pack line, and of a kind that no line can have.
		"vehicle": "", "vehicle/train": "", "vehicle/rocket": UNLISTED, "vehicle/train/wheel": "the client has no such kind",
	}
	# The corners of a part are about its middle, and those of `good` above its place.
	var corners_of_a_part: Array[Vector3] = []
	corners_of_a_part.assign(CORNERS.map(func(corner: Vector3) -> Vector3: return corner - SHIFT))
	var part := _file(_good(corners_of_a_part))
	for name: String in names:
		var files := {name + ".glb": part if name.begins_with("animal") else good["container.glb"], name + ".json": good["container.json"]}
		_expect_fault("the name " + name, {}, files, "%s.glb: %s" % [name, names[name]] if names[name] != "" else "")

	var bad_texts: Dictionary[String, String] = {
		"[]": "it is no JSON object", "{": "it is no JSON object",
		JSON.stringify(texts.merged({"more": "x"})): "it has not just the four texts",
		JSON.stringify(texts.merged({"tool": " "}, true)): "`tool` is no text or empty",
		JSON.stringify(texts.merged({"made": 2026}, true)): "`made` is no text or empty",
	}
	texts.erase("terms")
	bad_texts[JSON.stringify(texts)] = "it has not just the four texts"
	for text: String in bad_texts:
		_expect_fault("the texts " + text, good, {"container.json": text}, "container.json: " + bad_texts[text])

	var no_number: Array[Vector3] = [Vector3(NAN, 0, 0), Vector3.UP * 0.3, Vector3.ZERO]
	_expect_fault("a corner that is no number", good, {"container.glb": _file(_good(no_number))}, "container.glb: a corner is outside its box")
	var empty := _file(_changed(_good(), "nodes/1/mesh", GONE))
	_expect_fault("a piece without a mesh", good, {"container.glb": empty}, "container.glb: it has no triangle")
	# The box of `module/<kind>` is that of its record. The heavy engine of the demo is one cell by two
	# along the ship by one, and the triangles are those of every module.
	var low_of_two := Vector3(-1.5, 0, -3)
	var high_of_two := Vector3(1.5, 3, 3)
	_expect_size("module/heavy-engine", low_of_two, high_of_two, "")
	for axis: int in 3:
		var over := Vector3.ZERO
		over[axis] = 0.002
		_expect_size("module/heavy-engine", low_of_two - over, high_of_two, "a corner is outside its box")
		_expect_size("module/heavy-engine", low_of_two, high_of_two + over, "a corner is outside its box")
	var too_many: Array[Vector3] = []
	for i: int in 3 * 3001:
		too_many.append(Vector3.ZERO)
	_expect_piece("module/heavy-engine", too_many, "it has 3001 triangles, more than 3000")

	for kind: String in Kit.PIECES:
		var x: float = TABLE[kind][0]
		var z: float = TABLE[kind][1]
		var bottom: float = TABLE[kind][2]
		var top: float = TABLE[kind][3]
		var low := Vector3(-x, bottom, -z)
		var high := Vector3(x, top, z)
		_expect_size(kind, low, high, "")
		for axis: int in 3:
			var over := Vector3.ZERO
			over[axis] = 0.002
			_expect_size(kind, low - over, high, "a corner is outside its box")
			_expect_size(kind, low, high + over, "a corner is outside its box")
		var most: int = TABLE[kind][4]
		var corners: Array[Vector3] = []
		for i: int in 3 * most:
			corners.append(Vector3.ZERO)
		_expect_piece(kind, corners, "")
		corners.append_array([Vector3.ZERO, Vector3.ZERO, Vector3.ZERO])
		_expect_piece(kind, corners, "it has %d triangles, more than %d" % [most + 1, most])

	_clear("user://trial")
	_write("user://trial/pieces/site/ruin.glb", "")
	FileAccess.open("user://trial/pieces/site/ruin.glb", FileAccess.READ_WRITE).resize(MOST_BYTES + 1)
	_expect("the bytes of the pieces of a pack", _bytes("user://trial"), MOST_BYTES + 1)
	_expect("64 MiB are not too much", _fits(67_108_864), true)
	_expect("a byte more is", _fits(67_108_865), false)

	for name: String in ["Pieces", "PIECES", "pieceS"]:
		_clear("user://trial")
		DirAccess.make_dir_recursive_absolute("user://trial")
		var pack := DirAccess.open("user://trial")
		match name:
			"Pieces":
				pack.make_dir(name)
			"PIECES":
				_write("user://trial/PIECES", "a file")
			"pieceS":
				pack.create_link("nowhere", name)
		_expect("the faults of a pack with " + name, _faults("user://trial", _trial), [name + ": it is not called pieces"] as Array[String])
	_clear("user://trial")


func _expect_size(kind: String, low: Vector3, high: Vector3, why: String) -> void:
	_expect_piece(kind, [low, high, (low + high) / 2] as Array[Vector3], why)


func _expect_piece(kind: String, corners: Array[Vector3], why: String) -> void:
	var moved: Array[Vector3] = []
	for corner: Vector3 in corners:
		moved.append(corner - SHIFT)
	var files := {kind + ".glb": _file(_good(moved)), kind + ".json": ANY_TEXTS}
	_expect_fault("%s with %d corners, two of them at %s and %s" % [kind, corners.size(), corners[0], corners[1]], {}, files, "%s.glb: %s" % [kind, why] if why != "" else "")


## `change` has the files that differ, and `null` for one that is not there. An empty text wants no
## fault, and another one just the fault that starts so.
func _expect_fault(what: String, good: Dictionary, change: Dictionary, want: String) -> void:
	_clear("user://trial")
	var files := good.merged(change, true)
	for name: String in files:
		if files[name] != null:
			_write("user://trial/pieces/" + name, files[name])
	var faults := _faults("user://trial", _trial)
	if want == "":
		_expect("the faults of " + what, faults, [] as Array[String])
	elif faults.size() != 1 or not faults[0].begins_with(want):
		_expect("the faults of " + what, faults, [want])


func _open_the_yard() -> void:
	for name: String in FILES:
		_write("user://yard/" + name, FILES[name])
	var path: String = ProjectSettings.get_setting("application/run/main_scene")
	var main_scene: PackedScene = load(path)
	_scene = main_scene.instantiate()
	_scene.setting = YARD
	root.add_child(_scene)
	if not _scene.is_node_ready():
		await _scene.ready
	_scene.set_physics_process(false)
	# The ground is not what this looks at, and it takes the most time of a start.
	_scene.terrain.offsets = PackedFloat64Array([-1.0, 0.0, 1.0])
	await process_frame
	var directories: Array = ["first", "second", "world"].map(func(name: String) -> String: return ProjectSettings.globalize_path("user://yard/" + name))
	_expect("the directories of the packs, in load order", _scene.core.pack_directories(), PackedStringArray(directories))


## The kinds that the core lists are those of its entities. And a pack is checked against the kinds of
## the settings that list it: the yard has lamps, which the demo does not know.
func _check_the_kinds() -> void:
	var kinds := Array(_scene.core.entity_kinds())
	_expect("the kinds of the yard", kinds, [
		"site/settlement", "site/ruin", "site/cave", "site/wild", "site/anomaly", "building/house",
		"building/workshop", "building/store", "building/ruin", "building/shelter", "container", "item/lamp", "resident",
		# The vehicles of the three kinds of generated lines.
		"vehicle/tram", "vehicle/train", "vehicle/bus",
	])
	for entity: Dictionary in _scene.core.nearby(200.0, _scene.origin):
		var kind: String = entity["kind"]
		_expect("the kind of an entity is listed: " + kind, kinds.has(kind), true)

	var pack := "user://yard/world"
	var with_the_yard := _settings() + PackedStringArray([ProjectSettings.globalize_path(YARD)])
	_show({"world/pieces/item/lamp.glb": _file(_good()), "world/pieces/item/lamp.json": ANY_TEXTS})
	_expect("no setting of the repository lists the yard", _faults_in(pack, _settings()), ["item/lamp.glb: " + UNLISTED] as Array[String])
	_expect("the yard has lamps", _faults_in(pack, with_the_yard), [] as Array[String])
	_show({"world/pieces/item/hand-lamp.glb": _file(_good()), "world/pieces/item/hand-lamp.json": ANY_TEXTS})
	_expect("the yard has none of the kinds of the demo", _faults_in(pack, with_the_yard), ["item/hand-lamp.glb: " + UNLISTED] as Array[String])


func _show_boxes() -> void:
	_show({})
	for kind: String in ["site/settlement", "building/house", "building/workshop", "item/lamp"]:
		_expect("without a file it is the boxes: " + kind, _seen(kind), _boxes(kind))
	_expect("no line without a file", _readout("Pieces"), "")


func _show_pieces() -> void:
	var bytes := _file(_good())
	_show({"first/pieces/site.glb": bytes, "second/pieces/building.glb": bytes, "world/pieces/item/lamp.glb": bytes, "first/pieces/vehicle/train.glb": bytes})
	var corners := PackedVector3Array(CORNERS)
	for i: int in corners.size():
		corners[i] += SHIFT
	var file := [[corners, 2, Palette.SAFETY_ORANGE.to_html()]]
	for kind: String in ["site/settlement", "building/house", "building/workshop", "item/lamp"]:
		_expect("the piece of a file in place of the boxes: " + kind, _seen(kind), file)
	# The yard has no vehicle near, so the piece is made here.
	var train := _scene.pieces.make("vehicle/train")
	_expect("the piece of a file in place of the boxes: vehicle/train", _look_of(train), file)
	train.free()
	_expect("no line with good files", _readout("Pieces"), "")
	_show({"first/pieces/other.glb": bytes})
	var directory := ProjectSettings.globalize_path("user://yard/first")
	var other := Pieces.new([directory]).make("other")
	_expect("a kind that the kit does not have stays a plain box", _look_of(other), _boxes("other"))
	other.free()


func _choose() -> void:
	var white := _file(_coloured(COLOURS[Palette.WARM_WHITE]))
	var blue := _file(_coloured(COLOURS[Palette.DEEP_BLUE]))
	_show({"first/pieces/building/house.glb": white, "second/pieces/building.glb": blue})
	_expect("the more exact name wins over the later pack", _colour("building/house"), Palette.WARM_WHITE.to_html())
	_expect("and the other kinds have the other", _colour("building/workshop"), Palette.DEEP_BLUE.to_html())
	_show({"first/pieces/building.glb": white, "second/pieces/building.glb": blue})
	_expect("the last pack wins", _colour("building/house"), Palette.DEEP_BLUE.to_html())
	_show({"first/pieces/building/house.glb": white, "second/pieces/building/house.glb": blue})
	_expect("the last pack wins with an exact name", _colour("building/house"), Palette.DEEP_BLUE.to_html())
	_expect("an exact name is for its kind alone", _seen("building/workshop"), _boxes("building/workshop"))


func _read_once() -> void:
	_show({"first/pieces/building.glb": _file(_good())})
	_clear("user://yard/first/pieces")
	var later := _scene.pieces.make("building/house")
	_expect("a file is read once for a game", _look_of(later), _seen("building/house"))
	later.free()
	_scene.start(_scene.core)
	_expect("the next game reads it again", _seen("building/house"), _boxes("building/house"))


func _show_the_palette() -> void:
	for colour: Color in COLOURS:
		_show({"first/pieces/building.glb": _file(_coloured(COLOURS[colour]))})
		_expect("the numbers of a colour in docs/pieces.md", _colour("building/house"), colour.to_html())


func _refuse_values() -> void:
	for change: Array in BAD_VALUES:
		var path: String = change[0]
		var why: String = change[2]
		_refuse("%s = %s" % [path, change[1]], _file(_changed(_good(), path, change[1])), why)
	var far := _changed(_good(), "scenes/0/nodes/1", 2)
	_refuse("a node with no place", _file(_changed(far, "nodes/2", {"translation": [1e300, 0, 0]})), "not finite")
	# The object of the file is level 1, and what a node has as its name starts at level 4.
	var name: Variant = 0
	for i: int in 12:
		name = [name]
	_show({"first/pieces/building.glb": _file(_changed(_good(), "nodes/0/name", name))})
	_expect("no line with 16 levels", _readout("Pieces"), "")
	_refuse("17 levels", _file(_changed(_good(), "nodes/0/name", [name])), "it is nested more than 16 deep")
	var odd := "a\n\u001b[31m\u202e" + "x".repeat(300)
	var escaped := JSON.stringify(_changed(_good(), odd, [])).replace("\u202e", "\\u202e")
	_refuse("a name with odd characters", _file_of(escaped.to_ascii_buffer()), "it has `a??[31m?%s`" % "x".repeat(32))
	var part := _changed(_good(CORNERS.slice(0, 4)), MESH + "indices", GONE)
	_refuse("4 corners without indices", _file(part), "a part of a triangle")


## Each list is as long as it can be, and then one longer.
func _refuse_lists() -> void:
	for path: String in MOST:
		var gltf := _good()
		var list: Array = _at(gltf, path)
		var roots: Array = _at(gltf, "scenes/0/nodes")
		while list.size() < MOST[path]:
			list.append(list[-1])
			if path == "nodes":
				roots.append(list.size() - 1)
		# 64 meshes have more than 16 primitives, so nothing shows that so many are let through.
		if path != "meshes":
			_show({"first/pieces/building.glb": _file(gltf)})
			_expect("no line with %d %s" % [MOST[path], path], _readout("Pieces"), "")
		list.append(list[-1])
		if path == "nodes":
			roots.append(list.size() - 1)
		_refuse("too many " + path, _file(gltf), "it has more than %d `%s`" % [MOST[path], path.get_file()])
	var parts := []
	for i: int in 16:
		parts.append(_at(_good(), "meshes/0/primitives/0"))
	_refuse("17 primitives in two meshes", _file(_changed(_good(), "meshes/1", {"primitives": parts})), "it has more than 16 `primitives`")

	# All parts together. Indices come in threes, so 65,535 is the most that a file can have.
	_show({"first/pieces/building.glb": _file(_parts([32_768, 32_768], [3, 3]))})
	_expect("no line with 65,536 corners in all", _readout("Pieces"), "")
	_refuse("65,537 corners in all", _file(_parts([32_768, 32_769], [3, 3])), "it has more than 65536 corners")
	_show({"first/pieces/building.glb": _file(_parts([3, 3], [32_769, 32_766]))})
	_expect("no line with 65,535 indices in all", _readout("Pieces"), "")
	_refuse("65,538 indices in all", _file(_parts([3, 3], [32_769, 32_769])), "it has more than 65536 `indices`")


## The JSON of a file with a mesh for each number of corners and of indices, all out of the same bytes.
func _parts(corners: Array[int], indices: Array[int]) -> Dictionary:
	var gltf := _good()
	_data.clear()
	_data.resize(4 * 32_769)
	_changed(gltf, "bufferViews", [{"buffer": 0, "byteLength": _data.size(), "byteStride": 4}])
	var accessors := []
	var meshes := []
	for i: int in corners.size():
		accessors.append({"bufferView": 0, "componentType": 5121, "count": corners[i], "type": "VEC3"})
		accessors.append({"bufferView": 0, "componentType": 5121, "count": indices[i], "type": "SCALAR"})
		meshes.append({"primitives": [{"attributes": {"POSITION": 2 * i}, "indices": 2 * i + 1}]})
	_changed(gltf, "accessors", accessors)
	return _changed(gltf, "meshes", meshes)


func _refuse_bytes() -> void:
	var good := _file(_good())
	var length := good.decode_u32(12)
	_refuse("an empty file", PackedByteArray(), "no binary glTF 2.0")
	_refuse("the start of a file", good.slice(0, 20), "no binary glTF 2.0")
	_refuse("another magic number", _patched(good, 0, 0x46546C68), "no binary glTF 2.0")
	_refuse("another version", _patched(good, 4, 1), "no binary glTF 2.0")
	_refuse("another length", _patched(good, 8, good.size() + 4), "not as long as it says")
	_refuse("another first chunk", _patched(good, 16, 0x4E4F534B), "not one chunk of JSON and one of data")
	_refuse("another second chunk", _patched(good, 24 + length, 0x004E4943), "not one chunk of JSON and one of data")
	_refuse("a first chunk past the end", _patched(good, 12, 60_000), "not one chunk of JSON and one of data")
	_refuse("a second chunk past the end", _patched(good, 20 + length, good.size()), "not one chunk of JSON and one of data")
	var third := good + PackedInt32Array([4, 0x004E4942, 0]).to_byte_array()
	_refuse("a third chunk", _patched(third, 8, third.size()), "not one chunk of JSON and one of data")

	var no_mesh := _good()
	for path: String in ["nodes/1/mesh", "meshes", "materials", "accessors", "bufferViews"]:
		_changed(no_mesh, path, GONE)
	_data.resize(1)
	_show({"first/pieces/building.glb": _file(no_mesh)})
	_expect("no line with 1 byte of data", _readout("Pieces"), "")
	_data.clear()
	_refuse("no byte of data", _file(no_mesh), "its data is empty")

	var text := JSON.stringify(_good()).to_utf8_buffer()
	_refuse("a text that is no JSON", _file_of(text.slice(1)), "its JSON is broken")
	_refuse("a text after the JSON", _file_of(text + "x".to_utf8_buffer()), "its JSON is broken")
	_refuse("a list in place of the object", _file_of("[]".to_utf8_buffer()), "its JSON is broken")
	_refuse("a zero in the JSON", _file_of(text + PackedByteArray([0, 1, 2, 3])), "its JSON has a zero")
	# Godot would log a line for each of these but the whole letter, and the runner fails a session with one.
	_refuse("a byte that is no UTF-8", _named([0xFF]), "its JSON is not plain ASCII")
	_refuse("the first byte that is not ASCII", _named([0x80]), "its JSON is not plain ASCII")
	_refuse("the start of a letter", _named([0xE2, 0x82]), "its JSON is not plain ASCII")
	_refuse("a whole letter", _named([0xC3, 0xA4]), "its JSON is not plain ASCII")
	_refuse("the escape of a zero", _named("\\u0000".to_ascii_buffer()), "its JSON has a zero")
	_show({"first/pieces/building.glb": _named("\\u00e4".to_ascii_buffer())})
	_expect("no line with the escape of a letter", _readout("Pieces"), "")
	while text.size() < 64 * 1024:
		text.append(32)
	_show({"first/pieces/building.glb": _file_of(text)})
	_expect("no line with 64 KiB of JSON", _readout("Pieces"), "")
	_refuse("more than 64 KiB of JSON", _file_of(text + " ".to_utf8_buffer()), "its JSON has more than 64 KiB")

	var gltf := _good()
	_data.resize(4 * 1024 * 1024 - _file(gltf).size() + _data.size())
	_show({"first/pieces/building.glb": _file(gltf)})
	_expect("no line with 4 MiB", _readout("Pieces"), "")
	_data.resize(_data.size() + 4)
	_refuse("more than 4 MiB", _file(gltf), "it has more than 4 MiB")

	gltf = _good()
	_changed(gltf, "accessors/6", {"bufferView": 6, "componentType": 5121, "count": 65_538, "type": "SCALAR"})
	_changed(gltf, "bufferViews/6", {"buffer": 0, "byteOffset": _data.size(), "byteLength": 65_538})
	_data.resize(_data.size() + 65_540)
	_refuse("65,538 indices", _file(_changed(gltf, MESH + "indices", 6)), "a `count` is not from 1 to 65536")
	var endless := CORNERS.duplicate()
	endless[2] = Vector3(INF, 0, 0)
	_refuse("a corner that is not finite", _file(_good(endless)), "not finite")


## The indices of each type, with numbers between them that are none, so that whoever reads them has to
## follow the `byteOffset` and the `byteStride`. The wrong one is the first that is none, or, where an
## index has more bytes, one that looks right in the lower half of them.
func _look_at_the_indices() -> void:
	var wrong: Dictionary[int, int] = {5121: CORNERS.size(), 5123: 0x100, 5125: 0x1_0000}
	for type: int in wrong:
		for last: int in [CORNERS.size() - 1, wrong[type]]:
			var gltf := _good()
			var width: int = {5121: 1, 5123: 2, 5125: 4}[type]
			var start := _data.size()
			for index: int in [0, 1, 2, 3, 4, last]:
				var entry := PackedInt32Array([index, -1]).to_byte_array()
				_data.append_array(PackedByteArray([255, 255, 255, 255]) + entry.slice(0, width) + entry.slice(4, 8 - width))
			_changed(gltf, "bufferViews/6", {"buffer": 0, "byteOffset": start, "byteLength": _data.size() - start, "byteStride": 8})
			_changed(gltf, "accessors/2", {"bufferView": 6, "byteOffset": 4, "componentType": type, "count": 6, "type": "SCALAR"})
			if last == wrong[type]:
				_refuse("an index past the last corner, of type %d" % type, _file(gltf), "an index is past the last corner")
				continue
			_show({"first/pieces/building.glb": _file(gltf)})
			_expect("no line with indices of type %d" % type, _readout("Pieces"), "")


func _refuse_links() -> void:
	var elsewhere := ProjectSettings.globalize_path("user://elsewhere")
	_write("user://elsewhere/building/house.glb", _file(_good()))
	for place: String in ["pieces", "pieces/building", "pieces/building/house.glb"]:
		_show({})
		var link := ProjectSettings.globalize_path("user://yard/first").path_join(place)
		DirAccess.make_dir_recursive_absolute(link.get_base_dir())
		var target := elsewhere.path_join(place.trim_prefix("pieces").trim_prefix("/"))
		_expect("a link is made", DirAccess.open(elsewhere).create_link(target, link), OK)
		_scene.start(_scene.core)
		_expect("the boxes with a link at " + place, _seen("building/house"), _boxes("building/house"))
		_expect("the line with a link at " + place, _readout("Pieces").get_slice(": ", 1), "`%s` is a link" % place)
	_show({})


func _go_on_after_a_refusal() -> void:
	var good := _file(_good())
	_show({"second/pieces/building/house.glb": good.slice(4), "first/pieces/building/house.glb": good.slice(0, -4), "first/pieces/building.glb": good})
	_expect("the next choice after files that are refused", _colour("building/house"), Palette.SAFETY_ORANGE.to_html())
	_expect("the line has the first reason", _readout("Pieces"), "second/pieces/building/house.glb: it is no binary glTF 2.0")
	_scene._process(0)
	_expect("the line stays", _readout("Pieces"), "second/pieces/building/house.glb: it is no binary glTF 2.0")
	_write("user://odd\n\u001b/pieces/item.glb", "x")
	var pieces := Pieces.new([ProjectSettings.globalize_path("user://odd\n\u001b")])
	pieces.make("item").free()
	_expect("the name of a pack's directory in the line", pieces.refused, "odd??/pieces/item.glb: it is no binary glTF 2.0")


func _try_the_row() -> void:
	var small := _file(_good())
	var large := _file(_good(CORNERS + CORNERS))
	_expect_row("no piece", {}, {})
	var second := "second/pieces/container.glb, %d bytes, 4 triangles" % large.size()
	_expect_row("a piece in two packs", {"first/pieces/container.glb": small, "second/pieces/container.glb": large}, {"container": second})
	var house := "first/pieces/building/house.glb, %d bytes, 2 triangles" % small.size()
	_expect_row("a more exact name", {"first/pieces/building/house.glb": small}, {"building/house": house})


## `change` has what the lines say of the IDs that are not shown as boxes.
func _expect_row(what: String, files: Dictionary, change: Dictionary) -> void:
	_show(files)
	var packs := _scene.core.pack_directories()
	var lines := _line_up(packs)
	var texts := {}
	for kind: String in Kit.PIECES:
		texts[kind] = "boxes"
	texts.merge(change, true)
	texts.sort()
	var want := PackedStringArray()
	for id: String in texts:
		want.append("%s: %s" % [id, texts[id]])
	_expect("the lines with " + what, lines, want)
	_look_at_the_row(what, want, packs)


## The post and the pieces of these lines stand side by side, and the camera sees all of each.
func _look_at_the_row(what: String, lines: PackedStringArray, packs: PackedStringArray) -> void:
	what = "in the row with %s: " % what
	var row := _scene.get_node("Entities").get_children()
	_expect(what + "how many stand there", row.size(), lines.size() + 1)
	_expect(what + "the view is that of the camera", root.get_camera_3d(), _scene.camera)
	_expect(what + "the light of the star by day", _scene.sky.light.visible and _scene.sky.light.light_energy == 1, true)
	_expect(what + "the star is on the side of the fronts", _scene.sky.light.global_basis.z.z > 0, true)
	_expect(what + "the lines of the game are away", _scene.overlay.is_visible_in_tree(), false)
	var end := -INF
	for i: int in mini(row.size(), lines.size() + 1):
		var thing: Node3D = row[i]
		var id := lines[i - 1].get_slice(": ", 0) if i > 0 else "the post"
		var box := _box_of(thing)
		if i == 0:
			_expect(what + "how high the post is", snappedf(box.end.y, 0.001), 1.8)
		else:
			var made := Pieces.new(packs).make(id)
			_expect(what + "what the client shows for " + id, _look_of(thing), _look_of(made))
			made.free()
		_expect(what + "visible is " + id, thing.is_visible_in_tree(), true)
		# The check of the ground below does not see a row that is moved up together with its ground.
		_expect(what + "on the ground is " + id, thing.position.y, 0.0)
		var under: Array[float] = []
		# These four of its eight corners are the bottom.
		for corner: int in [0, 1, 4, 5]:
			under.append(_ground_at(thing.global_position + box.get_endpoint(corner)))
		under.append(_ground_at(thing.global_position))
		_expect(what + "the ground at its corners and its middle is as high as " + id, under, under.map(func(_height: float) -> float: return thing.global_position.y))
		_expect(what + "with its front in line is " + id, thing.position.z + box.end.z, 0.0)
		_expect(what + "right of the one before it is " + id, thing.position.x + box.position.x > end, true)
		end = thing.position.x + box.end.x
		var corners := range(8).map(func(corner: int) -> Vector3: return thing.position + box.get_endpoint(corner))
		_expect(what + "the camera sees " + id, corners.all(_scene.camera.is_position_in_frustum), true)


## How high the ground is that the camera draws above or below a place, or NAN where it draws none.
func _ground_at(place: Vector3) -> float:
	var terrain := _scene.terrain
	if terrain.mesh == null or not terrain.is_visible_in_tree() or terrain.layers & _scene.camera.cull_mask == 0:
		return NAN
	var corners := terrain.global_transform * terrain.mesh.get_faces()
	for i: int in range(0, corners.size(), 3):
		# Godot draws the side from which the corners go round clockwise.
		if (corners[i + 2] - corners[i]).cross(corners[i + 1] - corners[i]).y <= 0:
			continue
		var hit: Variant = Geometry3D.ray_intersects_triangle(Vector3(place.x, 100, place.z), Vector3.DOWN, corners[i], corners[i + 1], corners[i + 2])
		if hit is Vector3:
			var ground: Vector3 = hit
			return snappedf(ground.y, 0.001)
	return NAN


## Every pack in `packs/`. The packs of the demo are the last, in load order, so that the client chooses
## among their files as in the game.
func _packs() -> PackedStringArray:
	var demo: Core = Core.new_game(ProjectSettings.globalize_path("res://../settings/demo/setting.toml"), Main.SEED)
	var last: Array = Array(demo.pack_directories()).map(func(pack: String) -> String: return pack.simplify_path())
	var root_of_packs := ProjectSettings.globalize_path(PACKS).simplify_path()
	var packs := PackedStringArray()
	for name: String in DirAccess.get_directories_at(root_of_packs):
		if root_of_packs.path_join(name) not in last:
			packs.append(root_of_packs.path_join(name))
	return packs + PackedStringArray(last)


## Stands a post of 1.8 m and what the client shows for each ID in a row, in the order of the IDs, in
## front of the camera of the scene and in its light by day. Gives a line for each ID.
func _line_up(packs: PackedStringArray) -> PackedStringArray:
	var entities := _scene.get_node("Entities")
	for node: Node in entities.get_children():
		node.free()
	_scene.nodes.clear()
	# Or the scene would show its game again.
	_scene.set_process(false)
	_scene.overlay.hide()
	# The marks of a site would stand among the pieces.
	var marks: Node3D = _scene.get_node("Marks")
	marks.hide()

	var ids := Kit.PIECES.keys()
	for pack: String in packs:
		for file: String in _list(pack.path_join("pieces")):
			if file.get_extension() == "glb" and not ids.has(file.get_basename()):
				ids.append(file.get_basename())
	ids.sort()
	var lines := PackedStringArray()
	var row: Array[Node3D] = [_post()]
	var pieces := Pieces.new(packs)
	for id: String in ids:
		var piece := pieces.make(id)
		row.append(piece)
		var what := "boxes"
		var path := pieces.file_for(id)
		if path != "":
			var place := path.rfind("/pieces/")
			var triangles := 0
			for part: Array in _look_of(piece):
				triangles += part[1]
			what = "%s, %d bytes, %d triangles" % [path.left(place).get_file() + path.substr(place), FileAccess.get_file_as_bytes(path).size(), triangles]
		lines.append("%s: %s" % [id, what])

	var end := 0.0
	var corners: Array[Vector3] = []
	for thing: Node3D in row:
		var box := _box_of(thing)
		# The fronts are in one line, or a large piece would hide what stands beside it from the camera.
		thing.position = Vector3(end - box.position.x, 0, -box.end.z)
		end += box.size.x + 1
		entities.add_child(thing)
		for corner: int in 8:
			corners.append(thing.position + box.get_endpoint(corner))

	var ground := PackedVector3Array()
	for north: int in [-1000, 0, 1000]:
		for east: int in [-1000, 0, 1000]:
			ground.append(Vector3(east, 0, -north))
	_scene.terrain.show_ground(ground)
	# High behind the camera, and a little to the left.
	_scene.sky.show_bodies([{"id": "star", "kind": "star", "direction": Vector3(-0.2, 0.7, 0.7).normalized(), "angular_radius": 0.005}])
	_scene.camera.fov = 30
	_scene.camera.rotation = Vector3(-0.2, 0, 0)
	_scene.camera.position = Vector3((end - 1) / 2, 1, 0)
	for step: int in 2000:
		if corners.all(_scene.camera.is_position_in_frustum):
			break
		_scene.camera.position += _scene.camera.basis.z
	return lines


func _post() -> Node3D:
	var shape := BoxMesh.new()
	shape.size = Vector3(0.1, 1.8, 0.1)
	var part := MeshInstance3D.new()
	part.mesh = shape
	part.position.y = 0.9
	var post := Node3D.new()
	post.add_child(part)
	return post


## The box around a piece, and around its place.
func _box_of(piece: Node3D) -> AABB:
	var box := AABB()
	for part: Array in _look_of(piece):
		for corner: Vector3 in part[0]:
			box = box.expand(corner)
	return box


## Starts the game anew with just these files in the packs of the yard.
func _show(files: Dictionary) -> void:
	for pack: String in ["first", "second", "world"]:
		_clear("user://yard/%s/pieces" % pack)
	for name: String in files:
		_write("user://yard/" + name, files[name])
	_scene.start(_scene.core)


func _refuse(what: String, bytes: PackedByteArray, why: String) -> void:
	_show({"first/pieces/building.glb": bytes})
	if _seen("building/house") != _boxes("building/house"):
		_expect("the boxes in place of a file with " + what, "something else", "the boxes")
	var line := _readout("Pieces")
	if not (line.begins_with("first/pieces/building.glb: ") and line.contains(why)):
		_expect("the line for a file with " + what, line, why)


## The node that the scene has for the entity of a kind.
func _node(kind: String) -> Node3D:
	var near: Array[Dictionary] = _scene.core.nearby(200.0, _scene.origin)
	for entity: Dictionary in near:
		if entity["kind"] == kind:
			return _scene.nodes[entity["id"]]
	_expect("near the player is " + kind, false, true)
	return null


func _seen(kind: String) -> Array:
	return _look_of(_node(kind))


func _boxes(kind: String) -> Array:
	var piece := Kit.make(kind)
	var look := _look_of(piece)
	piece.free()
	return look


func _colour(kind: String) -> String:
	return _seen(kind)[0][2]


## Of each part of a piece: where its corners are from the piece, its triangles and its colour.
func _look_of(piece: Node3D) -> Array:
	var look := []
	for part: MeshInstance3D in piece.find_children("*", "MeshInstance3D", true, false):
		var place := Transform3D.IDENTITY
		var node: Node3D = part
		while node != piece:
			place = node.transform * place
			node = node.get_parent()
		for i: int in part.mesh.get_surface_count():
			var arrays := part.mesh.surface_get_arrays(i)
			var corners: PackedVector3Array = arrays[Mesh.ARRAY_VERTEX]
			var indices: Variant = arrays[Mesh.ARRAY_INDEX]
			@warning_ignore("integer_division")
			var triangles: int = (len(indices) if indices is PackedInt32Array else corners.size()) / 3
			var material: StandardMaterial3D = part.mesh.surface_get_material(i)
			look.append([place * corners, triangles, material.albedo_color.to_html() if material != null else ""])
	return look


## The JSON of a file with one mesh of these corners. Its data goes to `_data`. The accessors 3 and 4
## are for changes only.
func _good(corners: Array[Vector3] = CORNERS) -> Dictionary:
	_data = PackedByteArray()
	var normals := PackedVector3Array()
	var places := PackedVector2Array()
	var indices := PackedByteArray()
	for i: int in corners.size():
		normals.append(Vector3.UP)
		places.append(Vector2.ZERO)
		indices.append_array([i & 0xFF, i >> 8])
	var views := []
	for bytes: PackedByteArray in [
		PackedVector3Array(corners).to_byte_array(), normals.to_byte_array(), indices,
		PackedVector3Array([Vector3.UP, Vector3.UP, Vector3.UP]).to_byte_array(),
		PackedFloat32Array([1, 0, 0, 1]).to_byte_array(), places.to_byte_array(),
	]:
		views.append({"buffer": 0, "byteOffset": _data.size(), "byteLength": bytes.size(), "target": 34962})
		_data.append_array(bytes)
		_data.resize(ceili(_data.size() / 4.0) * 4)
	var accessors := []
	for shape: Array in [["VEC3", 5126, corners.size()], ["VEC3", 5126, corners.size()], ["SCALAR", 5123, corners.size()], ["VEC3", 5126, 3], ["VEC4", 5126, 1], ["VEC2", 5126, corners.size()]]:
		accessors.append({"bufferView": accessors.size(), "type": shape[0], "componentType": shape[1], "count": shape[2]})
	var orange := COLOURS[Palette.SAFETY_ORANGE] + [1]
	return {
		"asset": {"version": "2.0", "generator": "session_pieces.gd"}, "scene": 0, "scenes": [{"name": "Scene", "nodes": [0]}],
		"nodes": [{"translation": [SHIFT.x, SHIFT.y, SHIFT.z], "children": [1]}, {"name": "shape", "mesh": 0}],
		"meshes": [{"primitives": [{"attributes": {"POSITION": 0, "NORMAL": 1, "TEXCOORD_0": 5}, "indices": 2, "material": 0}]}],
		"materials": [{"name": "orange", "doubleSided": true, "pbrMetallicRoughness": {"baseColorFactor": orange, "metallicFactor": 0, "roughnessFactor": 0.7}}],
		"accessors": accessors, "bufferViews": views, "buffers": [{"byteLength": _data.size()}],
	}


func _coloured(numbers: Array) -> Dictionary:
	return _changed(_good(), "materials/0/pbrMetallicRoughness/baseColorFactor", numbers + [1])


func _changed(gltf: Dictionary, path: String, value: Variant) -> Dictionary:
	var last := path.get_file()
	var above: Variant = _at(gltf, path.get_base_dir())
	if above is Array:
		var list: Array = above
		if list.size() == int(last):
			list.append(value)
		else:
			list[int(last)] = value
	elif value is String and value == GONE:
		var object: Dictionary = above
		object.erase(last)
	else:
		above[last] = value
	return gltf


## What is at a place in the JSON.
func _at(gltf: Dictionary, path: String) -> Variant:
	var at: Variant = gltf
	for step: String in path.split("/", false):
		at = at[int(step)] if at is Array else at[step]
	return at


func _file(gltf: Dictionary) -> PackedByteArray:
	return _file_of(JSON.stringify(gltf).to_utf8_buffer())


func _file_of(text: PackedByteArray) -> PackedByteArray:
	while text.size() % 4 != 0:
		text.append(32)
	var bytes := PackedInt32Array([0x46546C67, 2, 28 + text.size() + _data.size(), text.size(), 0x4E4F534A]).to_byte_array()
	return bytes + text + PackedInt32Array([_data.size(), 0x004E4942]).to_byte_array() + _data


## A file with these bytes in the name of a node.
func _named(name: PackedByteArray) -> PackedByteArray:
	var around := JSON.stringify(_changed(_good(), "nodes/0/name", "a?b")).split("?")
	return _file_of(around[0].to_ascii_buffer() + name + around[1].to_ascii_buffer())


## The bytes with another number of 32 bits at a place.
func _patched(bytes: PackedByteArray, at: int, number: int) -> PackedByteArray:
	var patched := bytes.duplicate()
	patched.encode_u32(at, number)
	return patched


## Writes a text or bytes.
func _write(path: String, what: Variant) -> void:
	DirAccess.make_dir_recursive_absolute(path.get_base_dir())
	var bytes: PackedByteArray = str(what).to_utf8_buffer() if what is String else what
	FileAccess.open(path, FileAccess.WRITE).store_buffer(bytes)


## Removes a directory with all that is in it, and no file that a link in it leads to.
func _clear(path: String) -> void:
	var here := DirAccess.open(path.get_base_dir())
	if here == null:
		return
	if not here.is_link(path.get_file()) and here.dir_exists(path.get_file()):
		var inside := DirAccess.open(path)
		inside.include_hidden = true
		for name: String in inside.get_files() + inside.get_directories():
			_clear(path.path_join(name))
	here.remove(path.get_file())
