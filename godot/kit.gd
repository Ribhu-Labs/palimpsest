## The pieces of the client itself, made of boxes. A piece has an ID, which is a kind of entity as
## `Core.nearby` gives it, or a part of an animal or a module kind of a ship as `Core.entity_kinds`
## lists it, or the part before the `/` of any of them, for all of those. A file of a pack goes
## before them (`pieces.gd`).

const Palette := preload("res://palette.gd")

## The boxes of each piece: a colour, a size and the place of the middle, in metres from the
## place of the entity on the ground.
const PIECES: Dictionary[String, Array] = {
	# A part of an animal: a box of 1 m about its middle, which `wildlife.gd` scales and colours.
	"animal": [
		[Palette.LIGHT_GREY, Vector3(1, 1, 1), Vector3(0, 0, 0)],
	],
	# Flat, because the demo starts in the middle of a site.
	"site": [
		[Palette.GRAPHITE, Vector3(2, 0.1, 2), Vector3(0, 0, 0)],
		[Palette.SIGNAL_YELLOW, Vector3(1, 0.14, 1), Vector3(0, 0, 0)],
	],
	# Open at the sides, because the items in a building are entities of their own.
	"building": [
		[Palette.GRAPHITE, Vector3(8, 0.1, 8), Vector3(0, 0, 0)],
		[Palette.BARE_METAL, Vector3(0.3, 3, 0.3), Vector3(-3.8, 1.5, -3.8)],
		[Palette.BARE_METAL, Vector3(0.3, 3, 0.3), Vector3(3.8, 1.5, -3.8)],
		[Palette.BARE_METAL, Vector3(0.3, 3, 0.3), Vector3(-3.8, 1.5, 3.8)],
		[Palette.BARE_METAL, Vector3(0.3, 3, 0.3), Vector3(3.8, 1.5, 3.8)],
		[Palette.WARM_WHITE, Vector3(8.4, 0.4, 8.4), Vector3(0, 3.2, 0)],
	],
	"container": [
		[Palette.LIGHT_GREY, Vector3(1.2, 0.9, 0.8), Vector3(0, 0.45, 0)],
		[Palette.DEEP_BLUE, Vector3(1.22, 0.1, 0.82), Vector3(0, 0.7, 0)],
	],
	"item": [
		[Palette.SAFETY_ORANGE, Vector3(0.3, 0.4, 0.3), Vector3(0, 0.2, 0)],
	],
	# A module of a ship of one cell. A ship in the game shows its modules by `module`.
	"module": [[Palette.LIGHT_GREY, Vector3(3, 3, 3 - SEAM), Vector3(0, 1.5, 0)]],
	# A person of 1.8 m in work clothes, with the front at +Z.
	"resident": [
		[Palette.GRAPHITE, Vector3(0.32, 0.86, 0.22), Vector3(0, 0.43, 0)],
		[Palette.WARM_WHITE, Vector3(0.46, 0.64, 0.28), Vector3(0, 1.18, 0)],
		[Palette.SAFETY_ORANGE, Vector3(0.48, 0.08, 0.3), Vector3(0, 1.3, 0)],
		[Palette.LIGHT_GREY, Vector3(0.24, 0.3, 0.26), Vector3(0, 1.65, 0)],
		[Palette.DEEP_BLUE, Vector3(0.18, 0.1, 0.28), Vector3(0, 1.68, 0.01)],
	],
	# A vehicle of a line, with its front at +Z. Its floor, windows and front stripe are boxes of their
	# own: a rider is inside the hull, which is not drawn from there, and sees them.
	"vehicle": [
		[Palette.GRAPHITE, Vector3(2.6, 1, 11), Vector3(0, 0, 0)],
		[Palette.WARM_WHITE, Vector3(2.9, 3.5, 11.8), Vector3(0, 2.25, 0)],
		[Palette.DEEP_BLUE, Vector3(0.1, 1, 10), Vector3(-1.45, 2.6, 0)],
		[Palette.DEEP_BLUE, Vector3(0.1, 1, 10), Vector3(1.45, 2.6, 0)],
		[Palette.DEEP_BLUE, Vector3(2.6, 1, 0.1), Vector3(0, 2.6, 5.95)],
		[Palette.SAFETY_ORANGE, Vector3(3, 0.8, 0.1), Vector3(0, 1.3, 5.95)],
	],
}
## For a kind that has no piece.
const PLAIN_BOX := [[Palette.LIGHT_GREY, Vector3(1, 1, 1), Vector3(0, 0.5, 0)]]
## How much shorter than its module a box of `module` is along the ship, in metres, so that two in a
## row can be told apart.
const SEAM := 0.1
## How far the name of a module or a vehicle is over its box, in metres. The edge of the box hides it
## from a player who stands beside it and near, and the lower the name the farther off that begins.
const NAME_OVER := 1.0
## The visual layer of the names of modules, which the camera does not draw aboard.
const NAME_LAYER := 2


static func make(kind: String) -> Node3D:
	var boxes: Array = PIECES.get(kind, PIECES.get(kind.get_slice("/", 0), PLAIN_BOX))
	var piece := build(boxes)
	if kind.get_slice("/", 0) == "vehicle":
		# The kind of its line, as in `vehicle/train`.
		title(piece, kind.get_slice("/", 1), 4 + NAME_OVER)
	return piece


## The box of a module of a ship, of `size` in metres along the axes of its node, with its name over
## it. Its origin is the middle of its base.
static func module(size: Vector3, name: String) -> Node3D:
	var box := size - Vector3(0, 0, SEAM)
	var piece := build([[Palette.LIGHT_GREY, box, Vector3(0, box.y / 2, 0)]])
	title(piece, name, size.y + NAME_OVER).layers = 1 << (NAME_LAYER - 1)
	return piece


## Puts a text over a piece, `height` m over its origin, which turns to the camera.
static func title(piece: Node3D, text: String, height: float) -> Label3D:
	var label := Label3D.new()
	label.text = text
	label.position.y = height
	label.billboard = BaseMaterial3D.BILLBOARD_ENABLED
	label.font_size = 48
	label.pixel_size = 0.01
	piece.add_child(label)
	return label


## A piece of these boxes, each a colour, a size and the place of its middle.
static func build(boxes: Array) -> Node3D:
	var piece := Node3D.new()
	for box: Array in boxes:
		var material := StandardMaterial3D.new()
		material.albedo_color = box[0]
		var shape := BoxMesh.new()
		shape.size = box[1]
		shape.material = material
		var part := MeshInstance3D.new()
		part.mesh = shape
		part.position = box[2]
		piece.add_child(part)
	return piece
