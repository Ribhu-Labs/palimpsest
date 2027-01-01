## Which piece shows an entity, a part of an animal or a module of a ship: the one that a pack has in
## a file, or else the boxes of the kit (docs/adr/0016-client-rendering-and-floating-origin.md,
## "Pieces from a pack"). A pack can come from anyone, and a small file can crash Godot's parser of
## glTF or keep it busy for ever. So `_look_through` looks at the bytes first, and the parser gets
## only what that lets through.

const Kit := preload("res://kit.gd")

const MOST_BYTES := 4 * 1024 * 1024
const MOST_JSON := 64 * 1024
## The lists that a file can have, and how long each can be.
const LISTS: Dictionary[String, int] = {
	"scenes": 1, "nodes": 64, "meshes": 64, "materials": 8, "accessors": 512, "bufferViews": 512,
	"buffers": 1,
}
const MOST_PRIMITIVES := 16
## Levels, with the object of the file as the first and a plain value as the last. A good file needs 7.
## Godot logs an error when it makes a text, such as a name, of a value that is nested more than 101
## deep.
const MOST_DEPTH := 16
## Of the entries of an accessor, of the corners of all parts together, and of all their indices: parts
## can share their bytes, so a small file could fill the memory.
const MOST_COUNT := 65536
## No object of a file can have these. They name other files or what no piece has, need more of
## Godot's code, or are of no use to a piece.
const BANNED: Array[String] = [
	"uri", "extensions", "extras", "sparse", "targets", "camera", "skin", "baseColorTexture",
	"metallicRoughnessTexture", "normalTexture", "occlusionTexture", "emissiveTexture",
]
## What Godot reads of the objects in a list without a check of its own that is enough. The name of a
## list stands for an index into it, an array for a list of such, and a number for a list with so many
## entries. A `!` marks what has to be there.
const READ: Dictionary[String, Dictionary] = {
	"scenes": {"nodes!": ["nodes"]},
	"nodes": {"children": ["nodes"], "mesh": "meshes", "matrix": 16, "translation": 3, "rotation": 4, "scale": 3},
	"meshes": {"primitives!": [{"attributes!": {"POSITION!": "accessors"}, "indices": "accessors", "material": "materials"}]},
	"materials": {"pbrMetallicRoughness": {"baseColorFactor": 4}, "emissiveFactor": 3},
	"accessors": {"bufferView!": "bufferViews"},
	"bufferViews": {"buffer!": "buffers"},
}
## What a corner can have, and of which types.
const ATTRIBUTES: Dictionary[String, Array] = {
	"POSITION": ["VEC3"], "NORMAL": ["VEC3"], "TANGENT": ["VEC4"], "TEXCOORD_0": ["VEC2"], "TEXCOORD_1": ["VEC2"],
	"COLOR_0": ["VEC3", "VEC4"],
}
## How many numbers an entry of a type has, and how many bytes a number has, by its code.
const NUMBERS: Dictionary = {"SCALAR": 1, "VEC2": 2, "VEC3": 3, "VEC4": 4}
const WIDTHS: Dictionary = {5120.0: 1, 5121.0: 1, 5122.0: 2, 5123.0: 2, 5125.0: 4, 5126.0: 4}

## The first file that was refused, and why, or empty.
var refused := ""

## The last pack in load order is the first here.
var _directories: PackedStringArray
## What each file gave, by its path: `null` if there is none or it was refused. So each is read once.
var _pieces: Dictionary[String, PackedScene] = {}


## Takes the directories of the packs in load order.
func _init(directories: PackedStringArray) -> void:
	_directories = directories.duplicate()
	_directories.reverse()


func make(kind: String) -> Node3D:
	var path := file_for(kind)
	return _pieces[path].instantiate() if path != "" else Kit.make(kind)


## A ship of these modules, as the `layout` of `Core.ship` gives them: each at its place, the piece
## of a file if a pack has one for its kind, and else a box with its name on it. A module whose kind no
## pack has now has no size and no node, and a ship with none to show is the plain box.
## The node has the layout that it was made from as its metadata `layout`, by which the caller sees a
## change.
func make_ship(layout: Array) -> Node3D:
	var ship := Node3D.new()
	for module: Dictionary in layout:
		var size: Vector3 = module["size"]
		if size == Vector3.ZERO:
			continue
		var kind: String = module["kind"]
		var name: String = module["name"]
		var path := file_for(kind)
		var piece: Node3D = _pieces[path].instantiate() if path != "" else Kit.module(size, name)
		piece.position = module["place"]
		ship.add_child(piece)
	if ship.get_child_count() == 0:
		ship.free()
		ship = make("ship")
	ship.set_meta("layout", layout)
	return ship


## The file that shows a kind, by its path, or empty if the boxes of the kit do. A file for the exact
## kind goes before one for the part before its `/`, whichever pack has it.
func file_for(kind: String) -> String:
	var group := kind.get_slice("/", 0)
	if Kit.PIECES.has(group):
		for id: String in [kind, group]:
			for directory: String in _directories:
				var path := directory.path_join("pieces").path_join(id + ".glb")
				if not _pieces.has(path):
					_pieces[path] = _read(directory, "pieces/%s.glb" % id)
				if _pieces[path] != null:
					return path
	return ""


## The piece in a file of a pack, or `null` if there is none that can be shown.
func _read(directory: String, file: String) -> PackedScene:
	var found: Variant = _load(directory, file)
	if found is PackedScene:
		return found
	var why: String = found if found is String and found != "" else "the check of it failed"
	if found is not bool and refused == "":
		refused = "%s/%s: %s" % [_plain(directory.simplify_path().get_file()), file, why]
	return null


## A `PackedScene`, `false` if there is no file, or why it is refused. GDScript ends a function at an
## error and gives `null` or an empty text for it, so neither stands for a good file or for none.
static func _load(directory: String, file: String) -> Variant:
	var pack := DirAccess.open(directory)
	if pack == null:
		return false
	var place := ""
	for part: String in file.split("/"):
		place = place.path_join(part)
		# It can lead out of the pack.
		if pack.is_link(place):
			return "`%s` is a link" % place
	if not pack.file_exists(file):
		return false
	var opened := FileAccess.open(directory.path_join(file), FileAccess.READ)
	if opened == null:
		return "it cannot be read"
	if opened.get_length() > MOST_BYTES:
		return "it has more than 4 MiB"
	var bytes := opened.get_buffer(opened.get_length())
	var why := _look_through(bytes)
	return _parse(bytes) if why == "ok" else why


## What Godot makes of the bytes, in the form of `_load`.
static func _parse(bytes: PackedByteArray) -> Variant:
	var document := GLTFDocument.new()
	var state := GLTFState.new()
	# The path is empty, or the file could name others beside it, and a script in one of them would run.
	if document.append_from_buffer(bytes, "", state, GLTFDocument.IMPORT_FLAG_FORCE_DISABLE_MESH_COMPRESSION) != OK:
		return "Godot cannot read it"
	var piece := document.generate_scene(state)
	if piece == null:
		return "Godot makes no scene of it"
	var scene := PackedScene.new()
	scene.pack(piece)
	var is_good := _is_good(piece, Transform3D.IDENTITY)
	piece.free()
	return scene if is_good else "it makes something that is no mesh, or not finite"


static func _is_good(node: Node, above: Transform3D) -> bool:
	if node.get_class() not in ["Node3D", "MeshInstance3D"]:
		return false
	var part: Node3D = node
	var place := above * part.transform
	if part is MeshInstance3D:
		var shape: MeshInstance3D = part
		if not (place * shape.mesh.get_aabb()).is_finite():
			return false
	return place.is_finite() and node.get_children().all(_is_good.bind(place))


## `ok`, or why Godot's parser does not get these bytes. It asks the type of a value before anything
## else of it, because GDScript ends a function at a wrong one.
static func _look_through(bytes: PackedByteArray) -> String:
	if bytes.size() < 28 or bytes.slice(0, 4) != "glTF".to_ascii_buffer() or bytes.decode_u32(4) != 2:
		return "it is no binary glTF 2.0"
	if bytes.decode_u32(8) != bytes.size():
		return "it is not as long as it says"
	var length := bytes.decode_u32(12)
	if length > MOST_JSON:
		return "its JSON has more than 64 KiB"
	var start := 28 + length
	# A slice past the end is short, so a chunk that ends there is refused too.
	if bytes.slice(16, 20) != "JSON".to_ascii_buffer() \
			or bytes.slice(start - 4, start) != PackedByteArray([0x42, 0x49, 0x4E, 0]) \
			or start + bytes.decode_u32(start - 8) != bytes.size():
		return "it is not one chunk of JSON and one of data"
	if start == bytes.size():
		return "its data is empty"
	var text := bytes.slice(20, 20 + length)
	# Godot logs a line for a byte that it cannot decode, so this comes before anything decodes the text.
	for byte: int in text:
		if byte > 0x7F:
			return "its JSON is not plain ASCII"
	# A text of Godot ends at a zero, so what comes after one would not be looked at. And Godot logs a
	# line when it makes a text of the escape. An escaped backslash before `u0000` is no zero and is
	# refused too, which does no harm.
	if text.has(0) or text.get_string_from_utf8().contains("\\u0000"):
		return "its JSON has a zero"
	var json := JSON.new()
	if json.parse(text.get_string_from_utf8()) != OK or json.data is not Dictionary:
		return "its JSON is broken"
	var gltf: Dictionary = json.data
	var data := bytes.slice(start)
	for look: Callable in [_look_at_the_lists, _look_at_the_values, _look_at_the_tree, _look_at_the_data, _look_at_the_meshes]:
		var why: String = look.call(gltf, data)
		if why != "ok":
			return why
	return "ok"


static func _look_at_the_lists(gltf: Dictionary, _data: PackedByteArray) -> String:
	for key: String in gltf:
		if key == "asset" or key == "scene":
			continue
		if not LISTS.has(key):
			return "it has `%s`" % _plain(key)
		var list: Array = gltf[key] if gltf[key] is Array else [null]
		if not list.all(func(object: Variant) -> bool: return object is Dictionary):
			return "`%s` is no list of objects" % key
		if list.size() > LISTS[key]:
			return "it has more than %d `%s`" % [LISTS[key], key]
	var level: Array = [gltf]
	for depth: int in MOST_DEPTH:
		var below := []
		for value: Variant in level:
			if value is Array:
				var list: Array = value
				below.append_array(list)
			elif value is Dictionary:
				var object: Dictionary = value
				for key: String in BANNED:
					if object.has(key):
						return "it has `%s`" % key
				below.append_array(object.values())
		level = below
	return "ok" if level.is_empty() else "it is nested more than %d deep" % MOST_DEPTH


static func _look_at_the_values(gltf: Dictionary, _data: PackedByteArray) -> String:
	for list: String in READ:
		for object: Dictionary in _objects(gltf, list):
			for key: String in READ[list]:
				if not _fits(object, {key: READ[list][key]}, gltf):
					return "`%s` in `%s` is wrong" % [key.trim_suffix("!"), list]
	return "ok"


## Whether a value is what `READ` says.
static func _fits(value: Variant, want: Variant, gltf: Dictionary) -> bool:
	if want is String:
		var objects: Array = gltf.get(want, [])
		return _is_whole(value, 0, objects.size() - 1)
	if want is Dictionary:
		if value is not Dictionary:
			return false
		var object: Dictionary = value
		var keys: Dictionary = want
		for key: String in keys:
			var name := key.trim_suffix("!")
			if not (_fits(object[name], keys[key], gltf) if object.has(name) else name == key):
				return false
		return true
	if value is not Array:
		return false
	var list: Array = value
	if want is int:
		return list.size() == want
	return list.all(func(one: Variant) -> bool: return _fits(one, want[0], gltf))


## The one scene has every node once, so no node is in itself.
static func _look_at_the_tree(gltf: Dictionary, _data: PackedByteArray) -> String:
	var asset: Dictionary = gltf["asset"] if gltf.get("asset") is Dictionary else {}
	if str(asset.get("version")) != "2.0":
		return "it is no glTF 2.0"
	var scenes := _objects(gltf, "scenes")
	if scenes.size() != 1 or not _is_whole(gltf.get("scene", 0.0), 0, 0):
		return "it has no scene, or not its first one"
	var nodes := _objects(gltf, "nodes")
	var seen: Array[int] = []
	var rest: Array = [] + scenes[0]["nodes"]
	while not rest.is_empty():
		var i: int = rest.pop_back()
		if seen.has(i):
			return "a node is in more than one place"
		seen.append(i)
		rest += nodes[i].get("children", [])
	return "ok" if seen.size() == nodes.size() else "a node is not in the scene"


static func _look_at_the_data(gltf: Dictionary, data: PackedByteArray) -> String:
	var views := _objects(gltf, "bufferViews")
	for view: Dictionary in views:
		if not _is_whole(view.get("byteLength"), 1, data.size()):
			return "a `byteLength` is wrong"
		var length: int = view["byteLength"]
		if not _is_whole(view.get("byteOffset", 0.0), 0, data.size() - length):
			return "a `bufferView` is not in the data"
		if not _is_whole(view.get("byteStride", 4.0), 4, 252):
			return "a `byteStride` is wrong"
		var stride: int = view.get("byteStride", 4)
		if stride % 4 != 0:
			return "a `byteStride` is wrong"
	for accessor: Dictionary in _objects(gltf, "accessors"):
		if not (accessor.get("type") is String and NUMBERS.has(accessor["type"])):
			return "the `type` of an accessor is wrong"
		if not WIDTHS.has(accessor.get("componentType")):
			return "a `componentType` is wrong"
		if not _is_whole(accessor.get("count"), 1, MOST_COUNT):
			return "a `count` is not from 1 to %d" % MOST_COUNT
		var view := views[accessor["bufferView"]]
		var size: int = NUMBERS[accessor["type"]] * WIDTHS[accessor["componentType"]]
		var stride: int = view.get("byteStride", size)
		if stride < size:
			return "a `byteStride` is wrong"
		var length: int = view["byteLength"]
		var count: int = accessor["count"]
		if not _is_whole(accessor.get("byteOffset", 0.0), 0, length - size - stride * (count - 1)):
			return "an accessor is not in its `bufferView`"
	return "ok"


static func _look_at_the_meshes(gltf: Dictionary, data: PackedByteArray) -> String:
	var accessors := _objects(gltf, "accessors")
	var primitives: Array[Dictionary] = []
	for mesh: Dictionary in _objects(gltf, "meshes"):
		var parts := _objects(mesh, "primitives")
		if parts.is_empty():
			return "a mesh has no `primitives`"
		primitives.append_array(parts)
	if primitives.size() > MOST_PRIMITIVES:
		return "it has more than %d `primitives`" % MOST_PRIMITIVES
	var all_corners := 0
	var all_indices := 0
	for primitive: Dictionary in primitives:
		if not _is_whole(primitive.get("mode", 4.0), 4, 4):
			return "a mesh has something other than triangles"
		var attributes: Dictionary = primitive["attributes"]
		var corners: int = accessors[attributes["POSITION"]]["count"]
		all_corners += corners
		if all_corners > MOST_COUNT:
			return "it has more than %d corners" % MOST_COUNT
		for name: String in attributes:
			if not ATTRIBUTES.has(name):
				return "a mesh has `%s`" % _plain(name)
			if not _fits(attributes[name], "accessors", gltf):
				return "`%s` is wrong" % name
			var accessor := accessors[attributes[name]]
			if accessor["type"] not in ATTRIBUTES[name] or accessor["count"] != corners:
				return "`%s` does not fit its mesh" % name
		if primitive.has("indices"):
			var indices := accessors[primitive["indices"]]
			if indices["type"] != "SCALAR" or indices["componentType"] not in [5121.0, 5123.0, 5125.0]:
				return "the `indices` are no single whole numbers"
			var count: int = indices["count"]
			all_indices += count
			if all_indices > MOST_COUNT:
				return "it has more than %d `indices`" % MOST_COUNT
			var view := _objects(gltf, "bufferViews")[indices["bufferView"]]
			var width: int = WIDTHS[indices["componentType"]]
			var stride: int = view.get("byteStride", width)
			var at: int = view.get("byteOffset", 0) + indices.get("byteOffset", 0)
			for i: int in count:
				var index := data[at] if width == 1 else data.decode_u16(at) if width == 2 else data.decode_u32(at)
				if index >= corners:
					return "an index is past the last corner"
				at += stride
			corners = count
		if corners % 3 != 0:
			return "a mesh has a part of a triangle"
	return "ok"


## The objects in a list, which can be missing.
static func _objects(of: Dictionary, name: String) -> Array[Dictionary]:
	var objects: Array[Dictionary] = []
	var list: Array = of.get(name, [])
	objects.assign(list)
	return objects


## Every number of a JSON text is a `float`.
static func _is_whole(value: Variant, least: int, most: int) -> bool:
	if value is not float:
		return false
	var number: float = value
	return number >= least and number <= most and number == floorf(number)


## A name out of a pack, short and with no character that does something to a line of text.
static func _plain(text: String) -> String:
	var plain := ""
	for i: int in mini(text.length(), 40):
		plain += text[i] if text[i] >= " " and text[i] <= "~" else "?"
	return plain
