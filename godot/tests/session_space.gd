## Space around the ship (ADR 0016, D11). What the scene draws is compared with what the core says and
## with places that this script works out itself from the records of the fixture and the axes of ADR
## 0007, D1.
extends "res://tests/client_session.gd"

const Palette := preload("res://palette.gd")

const SETTING := "res://tests/fixtures/ship/setting.toml"
const SLIP := "auth:/dock/home/slip"
const EMBER := "auth:/dock/home/ember"
const BERTH := "auth:/dock/home/slip/r0-32-32/berth"
const SHED := "auth:/dock/home/slip/r0-32-32/berth/shed"
const SHIP := "auth:/dock/skiff"
const SYSTEM := "gen:/dock/s0-0"
## The radius of the planet and of the star, as their records have them.
const RADIUS := 100_000.0
const STAR_RADIUS := 40_000.0
## How many regions the planet has along a side of a face.
const GRID := 64
## The height above which the globe stands for the ground, in metres.
const HIGH := 6000.0
## How far a direction in the scene can be from that of the core, in radians.
const CLOSE := 1e-4
## How far away a disc is drawn, in metres.
const DISTANCE := 20_000.0


func _initialize() -> void:
	var main_scene: PackedScene = load("res://main.tscn")
	_scene = main_scene.instantiate()
	_scene.setting = ProjectSettings.globalize_path(SETTING)
	# It would give the ship the input of the controls over the input of this session.
	_scene.get_node("Features/Flight").free()
	root.add_child(_scene)
	if not _scene.is_node_ready():
		await _scene.ready
	await _stand_on_foot()
	await _take_off()
	await _look_around()
	await _switch_at_the_height()
	await _fly_through_the_height()
	await _land()
	await _see_a_star_from_beside_it()
	await _hold_bodies_of_a_generated_system()
	await _light_from_high_up()
	if _failed:
		quit(1)
		return
	print("SESSION-OK")
	quit(0)


func _stand_on_foot() -> void:
	await process_frame
	await process_frame
	_expect("on foot: no globe", _globe(), null)
	_expect("on foot: the ground", _ground_is_drawn(), true)


func _take_off() -> void:
	var core := _scene.core
	var ship: Dictionary = core.ship()
	var at: PackedFloat64Array = ship["position"]
	_expect("to the ship", core.teleport(SLIP, at), "ok")
	_expect("the take-off", core.take_off(), "ok")
	await process_frame
	await process_frame
	var node: Node3D = _scene.nodes.get(SHIP)
	_expect("aloft: the ship has a node", node != null, true)
	if node != null:
		_expect("aloft: the ship is at the origin of the view", node.global_position.length() < 0.01, true)
		_expect("aloft: the camera sees the ship", _scene.camera.is_position_in_frustum(node.global_position + node.global_basis.y * 0.5), true)
	_expect("aloft: only the ship has a node", _scene.nodes.keys(), [SHIP] as Array[String])
	_expect("aloft: no ground", _ground_is_drawn(), false)
	_see_the_globe("aloft", RADIUS, _axes(_scene.origin))
	_see_the_camera("aloft")
	_see_the_discs("aloft", ["star", "moon"])
	_expect("aloft: the lamp is off", _scene.sky.lamp.is_visible_in_tree(), false)
	_expect("aloft: the sky is black", _scene.sky.world.environment.background_color, Palette.SPACE_BLACK)
	_expect("aloft: no line for a reason", _readout("Sky") + _readout("Near") + _readout("Ground") + _readout("Step"), "")


## The camera stays behind and above the ship, whichever way the player had looked.
func _look_around() -> void:
	for view: Vector2 in [Vector2(2.0, -1.2), Vector2(-1.0, 0.4), Vector2(0, -PI / 2), Vector2.ZERO]:
		_scene.heading = view.x
		_scene.pitch = view.y
		await process_frame
		await process_frame
		var when := "looking %s" % view
		var ship: Node3D = _scene.nodes.get(SHIP)
		_expect(when + ": the camera looks along the ship", ship != null and (-_scene.camera.global_basis.z).distance_to(ship.global_basis.z) < CLOSE, true)
		_see_the_camera(when)
		_see_the_globe(when, RADIUS, _axes(_scene.origin))


## The ground goes and comes back at one height: that of the ship from the ground under it, and from
## the radius of the body.
func _switch_at_the_height() -> void:
	var core := _scene.core
	var here := core.player_position()
	for above: float in [20.0, -20.0, 20.0, -20.0]:
		var ground := maxf(_ground_under(here), RADIUS)
		await _move_to(SLIP, _toward(here, ground + HIGH + above))
		var when := "%d m from the height" % above
		_expect(when + ": the globe", _globe() != null, above > 0)
		_expect(when + ": the ground", _ground_is_drawn(), above < 0)
		_expect(when + ": only the ship has a node", _scene.nodes.keys(), [SHIP] as Array[String])
		_expect(when + ": the origin is at the ship or near it", _way(_scene.origin, core.player_position()).length() < 100.0, true)

	# The hills of the setting are 10 m high, so a place over ground above the radius and one over
	# ground below it are near.
	var high := PackedFloat64Array()
	var low := PackedFloat64Array()
	for i: int in 200:
		var place := _toward(PackedFloat64Array([here[0], here[1] + 500.0 * i, here[2]]), RADIUS + HIGH)
		_expect("a place to try", core.teleport(SLIP, place), "ok")
		var ground := _ground_under(place)
		if ground > RADIUS + 4.0 and high.is_empty():
			high = place
		if ground < RADIUS - 4.0 and low.is_empty():
			low = place
	_expect("there is ground above and below the radius", high.is_empty() or low.is_empty(), false)
	if high.is_empty() or low.is_empty():
		return
	await _move_to(SLIP, _toward(high, RADIUS + HIGH + 2.0))
	_expect("over high ground, above the height from the radius only: the ground", [_globe(), _ground_is_drawn()], [null, true])
	await _move_to(SLIP, _toward(low, RADIUS + HIGH - 2.0))
	_expect("over low ground, above the height from the ground only: the ground", [_globe(), _ground_is_drawn()], [null, true])


## A ship that flies down and up again: in every frame either the ground or the globe is drawn.
func _fly_through_the_height() -> void:
	var core := _scene.core
	await _move_to(SLIP, _toward(core.player_position(), RADIUS + HIGH + 100.0))
	for way: float in [-1.0, 1.0]:
		core.set_flight_input(Vector3(0, 0, way), Vector3.ZERO, true)
		var seen: Array[bool] = []
		var wrong := 0
		for frame: int in 3000:
			await process_frame
			var globe := _globe() != null
			wrong += int(globe == _ground_is_drawn())
			if seen.is_empty() or seen[-1] != globe:
				seen.append(globe)
			if (_height_from_radius() - HIGH) * way > 100.0:
				break
		var name := "down" if way < 0 else "up"
		_expect("flying %s: the frames with both or neither" % name, wrong, 0)
		_expect("flying %s: the globe" % name, seen, ([true, false] if way < 0 else [false, true]) as Array[bool])
	core.set_flight_input(Vector3.ZERO, Vector3.ZERO, true)


func _land() -> void:
	var core := _scene.core
	await _move_to(SLIP, _toward(core.player_position(), 1.1 * RADIUS))
	_expect("before the landing: the globe", _globe() != null, true)
	_expect("the landing", core.land(BERTH), "ok")
	await process_frame
	await process_frame
	_expect("landed: no globe", _globe(), null)
	var space := _scene.get_node_or_null("Features/Space")
	_expect("landed: nothing of the globe is left", space != null and space.find_children("*", "MeshInstance3D", true, false).is_empty(), true)
	_expect("landed: the ground", _ground_is_drawn(), true)
	_expect("landed: the pieces of the ground", _scene.nodes.has(BERTH) and _scene.nodes.has(SHED) and _scene.nodes.has(SHIP), true)
	var here: Vector3 = core.player_place(_scene.origin)
	_expect("landed: the camera is at the eyes of the player", _scene.camera.position.distance_to(here + Vector3(0, 1.7, 0)) < 0.01, true)
	var seen: Array[Dictionary] = core.sky()
	for body: Dictionary in seen:
		var angle: float = body["angular_radius"]
		_expect("landed: the disc has the size on foot: " + str(body["id"]), absf(_disc_angle(str(body["id"])) / angle - 1.0) < 1e-3, true)


## A star has no regions and no ground, so it is a globe at any height. Its light comes from below,
## and the axes of the view turn as the ship moves.
func _see_a_star_from_beside_it() -> void:
	var core := _scene.core
	var ship: Dictionary = core.ship()
	var at: PackedFloat64Array = ship["position"]
	_expect("to the ship again", core.teleport(SLIP, at), "ok")
	_expect("off again", core.take_off(), "ok")
	var near := PackedFloat64Array([45_000.0, 3_000.0, 2_000.0])
	await _move_to(EMBER, near)
	_see_the_globe("at the star", STAR_RADIUS, _axes_over(core.player_position()))
	var globe := _globe()
	if globe != null:
		var material: StandardMaterial3D = globe.mesh.surface_get_material(0)
		_expect("at the star: the globe shines by itself", material.shading_mode, BaseMaterial3D.SHADING_MODE_UNSHADED)
		_expect("at the star: the colour of a star", material.albedo_color, Palette.WARM_WHITE)
	_expect("at the star: its light comes from below", _scene.sky.light.is_visible_in_tree() and _scene.sky.light.global_basis.z.distance_to(Vector3.DOWN) < CLOSE, true)
	_expect("at the star: the light is full", _scene.sky.light.light_energy, 1.0)
	_expect("at the star: the lamp is off", _scene.sky.lamp.is_visible_in_tree(), false)
	_see_the_discs("at the star", ["planet", "moon"])

	core.set_flight_input(Vector3(0, 1, 0), Vector3.ZERO, true)
	await physics_frame
	await _steps(120)
	core.set_flight_input(Vector3.ZERO, Vector3.ZERO, false)
	_scene.set_physics_process(false)
	await process_frame
	await process_frame
	_expect("flying at the star moves the ship", _way(near, core.player_position()).length() > 5.0, true)
	_see_the_globe("flying at the star", STAR_RADIUS, _axes_over(core.player_position()))
	_scene.set_physics_process(true)


## A star and a planet of a generated system, each drawn before the discs.
func _hold_bodies_of_a_generated_system() -> void:
	var core := _scene.core
	_scene.set_physics_process(false)
	var star := SYSTEM + "/star"
	_expect("to the generated star", core.teleport(star, PackedFloat64Array([6.0e9, 1.0e8, 1.0e8])), "ok")
	await process_frame
	await process_frame
	var flight: Dictionary = core.flight(core.player_position())
	var radius: float = flight["radius"]
	_expect("the star is large", radius > 1.0e8, true)
	_see_the_globe("at a generated star", radius, _axes_over(core.player_position()))

	var planet := ""
	var seen: Array[Dictionary] = core.sky()
	for body: Dictionary in seen:
		if body["kind"] == "planet":
			planet = body["id"]
			break
	_expect("to the generated planet", core.teleport(planet, PackedFloat64Array([1.0e9, 1.0e8, 1.0e8])), "ok")
	flight = core.flight(core.player_position())
	radius = flight["radius"]
	_expect("to 2 percent above the planet", core.teleport(planet, _toward(core.player_position(), 1.02 * radius)), "ok")
	await process_frame
	await process_frame
	# The regions of a generated planet are not known here, so the way to its centre is not checked.
	_see_the_globe("low over a generated planet", radius, Basis(), false)
	_expect("low over a generated planet: no ground", _ground_is_drawn(), false)
	# Lower than a ship flies there: the lower it is, the farther the horizon is for its height.
	_expect("to just above the height of the globe", core.teleport(planet, _toward(core.player_position(), radius + HIGH + 100.0)), "ok")
	await process_frame
	await process_frame
	_see_the_globe("just above the height over a generated planet", radius, Basis(), false)

	# The generated bodies above have the radius that the seed gives. For the largest that `system`
	# gives, the ship is put as far from its own planet as from such a body, and `space.gd` is told
	# that radius. The star is
	# seen from 2 percent above it, where a flown ship has its floor, and the planet from just above
	# the height.
	var space := _scene.get_node("Features/Space")
	for largest: Array in [["star", 9.43e8, 1.02 * 9.43e8], ["planet", 8.0e6, 8.0e6 + HIGH + 100.0]]:
		var kind: String = largest[0]
		var its_radius: float = largest[1]
		var from_centre: float = largest[2]
		await _move_to(SLIP, PackedFloat64Array([from_centre, 0.0, 0.0]))
		_scene.set_process(false)
		var told: Dictionary = space.get("flight")
		told.merge({"kind": kind, "body": "largest " + kind, "radius": its_radius}, true)
		space.call("show_lines")
		_see_the_globe("the largest generated " + kind, its_radius, Basis(), false)
		_scene.set_process(true)


## From high up the horizon is below the level, so a star that is below the level there still lights
## what is seen. The sky is that of space where the globe is, and that of a day below it.
func _light_from_high_up() -> void:
	var core := _scene.core
	await _move_to(SLIP, PackedFloat64Array([1.1 * RADIUS, 0.0, 0.0]))
	_scene.set_process(false)
	# The horizon is 0.43 radians below the level from 0.1 radii up.
	var dip := acos(1.0 / 1.1)
	var flight: Variant = _flight()
	for below: Array in [[dip - 0.2, 1.0], [dip + 0.05, 0.0]]:
		var elevation: float = below[0]
		_show_a_star(Vector3(cos(elevation), -sin(elevation), 0), flight)
		_expect("a star %.2f below the level: the light" % elevation, _scene.sky.light.light_energy, below[1])
		_expect("a star %.2f below the level: no lamp" % elevation, _scene.sky.lamp.is_visible_in_tree(), false)
	_show_a_star(Vector3(0.6, 0.8, 0), flight)
	_expect("a star high in the sky, where the globe is: the sky is black", _scene.sky.world.environment.background_color, Palette.SPACE_BLACK)
	_scene.set_process(true)

	await _move_to(SLIP, PackedFloat64Array([1.02 * RADIUS, 0.0, 0.0]))
	_expect("2 km up: the ground", [_globe(), _ground_is_drawn()], [null, true])
	_scene.set_process(false)
	_show_a_star(Vector3(0.6, 0.8, 0), _flight())
	_expect("a star high in the sky, 2 km up: the sky of a day", _scene.sky.world.environment.background_color, Palette.DEEP_BLUE)
	_show_a_star(Vector3(0.6, -0.8, 0), _flight())
	_expect("a star below the level, 2 km up: no lamp aboard", _scene.sky.lamp.is_visible_in_tree(), false)
	_scene.set_process(true)


## What `space.gd` has of the flight, which `main.gd` gives to the sky.
func _flight() -> Variant:
	var space := _scene.get_node_or_null("Features/Space")
	return space.get("flight") if space != null else {}


func _show_a_star(direction: Vector3, flight: Variant) -> void:
	var star := {"id": "star", "kind": "star", "direction": direction, "angular_radius": 0.01}
	_scene.sky.callv("show_bodies", [[star] as Array[Dictionary], flight])


## Moves the flown ship and lets the scene show a frame.
func _move_to(body: String, place: PackedFloat64Array) -> void:
	_expect("the answer to the teleport", _scene.core.teleport(body, place), "ok")
	await process_frame
	await process_frame


func _globe() -> MeshInstance3D:
	var space := _scene.get_node_or_null("Features/Space")
	var globe: MeshInstance3D = space.get("globe") if space != null else null
	return globe


func _ground_is_drawn() -> bool:
	return _scene.terrain.mesh != null and _scene.terrain.is_visible_in_tree()


## The globe covers the angle of the body and lies the way of its centre, from the camera. It is drawn
## before the discs and the far end of the camera.
func _see_the_globe(when: String, radius: float, axes: Basis, known: bool = true) -> void:
	var globe := _globe()
	_expect(when + ": the globe", globe != null and globe.is_visible_in_tree() and globe.layers & _scene.camera.cull_mask != 0, true)
	if globe == null:
		return
	var ball: SphereMesh = globe.mesh
	_expect(when + ": the globe has the radius of the body", [ball.radius, ball.height], [Vector3(radius, 0, 0).x, Vector3(2 * radius, 0, 0).x])
	# Between two corners of the mesh its edge is inside the circle by this part of the radius.
	var inside := maxf(1.0 - cos(PI / ball.radial_segments), 1.0 - cos(PI / 2 / (ball.rings + 1)))
	_expect(when + ": the edge of the globe is round", inside < 1e-4, true)
	var camera := _scene.camera.global_position
	var scale := globe.global_basis.get_scale()
	_expect(when + ": the globe is scaled alike every way", scale.is_equal_approx(Vector3.ONE * scale.x), true)
	var way := globe.global_position - camera
	var drawn := ball.radius * scale.x
	var here := _scene.core.player_position()
	var distance := (camera - _scene.nodes[SHIP].global_position).y + _length(here)
	if known:
		var origin := _scene.origin
		var centre := axes * -Vector3(origin[0], origin[1], origin[2]) - camera
		distance = centre.length()
		_expect(when + ": the globe is the way of the centre of the body", way.angle_to(centre) < CLOSE, true)
	_expect(when + ": the globe covers the angle of the body", absf(asin(drawn / way.length()) - asin(radius / distance)) < 1e-3, true)
	_expect(when + ": the globe is farther than any entity near", way.length() - drawn > 250.0, true)
	var limb := sqrt(maxf(way.length() ** 2 - drawn ** 2, 0.0))
	_expect(when + ": all of the globe that is seen is before the discs", limb < DISTANCE and DISTANCE < _scene.camera.far, true)
	_expect(when + ": the globe casts no shadow", globe.cast_shadow, GeometryInstance3D.SHADOW_CASTING_SETTING_OFF)
	var material: StandardMaterial3D = ball.surface_get_material(0)
	_expect(when + ": no shadow falls on the globe", material.disable_receive_shadows, true)
	if radius == RADIUS:
		_expect(when + ": the globe is lit, as the ground is", [material.shading_mode, material.albedo_color], [BaseMaterial3D.SHADING_MODE_PER_PIXEL, Palette.BARE_METAL])


## Behind the ship along the view, and above it.
func _see_the_camera(when: String) -> void:
	var node: Node3D = _scene.nodes.get(SHIP)
	if node == null:
		_expect(when + ": the ship has a node", false, true)
		return
	var camera := _scene.camera
	var from := camera.global_position - node.global_position
	_expect(when + ": the camera is behind the ship", from.dot(camera.global_basis.z) > 5.0, true)
	_expect(when + ": the camera is above the ship", from.dot(camera.global_basis.y) > 1.0, true)
	_expect(when + ": the camera is near the ship", from.length() < 20.0, true)


## One disc for each body of `Core.sky`, the way that it gives, and never less than 3 pixels across.
func _see_the_discs(when: String, kinds: Array) -> void:
	var seen: Array[Dictionary] = _scene.core.sky()
	var found: Array = seen.map(func(body: Dictionary) -> String: return body["kind"])
	found.sort()
	kinds.sort()
	_expect(when + ": the bodies of the sky", found, kinds)
	_expect(when + ": the discs", _scene.sky.discs.size(), seen.size())
	# How many pixels a unit of the tangent of an angle is.
	var focal := _scene.camera.get_viewport().get_visible_rect().size.y / 2 / tan(deg_to_rad(_scene.camera.fov) / 2)
	for body: Dictionary in seen:
		var id: String = body["id"]
		var disc: MeshInstance3D = _scene.sky.discs.get(id)
		if disc == null:
			_expect(when + ": a disc for " + id, false, true)
			continue
		var way := disc.global_position - _scene.camera.global_position
		var direction: Vector3 = body["direction"]
		_expect(when + ": the disc is the way of " + id, way.angle_to(direction) < CLOSE, true)
		_expect(when + ": the disc is at its distance: " + id, absf(way.length() - DISTANCE) < 1.0, true)
		var angle: float = body["angular_radius"]
		var pixels := 2 * focal * tan(_disc_angle(id))
		var own := 2 * focal * tan(angle)
		_expect(when + ": the pixels across the disc of " + id, absf(pixels / maxf(own, 3.0) - 1.0) < 0.01, true)


## The angular radius of a disc, from the camera.
func _disc_angle(id: String) -> float:
	var disc: MeshInstance3D = _scene.sky.discs.get(id)
	if disc == null:
		return 0.0
	var way := disc.global_position - _scene.camera.global_position
	return asin(disc.global_basis.get_scale().x / way.length())


## How far from the centre of the body the ground is under the player. `origin` is any origin that the
## readout takes.
func _ground_under(origin: PackedFloat64Array) -> float:
	var flight: Dictionary = _scene.core.flight(origin)
	var height: float = flight["height"]
	return _length(_scene.core.player_position()) - height


func _height_from_radius() -> float:
	return _length(_scene.core.player_position()) - RADIUS


## Turns a way in the frame of the body into the axes of the view from `origin` on a body with
## regions: east is +X, up is +Y and north is -Z, in the middle of the region of the origin (ADR
## 0007, D1; ADR 0016, D2).
func _axes(origin: PackedFloat64Array) -> Basis:
	var axis := 0
	for k: int in 3:
		if absf(origin[k]) > absf(origin[axis]):
			axis = k
	var up := Vector3.ZERO
	up[axis] = signf(origin[axis])
	for side: int in [(axis + 1) % 3, (axis + 2) % 3]:
		var part := 0.5 + atan(origin[side] / absf(origin[axis])) / (PI / 2)
		up[side] = tan(((floorf(part * GRID) + 0.5) / GRID - 0.5) * PI / 2)
	return _level(up.normalized())


## As `_axes`, over a place itself, as on a body without regions.
func _axes_over(place: PackedFloat64Array) -> Basis:
	var length := _length(place)
	return _level(Vector3(place[0] / length, place[1] / length, place[2] / length))


func _level(up: Vector3) -> Basis:
	var east := Vector3(-up.y, up.x, 0).normalized()
	return Basis(east, up, east.cross(up)).transposed()


func _length(a: PackedFloat64Array) -> float:
	return sqrt(a[0] * a[0] + a[1] * a[1] + a[2] * a[2])


## The place so far from the centre of the body on the way to `a`, in 64 bits.
func _toward(a: PackedFloat64Array, length: float) -> PackedFloat64Array:
	var part := length / _length(a)
	return PackedFloat64Array([a[0] * part, a[1] * part, a[2] * part])


func _way(a: PackedFloat64Array, b: PackedFloat64Array) -> Vector3:
	return Vector3(b[0] - a[0], b[1] - a[1], b[2] - a[2])
