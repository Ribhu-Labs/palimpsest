## The animals near the player, each built from rigid parts by the numbers of its species. What is
## decided, and what holds it, is in docs/adr/0018-assets-of-milestone-2.md, D11.
extends Node3D

const Main := preload("res://main.gd")
const Pieces := preload("res://pieces.gd")

## How many limbs an animal of a body plan has. A `winged` one has two wings besides.
const LIMBS: Dictionary[String, int] = {"biped": 2, "quadruped": 4, "hexapod": 6, "winged": 2}
## How far a limb and a wing swing to each side, in radians.
const SWING := 0.5
## The most swings to and fro that a limb goes through in a second. The clock of the game runs 24
## times as fast as the player's motion (ADR 0008), and a roaming animal goes by it, so by its way
## alone its limbs would flicker.
const SWINGS_A_SECOND := 3.0
## The most seconds of drawn frames without way that count for the next one with way: one live step.
## So the frames between two steps count, and an animal that stood for a while does not leap.
const LONGEST_WAIT := 1.0 / 60


## One animal. Its joints turn by the way that it has gone, so a frame in which it has not moved
## leaves them as they are.
class Animal extends Node3D:
	## Each joint, with the angles that it turns by at most.
	var joints: Dictionary[Node3D, Vector3] = {}
	## The way of one swing to and fro, in metres, and how far into it the animal is.
	var stride := 1.0
	var gone := 0.0
	## The seconds of the drawn frames since it last went.
	var waited := 0.0


	## Takes the way that it has gone in a drawn frame, and the seconds of that frame.
	func walk(way: float, seconds: float) -> void:
		if way == 0.0:
			waited = minf(waited + seconds, LONGEST_WAIT)
			return
		gone = fmod(gone + minf(way, stride * SWINGS_A_SECOND * (waited + seconds)), stride)
		waited = 0.0
		var part := sin(TAU * gone / stride)
		for joint: Node3D in joints:
			joint.rotation = joints[joint] * part


## The node of each animal, by its path ID.
var nodes: Dictionary[String, Animal] = {}
## The pieces and the origin that the nodes were made and placed with.
var _pieces: Pieces
var _origin := PackedFloat64Array()

@onready var main: Main = owner


## Takes what `_hydrate` of `main.gd` asked in this frame: a node for each animal of `near`, placed
## and turned as the core says, and none for one that is not in `around`. `seconds` is the time of the
## frame, for the bound on the swing of the limbs.
func show_animals(near: Array[Dictionary], around: Array[Dictionary], seconds: float) -> void:
	# A new game or a load reads the pieces anew, and the same ID can be another animal there.
	if main.pieces != _pieces:
		_pieces = main.pieces
		_free(nodes.keys())
	var asked := false
	var species := {}
	for entity: Dictionary in near:
		var id: String = entity["id"]
		if entity["kind"] != "animal" or nodes.has(id):
			continue
		# One question for all that come in this frame, and none in a frame that brings none.
		if not asked:
			asked = true
			var answer: Variant = main.core.species(main.core.player_body())
			if answer is Dictionary:
				species = answer
			else:
				# `_nearby` of `main.gd` writes the line anew in each frame, so the reason goes with it.
				main.overlay.show_readout("Near", str(answer))
		var name: String = entity["species"]
		if species.has(name):
			var of: Dictionary = species[name]
			nodes[id] = _make(of)
			add_child(nodes[id])
			nodes[id].position = entity["place"]
	# When the origin moves, every place in the view changes, and no animal has gone anywhere.
	var moved := main.origin != _origin
	_origin = main.origin
	var gone := nodes.duplicate()
	for entity: Dictionary in around:
		var id: String = entity["id"]
		if nodes.has(id):
			var animal := nodes[id]
			var place: Vector3 = entity["place"]
			animal.walk(0.0 if moved else animal.position.distance_to(place), seconds)
			animal.position = place
			animal.quaternion = entity["turn"]
			gone.erase(id)
	_free(gone.keys())


func _free(ids: Array) -> void:
	for id: String in ids:
		nodes[id].free()
		nodes.erase(id)


## An animal of a species, with its front at +Z and its feet at its origin.
func _make(species: Dictionary) -> Animal:
	var plan: String = species["body_plan"]
	var size: float = species["size"]
	var shares: Vector3 = species["proportions"]
	var girth := shares.x * size
	var limb := shares.y * size
	var head := shares.z * size
	var colour: int = species["colour"]
	var material := StandardMaterial3D.new()
	material.albedo_color = Color.hex(colour << 8 | 0xFF)
	var animal := Animal.new()
	animal.stride = 2 * limb
	var part := func(parent: Node3D, kind: String, middle: Vector3, extent: Vector3) -> void:
		_add_part(parent, "animal/%s-%s" % [plan, kind], middle, extent, material)
	part.call(animal, "trunk", Vector3(0, limb + girth / 2, 0), Vector3(girth, girth, size))
	part.call(animal, "head", Vector3(0, limb + girth, (size + head) / 2), Vector3(head, head, head))
	@warning_ignore("integer_division")
	var pairs := LIMBS[plan] / 2
	for pair: int in pairs:
		# Spread along the trunk, the first in front.
		var z := size * (0.5 - (pair + 0.5) / pairs)
		for side: int in [-1, 1]:
			# The two of a pair swing against each other, and each pair against the one before it.
			var hip := _joint(animal, Vector3(side * girth * 3 / 8, limb, z), Vector3(side * (-SWING if pair % 2 else SWING), 0, 0))
			part.call(hip, "limb", Vector3(0, -limb / 2, 0), Vector3(girth / 4, limb, girth / 4))
	if plan == "winged":
		for side: int in [-1, 1]:
			# Both wings go up and down together.
			var shoulder := _joint(animal, Vector3(side * girth / 2, limb + girth, 0), Vector3(0, 0, side * SWING))
			part.call(shoulder, "wing", Vector3(side * size / 2, 0, 0), Vector3(size, girth / 8, size / 2))
	return animal


func _joint(animal: Animal, at: Vector3, swing: Vector3) -> Node3D:
	var joint := Node3D.new()
	joint.position = at
	animal.add_child(joint)
	animal.joints[joint] = swing
	return joint


## A piece of a pack or the box of the kit, about `middle` and stretched to `extent`, in the colour of
## the species.
func _add_part(parent: Node3D, kind: String, middle: Vector3, extent: Vector3, material: Material) -> void:
	# The piece keeps its own transforms; a node above it places and stretches it.
	var holder := Node3D.new()
	holder.position = middle
	holder.scale = extent
	holder.add_child(main.pieces.make(kind))
	# Not only the owned ones: the boxes of the kit have no owner.
	for mesh: MeshInstance3D in holder.find_children("*", "MeshInstance3D", true, false):
		mesh.material_override = material
	parent.add_child(holder)
