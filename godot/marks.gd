## The marks of the stops and the landing places of the sites near the player (ADR 0018, D1): flat
## frames that the client makes at places that the core gives. They are no entities. The mark of a
## stop has the names of the lines that stop there over it.
extends Node3D

const Kit := preload("res://kit.gd")
const Main := preload("res://main.gd")
const Palette := preload("res://palette.gd")

## Half the side of the square frame of a stop, around the marker of its site, and of a landing place,
## and the width of their bars, in metres. A vehicle that waits at a stop stands over its frame, which
## is wide enough to show on both sides of it (ADR 0018, D12).
const STOP := 4.0
const LANDING := 6.0
const BAR := 0.4
## How far a bar goes over and under its place. The ground that is drawn can be 0.22 m off that of the
## core (ADR 0016, D4), and a lower frame would then be hidden in part.
const TOP := 0.3
const DEPTH := 0.5
## How high the names of a stop begin, over the name of a vehicle that stands there.
const NAMES := 6.0

## The mark of each site near the player, by its path ID: a node with a child `Stop`, where lines
## stop at the site, and a child `Landing`, where the site has a landing place.
var nodes: Dictionary[String, Node3D] = {}
## The game and the origin that the marks were made with.
var _core: Core
var _origin := PackedFloat64Array()

@onready var main: Main = owner


## Takes what `_hydrate` of `main.gd` asked in this frame: a mark for each site of `near`, and none
## for one that is not in `around`. The core is asked about a mark only when it is made.
func show_marks(near: Array[Dictionary], around: Array[Dictionary]) -> void:
	# Another game can have other lines, and from another origin every place is another.
	if main.core != _core or main.origin != _origin:
		_core = main.core
		_origin = main.origin
		_free(nodes.keys())
	var gone := nodes.duplicate()
	for entity: Dictionary in around:
		gone.erase(entity["id"])
	_free(gone.keys())
	for entity: Dictionary in near:
		var id: String = entity["id"]
		var kind: String = entity["kind"]
		if nodes.has(id) or not kind.begins_with("site/"):
			continue
		var found: Variant = main.core.marks(id, main.origin)
		if found is not Dictionary:
			# `_nearby` of `main.gd` writes the line anew in each frame, so the reason goes with it.
			main.overlay.show_readout("Near", str(found))
			continue
		var of: Dictionary = found
		var mark := Node3D.new()
		var lines: PackedStringArray = of["lines"]
		var place: Vector3 = entity["place"]
		if not lines.is_empty():
			var stop := _frame("Stop", STOP, Palette.DEEP_BLUE, place)
			stop.quaternion = _lie(place, STOP)
			Kit.title(stop, "\n".join(lines), NAMES).vertical_alignment = VERTICAL_ALIGNMENT_BOTTOM
			mark.add_child(stop)
		if of.has("landing"):
			var landing: Vector3 = of["landing"]
			var frame := _frame("Landing", LANDING, Palette.SAFETY_ORANGE, landing)
			frame.quaternion = _lie(landing, LANDING)
			mark.add_child(frame)
		nodes[id] = mark
		add_child(mark)


## The turn that lays a level thing about `place` on the ground that the core has under the corners of
## a square with sides of twice `half`. A frame of that size would else have a corner in a slope.
func _lie(place: Vector3, half: float) -> Quaternion:
	# East and north of the origin. The core gives the ground at each pair of the four numbers.
	var offsets := PackedFloat64Array([place.x - half, place.x + half, -place.z - half, -place.z + half])
	var found: Variant = main.core.ground(main.origin, offsets)
	if found is PackedVector3Array:
		var ground: PackedVector3Array = found
		if ground.size() == 16:
			# The corners: south-west 8, south-east 9, north-west 12, north-east 13.
			return Quaternion(Vector3.UP, (ground[13] - ground[8]).cross(ground[12] - ground[9]).normalized())
	return Quaternion.IDENTITY


## A square frame of four bars about `place`.
func _frame(what: String, half: float, colour: Color, place: Vector3) -> Node3D:
	var height := TOP + DEPTH
	var middle := (TOP - DEPTH) / 2
	var at := half - BAR / 2
	var frame := Kit.build([
		[colour, Vector3(2 * half, height, BAR), Vector3(0, middle, -at)],
		[colour, Vector3(2 * half, height, BAR), Vector3(0, middle, at)],
		[colour, Vector3(BAR, height, 2 * (half - BAR)), Vector3(-at, middle, 0)],
		[colour, Vector3(BAR, height, 2 * (half - BAR)), Vector3(at, middle, 0)],
	])
	frame.name = what
	frame.position = place
	return frame


func _free(ids: Array) -> void:
	for id: String in ids:
		nodes[id].free()
		nodes.erase(id)
