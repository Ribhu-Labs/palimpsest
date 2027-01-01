## What is around the ship while the player is aboard (ADR 0016, D11): the camera behind the ship, and
## the body below as a globe where the ground is not drawn. The other bodies are those of `sky.gd`. On
## foot it shows nothing.
extends "res://main.gd".Feature

const Main := preload("res://main.gd")
const Palette := preload("res://palette.gd")

## The height above which the globe stands for the ground, in metres.
const HIGH := 6000.0
## Where the camera is from a ship of no size, along its own right, up and back, in metres. From a ship
## of modules it is higher by the height of the tallest and farther back by half the length.
const BEHIND := Vector3(0, 2, 8)
## How far from the camera the farthest point of the globe that is seen is drawn, in metres: before the
## discs.
const FARTHEST := 15_000.0

## The flight of the ship as the core gave it for this frame, empty on foot, with `dip`, the angle of
## the horizon below the level, and `far`, whether the globe stands for the ground.
var flight := {}
## What stands for the ground, or `null` where the ground is drawn and on foot.
var globe: MeshInstance3D
## The body of the globe.
var _body := ""
var _far_up := false

@onready var main: Main = owner


## Asks the core about the flight for this frame, and says whether the globe stands for the ground.
## `here` is the player's place on their body. A body without regions has no ground.
func look(here: PackedFloat64Array) -> bool:
	var answer: Variant = main.core.flight(here)
	flight = answer if answer is Dictionary else {}
	_far_up = false
	if flight.is_empty():
		return false
	var radius: float = flight["radius"]
	var above: float = sqrt(here[0] * here[0] + here[1] * here[1] + here[2] * here[2]) - radius
	var body: String = flight["body"]
	# Also above the radius, or hills deeper than that would put the camera inside the globe.
	var height: float = flight.get("height", above)
	_far_up = main.core.region(body, here) == "" or minf(height, above) > HIGH
	flight["far"] = _far_up
	# At a star its light comes from straight below: with this dip it is above the horizon.
	flight["dip"] = PI if flight["kind"] == "star" else acos(radius / (radius + maxf(above, 0.0)))
	return _far_up


func show_lines() -> void:
	if not _far_up or _body != flight["body"]:
		_drop_globe()
	if flight.is_empty():
		return
	var ship: Variant = main.core.player_place(main.origin)
	if ship is not Vector3:
		return
	var place: Vector3 = ship
	main.camera.position = place + main.camera.basis * (BEHIND + _size_of_the_ship())
	main.sky.position = main.camera.position
	if _far_up:
		_show_globe(place)


## The height of the tallest module of the ship, and how far its ends are from its place, along the
## axes of `BEHIND`.
func _size_of_the_ship() -> Vector3:
	var found := Vector3.ZERO
	var ship: Variant = main.core.ship()
	if ship is Dictionary:
		for module: Dictionary in ship["layout"]:
			var size: Vector3 = module["size"]
			var place: Vector3 = module["place"]
			found = found.max(Vector3(0, size.y, absf(place.z) + size.z / 2))
	return found


func _show_globe(ship: Vector3) -> void:
	var radius: float = flight["radius"]
	var origin := main.origin
	# The centre of the body from the origin is the player's place from twice the origin, which is
	# in the same region, less that from the origin.
	var twice: Variant = main.core.player_place(PackedFloat64Array([2 * origin[0], 2 * origin[1], 2 * origin[2]]))
	if twice is not Vector3:
		return
	var centre: Vector3 = twice - ship
	if globe == null:
		_body = flight["body"]
		var star: bool = flight["kind"] == "star"
		globe = _make_globe(star, radius)
		add_child(globe)
	# Smaller and nearer in one measure about the camera, which leaves the picture as it is and every
	# depth small, for a body of any radius. What is seen of a sphere ends where a line from the camera
	# touches it.
	var camera := main.camera.position
	var distance := camera.distance_to(centre)
	var part := FARTHEST / sqrt(maxf((distance - radius) * (distance + radius), 1.0))
	globe.transform = Transform3D(Basis.from_scale(Vector3.ONE * part), camera + (centre - camera) * part)


func _make_globe(star: bool, radius: float) -> MeshInstance3D:
	var material := StandardMaterial3D.new()
	material.shading_mode = BaseMaterial3D.SHADING_MODE_UNSHADED if star else BaseMaterial3D.SHADING_MODE_PER_PIXEL
	material.albedo_color = Palette.WARM_WHITE if star else Palette.BARE_METAL
	material.metallic_specular = 0
	material.disable_receive_shadows = true
	var ball := SphereMesh.new()
	ball.radius = radius
	ball.height = 2 * radius
	# A pole is near the point under the ship, so the rings are what is near. These numbers keep the
	# edge round.
	ball.radial_segments = 256
	ball.rings = 128
	ball.material = material
	var made := MeshInstance3D.new()
	made.mesh = ball
	made.cast_shadow = GeometryInstance3D.SHADOW_CASTING_SETTING_OFF
	return made


func _drop_globe() -> void:
	if globe != null:
		globe.free()
		globe = null
