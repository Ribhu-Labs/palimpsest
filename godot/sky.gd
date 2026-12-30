## The bodies in the sky, around the camera, with the light of the star and the background, and the
## lamp at the camera.
extends Node3D

const Palette := preload("res://palette.gd")

## How far away a disc is drawn, in metres: behind the ground, and before the camera's end.
const DISTANCE := 20_000.0

## By the path ID of the body.
var discs: Dictionary[String, MeshInstance3D] = {}

@onready var light: DirectionalLight3D = $Light
@onready var world: WorldEnvironment = $World
@onready var lamp: OmniLight3D = $Lamp


## Shows what `Core.sky` gave. Without a star there is no light from one, and the background is
## black. The lamp is on while the star is below the horizon, or there is none.
func show_bodies(bodies: Array[Dictionary]) -> void:
	var gone := discs.duplicate()
	var star := Vector3.DOWN
	light.visible = false
	for body: Dictionary in bodies:
		var id: String = body["id"]
		var direction: Vector3 = body["direction"]
		var angle: float = body["angular_radius"]
		# shortcut: the first star is the light, until a pack has a system with two.
		if body["kind"] == "star" and not light.visible:
			star = direction
			light.visible = true
		if not discs.has(id):
			discs[id] = _add_disc(Palette.WARM_WHITE if body["kind"] == "star" else Palette.LIGHT_GREY)
		# A ball of this size covers the angle. One of no size has no axes, and a player inside a
		# body, whose angle is pi, gets half the sky.
		var size := DISTANCE * sin(clampf(angle, 1e-6, PI / 2))
		discs[id].transform = Transform3D(Basis.from_scale(Vector3.ONE * size), direction * DISTANCE)
		gone.erase(id)
	for id: String in gone:
		discs[id].free()
		discs.erase(id)

	if light.visible:
		light.basis = Basis.looking_at(-star)
	# Without a star, `star` still points down.
	lamp.visible = star.y < 0.0
	# By the sine of the star's elevation. Under the horizon it lights nothing from below.
	light.light_energy = smoothstep(0.0, 0.1, star.y)
	var day := smoothstep(-0.1, 0.3, star.y)
	world.environment.background_color = Palette.SPACE_BLACK.lerp(Palette.DEEP_BLUE, day)
	world.environment.ambient_light_color = Palette.LIGHT_GREY
	world.environment.ambient_light_energy = lerpf(0.05, 0.2, day)


func _add_disc(colour: Color) -> MeshInstance3D:
	var material := StandardMaterial3D.new()
	material.shading_mode = BaseMaterial3D.SHADING_MODE_UNSHADED
	material.albedo_color = colour
	var ball := SphereMesh.new()
	ball.radius = 1
	ball.height = 2
	ball.material = material
	var disc := MeshInstance3D.new()
	disc.mesh = ball
	disc.cast_shadow = GeometryInstance3D.SHADOW_CASTING_SETTING_OFF
	add_child(disc)
	return disc
