## The patch of ground around the origin.
extends MeshInstance3D

const Palette := preload("res://palette.gd")

## Where the lines of the grid are, in metres from the origin, to the east and to the north:
## every 32 m as far as the player gets from the origin, and then farther and farther apart.
var offsets := _offsets()


func _ready() -> void:
	var material := StandardMaterial3D.new()
	material.albedo_color = Palette.BARE_METAL
	material.metallic_specular = 0
	material_override = material


static func _offsets() -> PackedFloat64Array:
	var line := PackedFloat64Array([0.0])
	var step := 32.0
	while line[-1] < 8000:
		if line[-1] > 1024:
			step *= 1.5
		line.append(line[-1] + step)
	for offset: float in line.slice(1):
		line.insert(0, -offset)
	return line


## Makes the patch from what `Core.ground` gave for the offsets. Without places there is none.
func show_ground(places: PackedVector3Array) -> void:
	mesh = null
	if places.is_empty():
		return
	var side := offsets.size()
	var last := side - 1
	var normals := PackedVector3Array()
	var corners := PackedInt32Array()
	for row: int in side:
		for column: int in side:
			var east := places[row * side + mini(column + 1, last)] - places[row * side + maxi(column - 1, 0)]
			var south := places[maxi(row - 1, 0) * side + column] - places[mini(row + 1, last) * side + column]
			normals.append(south.cross(east).normalized())
			if row < last and column < last:
				# Clockwise from above, which is the side that Godot draws.
				var west := row * side + column
				corners.append_array([west, west + side, west + side + 1, west, west + side + 1, west + 1])
	var arrays := []
	arrays.resize(Mesh.ARRAY_MAX)
	arrays[Mesh.ARRAY_VERTEX] = places
	arrays[Mesh.ARRAY_NORMAL] = normals
	arrays[Mesh.ARRAY_INDEX] = corners
	var patch := ArrayMesh.new()
	patch.add_surface_from_arrays(Mesh.PRIMITIVE_TRIANGLES, arrays)
	mesh = patch
