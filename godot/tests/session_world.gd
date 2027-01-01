## Looks at the world that the main scene shows, and compares it with what the binding says and
## with places that this script works out itself. It plays the player with the binding's own
## `wait` and `teleport`. It stops the scene's live steps, so that only its own commands change the
## game. What the scene does with them is in `session_play.gd`.
extends "res://tests/client_session.gd"

const Kit := preload("res://kit.gd")
const Palette := preload("res://palette.gd")
const Pieces := preload("res://pieces.gd")

const SETTING := "res://../settings/demo/setting.toml"
## A pack that this session writes: its one body has no `gm` and does not turn. The number is how
## many regions the body has along a side of a face.
const STILL := """
realm = [{ id = "auth:/still", name = "Still" }]
system = [{ id = "auth:/still/air", name = "Air" }]
body = [{ id = "auth:/still/air/stone", name = "Stone", kind = "moon", radius = 9_000.0, region_grid = %d }]
player = [{ id = "auth:/still/player", body = "auth:/still/air/stone", position = [0.0, 0.0, 1.0] }]
"""
const PLANET := "auth:/corrowan/dassery/tannerow"
const MOON := "auth:/corrowan/dassery/pellerby"
const STAR := "auth:/corrowan/dassery/dassery-prime"
## The one body of the second realm, which has no star.
const FAR := "auth:/ullendry/cawdry/stennick"
## How many regions each body has along a side of a face (`places.toml` and `ullendry.toml` in
## packs/demo/records).
const GRIDS: Dictionary[String, int] = {PLANET: 2048, MOON: 512, FAR: 1024}
## One game hour, in time units.
const HOUR := 3600 * 60

var _core: Core
## What the client is to show for each kind of the demo, a file of a pack or the boxes of the kit.
var _pieces: Pieces
## What the session's own commands made of the game.
var _time := 0
var _body := PLANET
var _place: PackedFloat64Array
## The angle of the view from north to east, which turns only with the origin's region.
var _heading := 0.0
## The entities that had a node when the scene was last looked at.
var _hydrated: Array[String] = []
## And which node it was.
var _made: Dictionary[String, int] = {}
## The patch of ground then, and the origin that it was made for.
var _patch: Mesh
var _patch_origin := PackedFloat64Array()


func _initialize() -> void:
	_check_binding()
	await _show(SETTING)
	_core = _scene.core
	_pieces = Pieces.new(_core.pack_directories())
	_place = _new_game().player_position()
	_look("the start")
	for i: int in 33:
		for way: int in [32 * i, -32 * i]:
			_expect("a line of the grid %d m from the origin" % way, _scene.terrain.offsets.has(float(way)), true)
	_expect("the lines of the grid", _scene.terrain.offsets.size(), 89)
	_expect("how far the grid goes", roundi(_scene.terrain.offsets[-1]), 9264)
	_expect("something is near the start", _hydrated.size() > 1, true)
	_expect("the gravity readout of the planet", _readout("Gravity").contains("6.38 m/s²"), true)
	await _watch_the_sky()
	await _go_away_and_back()
	await _move_the_origin()
	await _go_to_the_moon()
	await _go_to_the_second_realm()
	await _go_too_far_for_a_sky()
	_show_another_sky()
	await _show_without_a_game()
	await _show_a_still_body()
	await _show_small_regions()
	_expect("a kind that has no piece is a plain box", _parts("no-such-kind"), 1)
	_expect("a house is the piece of all buildings", _parts("building/house") > 1, true)
	var pieces := []
	for kind: String in ["site/settlement", "building/house", "container", "item/hand-lamp", "no-such-kind"]:
		var look := _freed_look_of(Kit.make(kind))
		_expect("the boxes of %s are like none before them" % kind, pieces.has(look), false)
		pieces.append(look)
	if _failed:
		quit(1)
		return
	print("SESSION-OK")
	quit(0)


func _show(setting: String) -> void:
	var path: String = ProjectSettings.get_setting("application/run/main_scene")
	var main_scene: PackedScene = load(path)
	if _scene != null:
		_scene.free()
	_scene = main_scene.instantiate()
	_scene.setting = setting
	root.add_child(_scene)
	if not _scene.is_node_ready():
		await _scene.ready
	# Without a game the scene has to stop its steps itself.
	if _scene.core != null:
		_scene.set_physics_process(false)
	await process_frame


## What the scene shows is what the core says now, after the session's commands and no other.
func _look(when: String) -> void:
	_expect(when + ": the time is the session's", _core.time(), _time)
	_expect(when + ": the body is the session's", _core.player_body(), _body)
	_expect(when + ": the player is where the session put them", _core.player_position(), _place)
	_look_at_the_origin(when)
	_look_at_the_entities(when)
	_look_at_the_ground(when)
	_look_at_the_sky(when)
	_expect(when + ": no line for a reason", _readout("Sky") + _readout("Near") + _readout("Ground") + _readout("Step") + _readout("Refused"), "")
	var labels := _scene.overlay.find_children("*", "Label", true, false)
	_expect(when + ": the lines in the overlay", labels.size(), _scene.overlay.readouts.size())
	for label: Label in labels:
		var face: SystemFont = label.get_theme_font("font")
		var rule: StyleBoxFlat = label.get_theme_stylebox("normal")
		_expect(when + ": the face of a line", face.font_names, PackedStringArray(["Monospace"]))
		_expect(when + ": the rule under a line", rule.border_width_bottom, 1)
	_expect(when + ": the overlay is in the window", _window().encloses(_scene.overlay.get_global_rect()), true)
	_expect(when + ": the gravity readout", _readout("Gravity").contains("%.2f m/s²" % _core.gravity()), true)
	_expect(when + ": the body readout", _readout("Body").contains(_body), true)
	for k: int in 3:
		var number := "%.1f" % _place[k]
		_expect(when + ": the position readout has " + number, _readout("Position").contains(number), true)
	@warning_ignore("integer_division")
	var seconds := _time / Core.SECOND
	@warning_ignore("integer_division")
	var minutes := seconds / 60
	@warning_ignore("integer_division")
	var clock := "%d d %02d:%02d:%02d" % [minutes / 1440, minutes / 60 % 24, minutes % 60, seconds % 60]
	_expect(when + ": the time readout has " + clock, _readout("Time").contains(clock), true)


func _look_at_the_origin(when: String) -> void:
	var region := _core.region(_body, _place)
	_expect(when + ": the player is in a region", region.begins_with("gen:/"), true)
	_expect(when + ": the origin is on the body of the player", _scene.origin_body, _body)
	_expect(when + ": the origin is in the region of the player", _core.region(_scene.origin_body, _scene.origin), region)
	if _scene.origin.size() != 3:
		return
	var from_origin := _seen_from(_scene.origin, _place)
	_expect(when + ": the origin is at most 1,024 m away", from_origin.length() < 1024.1, true)
	var camera := _scene.camera
	_expect(when + ": the camera is at the eyes of the player", (camera.global_position - from_origin).distance_to(Vector3(0, 1.7, 0)) < 0.01, true)
	var view := Vector3(sin(_heading), 0, -cos(_heading))
	_expect(when + ": the camera looks along the heading", view.distance_to(-camera.global_basis.z) < 1e-5, true)
	_expect(when + ": the camera is upright", camera.global_basis.y, Vector3.UP)
	_expect(when + ": the view is that of the camera", root.get_camera_3d(), camera)


func _look_at_the_entities(when: String) -> void:
	var near := _near(200.0)
	var wanted: Array[String] = []
	for id: String in _near(250.0):
		if near.has(id) or _hydrated.has(id):
			wanted.append(id)
	_hydrated = _scene.nodes.keys()
	_hydrated.sort()
	wanted.sort()
	_expect(when + ": the hydrated entities", _hydrated, wanted)
	_expect(when + ": the nodes in the scene", _scene.get_node("Entities").get_child_count(), wanted.size())
	var places := _near(250.0)
	var made := _made
	_made = {}
	for id: String in _hydrated:
		var node := _scene.nodes[id]
		_made[id] = node.get_instance_id()
		_expect(when + ": the node is still that of " + id, _made[id], made.get(id, _made[id]))
		var turned := Basis.IDENTITY
		for entity: Dictionary in _core.nearby(250.0, _scene.origin):
			if entity["id"] == id and entity.has("turn"):
				turned = Basis(entity["turn"] as Quaternion)
		_expect(when + ": the node is turned as the binding says, and as large as its piece: " + id, node.global_basis, turned)
		_expect(when + ": the node is where the core has " + id, node.global_position, places.get(id))
		_expect(when + ": the node is within 2,048 of Godot's origin", node.global_position.length() < 2048, true)
		var parts := node.find_children("*", "MeshInstance3D", true, false)
		_expect(when + ": something shows " + id, parts.size() > 0, true)
		for part: MeshInstance3D in parts:
			_expect(when + ": the camera draws " + id, _is_drawn(part), true)
	var entities: Array[Dictionary] = _core.nearby(250.0, _scene.origin)
	for entity: Dictionary in entities:
		var id: String = entity["id"]
		var kind: String = entity["kind"]
		# A ship is made of its modules: `session_ship_pieces.gd`.
		if _scene.nodes.has(id) and kind != "ship":
			_expect(when + ": the piece of " + id, _look_of(_scene.nodes[id]), _freed_look_of(_pieces.make(kind)))


func _look_at_the_ground(when: String) -> void:
	var offsets := _scene.terrain.offsets
	var ground: Variant = _core.ground(_scene.origin, offsets)
	_expect(when + ": the vertices of the patch are the ground", ground is PackedVector3Array and _vertices() == ground, true)
	_expect(when + ": the patch has a vertex for each place", _vertices().size(), offsets.size() ** 2)
	_expect(when + ": the patch goes 8 km each way", offsets[0] < -8000 and offsets[-1] > 8000, true)
	_expect(when + ": the patch is the old one if the origin is", _scene.terrain.mesh == _patch, _scene.origin == _patch_origin)
	_patch = _scene.terrain.mesh
	_patch_origin = _scene.origin
	if _vertices().is_empty():
		return
	_expect(when + ": the camera draws the ground", _is_drawn(_scene.terrain), true)
	var material: StandardMaterial3D = _scene.terrain.material_override
	_expect(when + ": the colour of the ground", material.albedo_color, Palette.BARE_METAL)
	_expect(when + ": the surfaces of the patch", _scene.terrain.mesh.get_surface_count(), 1)
	var mesh := _scene.terrain.mesh.surface_get_arrays(0)
	var places := _vertices()
	var corners: PackedInt32Array = mesh[Mesh.ARRAY_INDEX]
	var normals: PackedVector3Array = mesh[Mesh.ARRAY_NORMAL]
	var side := offsets.size()
	# What each corner of a square counts, by how far its vertex is after the first one.
	var parts: Dictionary[int, int] = {0: 1, 1: 2, side: 4, side + 1: 8}
	var squares := PackedInt32Array()
	squares.resize(side ** 2)
	var not_up := 0
	var not_lit := 0
	for i: int in range(0, corners.size(), 3):
		var a := corners[i]
		var b := corners[i + 1]
		var c := corners[i + 2]
		# The front of a triangle has its corners clockwise.
		var front := (places[c] - places[a]).cross(places[b] - places[a]).normalized()
		not_up += int(front.y <= 0.5)
		not_lit += int(minf(normals[a].dot(front), minf(normals[b].dot(front), normals[c].dot(front))) <= 0.8)
		var least := mini(a, mini(b, c))
		var first := least - least % side + mini(a % side, mini(b % side, c % side))
		for corner: int in [a, b, c]:
			squares[first] += parts.get(corner - first, 1000)
		squares[first] += 100
	# Two triangles that leave out opposite corners cover a square once: 200, and 30 less 1 and 8
	# or less 2 and 4.
	_expect(when + ": the squares covered once", squares.count(221) + squares.count(224), (side - 1) ** 2)
	_expect(when + ": the triangles of the ground that do not face up", not_up, 0)
	_expect(when + ": the triangles that the light does not meet from above", not_lit, 0)


func _look_at_the_sky(when: String) -> void:
	var bodies: Array[Dictionary] = _core.sky()
	_expect(when + ": the discs", _scene.sky.discs.size(), bodies.size())
	_expect(when + ": the discs in the scene", _discs_in_the_scene(), bodies.size())
	var star := _star()
	var light := _scene.sky.light
	_expect(when + ": the light points along the way from the star", light.global_basis.z.distance_to(star) < 1e-5, true)
	_expect(when + ": the light shines if the star is up", light.is_visible_in_tree() and light.light_energy > 0, star.y > 0)
	_expect(when + ": the lamp is on if the star is under the horizon, and only then", _lamp_is_on(), star.y < 0)
	var lamp := _lamp()
	_expect(when + ": the lamp is at the camera", lamp != null and lamp.global_position.is_equal_approx(_scene.camera.global_position), true)
	var sky := _background()
	if star.y > 0.3:
		_expect(when + ": the sky by day", sky, Palette.DEEP_BLUE)
	elif star.y < -0.1:
		_expect(when + ": the sky by night", sky, Palette.SPACE_BLACK)
	else:
		_expect(when + ": the sky at dusk", sky != Palette.DEEP_BLUE and sky != Palette.SPACE_BLACK, true)
	var camera := _scene.camera
	var farthest := 0.0
	for place: Vector3 in _vertices():
		farthest = maxf(farthest, place.distance_to(camera.global_position))
	for body: Dictionary in bodies:
		var id: String = body["id"]
		var disc: MeshInstance3D = _scene.sky.discs.get(id)
		if disc == null:
			continue
		var direction: Vector3 = body["direction"]
		var angle: float = body["angular_radius"]
		var way := disc.global_position - camera.global_position
		_expect(when + ": the disc is behind the ground: " + id, way.length() > farthest, true)
		_expect(when + ": the camera sees as far as the disc: " + id, way.length() < camera.far, true)
		_expect(when + ": the disc is in the direction of " + id, way.normalized().distance_to(direction) < 1e-4, true)
		_expect(when + ": the camera draws the disc of " + id, _is_drawn(disc), true)
		var ball: SphereMesh = disc.mesh
		var material: StandardMaterial3D = ball.material
		_expect(when + ": the disc needs no light: " + id, material.shading_mode, BaseMaterial3D.SHADING_MODE_UNSHADED)
		_expect(when + ": the disc casts no shadow: " + id, disc.cast_shadow, GeometryInstance3D.SHADOW_CASTING_SETTING_OFF)
		var colour := Palette.WARM_WHITE if body["kind"] == "star" else Palette.LIGHT_GREY
		_expect(when + ": the colour of the disc of " + id, material.albedo_color, colour)
		var scale := disc.global_basis.get_scale()
		var round_scale := Vector3(1, 2 * ball.radius / ball.height, 1) * scale.x
		_expect(when + ": the disc is round: " + id, scale.is_equal_approx(round_scale), true)
		var sine := ball.radius * disc.global_basis.get_scale().x / way.length()
		_expect(when + ": the disc has the angular radius of " + id, absf(asin(sine) / angle - 1) < 1e-3, true)


## A turn of the planet and more, three hours, a minute and two seconds at a time.
func _watch_the_sky() -> void:
	var heights: Array[float] = []
	for i: int in 10:
		var before := _star()
		var light := _scene.sky.light.global_basis.z
		await _wait(3 * HOUR + 62 * Core.SECOND)
		_look("%d hours later" % (3 * i + 3))
		_expect("the light moved", light.distance_to(_scene.sky.light.global_basis.z) > 0.1, true)
		# The sky turns round the pole of the planet, from east to west.
		var pole := _axes(_scene.origin) * Vector3(0, 0, 1)
		_expect("the star keeps its angle to the pole", absf(pole.dot(before) - pole.dot(_star())) < 0.01, true)
		_expect("the star goes from east to west", pole.dot(before.cross(_star())) < -0.1, true)
		heights.append(_star().y)
	heights.sort()
	_expect("a night and a day were seen", heights[0] < -0.1 and heights[-1] > 0.3, true)


## Straight up, a little less and a little more than 250 and 200 m from what is at the start.
func _go_away_and_back() -> void:
	var start := _place
	await _teleport(PLANET, _above(start, 245.0))
	_expect("nothing is within 200 m", _near(200.0).size(), 0)
	_look("245 m up")
	_expect("what was near still has a node", _hydrated.size() > 1, true)
	await _teleport(PLANET, _above(start, 255.0))
	_look("255 m up")
	_expect("nothing has a node", _hydrated.size(), 0)
	await _teleport(PLANET, _above(start, 205.0))
	_look("205 m up")
	_expect("nothing has a node yet", _hydrated.size(), 0)
	await _teleport(PLANET, _above(start, 195.0))
	_look("195 m up")
	_expect("something has a node again", _hydrated.size() > 1, true)
	await _teleport(PLANET, start)
	_look("back at the start")
	_expect("something is near again", _hydrated.size() > 1, true)


func _move_the_origin() -> void:
	var start := _place
	var region := _core.region(PLANET, start)
	await _teleport(PLANET, _moved(start, Vector3(0, 0, -1000)))
	_look("1,000 m north")
	_expect("the origin stayed", _scene.origin, start)

	# Now it moves while the player stays near what has a node.
	await _teleport(PLANET, _moved(start, Vector3(0, 0, -1100)))
	var away := _place
	await _teleport(PLANET, _moved(start, Vector3(0, 0, -100)))
	_look("1,000 m back")
	_expect("the origin stayed away", _scene.origin, away)
	var before := _hydrated
	await _teleport(PLANET, start)
	_look("1,100 m back")
	_expect("the origin came back", _scene.origin, start)
	_expect("the nodes are the same ones", before.size() > 1 and _hydrated == before, true)

	await _teleport(PLANET, _moved(start, Vector3(0, 0, -1500)))
	_expect("1,500 m is in the same region", _core.region(PLANET, _place), region)
	_look("1,500 m north")
	_expect("the origin moved", _scene.origin, _place)

	await _teleport(PLANET, _moved(start, Vector3(0, 0, -1900)))
	_expect("400 m more is in another region", _core.region(PLANET, _place) != region, true)
	_look("over the edge of the region")
	_expect("the origin moved with the region", _scene.origin, _place)

	await _go_to_a_site("site/settlement", PLANET, _moved(start, Vector3(120_000, 0, 30_000)))
	_expect("it is 100 km away", _length(_place, start) > 100_000, true)
	_look("100 km away")
	var near: Array[Dictionary] = _core.nearby(200.0, _scene.origin)
	var is_container := func(entity: Dictionary) -> bool: return entity["kind"] == "container"
	_expect("a container is near", near.any(is_container), true)
	var is_resident := func(entity: Dictionary) -> bool: return entity["kind"] == "resident"
	_expect("a resident is near", near.any(is_resident), true)
	# The residents walk while the origin stays.
	var places := _near(200.0)
	await _wait(8 * HOUR)
	_look("100 km away, 8 hours later")
	_expect("a resident is somewhere else", _near(200.0) == places, false)


func _go_to_the_moon() -> void:
	# The same three numbers, so that only the body says that the origin has to move.
	await _teleport(MOON, _place)
	_look_at_the_origin("the same coordinates on the moon")
	await _go_to_a_site("site/", MOON, PackedFloat64Array([900_000.0, 500_000.0, 400_000.0]))
	_look("the moon")
	_expect("the gravity readout of the moon", _readout("Gravity").contains("1.49 m/s²"), true)

	# From other numbers, so that a turn of the heading would show here.
	await _teleport(PLANET, _new_game().player_position())
	_look_at_the_origin("back on the planet")


## The second realm has one body and no star, so the lamp is on there at any time.
func _go_to_the_second_realm() -> void:
	await _go_to_a_site("site/", FAR, PackedFloat64Array([2_400_000.0, 0.0, 0.0]))
	for when: String in ["the second realm", "the second realm, 8 hours later"]:
		var bodies: Array[Dictionary] = _core.sky()
		_expect(when + ": no star and no other body is in the sky", bodies.size(), 0)
		_expect(when + ": no light of a star", _scene.sky.light.visible, false)
		_expect(when + ": the lamp is on", _lamp_is_on(), true)
		await _wait(8 * HOUR)
	var lamp := _lamp()
	_expect("the lamp reaches farther than 5 m", lamp != null and lamp.omni_range > 5.0, true)
	await _teleport(PLANET, _new_game().player_position())
	_look_at_the_origin("back from the second realm")


## No sky is there (ADR 0007, D4). That is a state to show, and no fault.
func _go_too_far_for_a_sky() -> void:
	await _teleport(MOON, PackedFloat64Array([0.0, 0.0, 1e300]))
	_expect("there is no sky", _core.sky() is String, true)
	_expect_no_sky("too far for a sky")
	_expect("the origin is far away", _scene.origin, _place)
	_expect("no patch where Godot has no number for it", _scene.terrain.mesh == null, true)


## What the demo has not: a star straight up, a second star, a body too small for a number, and
## one with the player in it.
func _show_another_sky() -> void:
	var bodies: Array[Dictionary] = [
		{"id": "a", "kind": "star", "direction": Vector3.UP, "angular_radius": 0.01},
		{"id": "b", "kind": "star", "direction": Vector3.RIGHT, "angular_radius": 0.01},
		{"id": "c", "kind": "moon", "direction": Vector3.LEFT, "angular_radius": 0.0},
		{"id": "d", "kind": "moon", "direction": Vector3.BACK, "angular_radius": PI},
	]
	_scene.sky.show_bodies(bodies)
	_expect("the light of a star straight up", _scene.sky.light.global_basis.z.distance_to(Vector3.UP) < 1e-5, true)
	_expect("a disc of no size has axes", _scene.sky.discs["c"].basis.determinant() > 0, true)
	_expect("a disc all round covers half the sky", snappedf(_scene.sky.discs["d"].basis.get_scale().x, 1), _scene.sky.DISTANCE)

	# The light and the background, by the sine of the star's elevation.
	var skies: Array[Color] = []
	var energies: Array[float] = []
	var weak: Array[float] = []
	for sine: float in [-0.11, -0.09, 0.05, 0.11, 0.29, 0.31]:
		bodies[0]["direction"] = Vector3(sqrt(1 - sine * sine), sine, 0)
		_scene.sky.show_bodies(bodies)
		skies.append(_background())
		energies.append(_scene.sky.light.light_energy)
		weak.append(_weak_light())
	_expect("no light from under the horizon", energies[0] + energies[1], 0.0)
	_expect("less light from near the horizon", energies[2] > 0 and energies[2] < 1, true)
	_expect("all the light from 6 degrees up", energies[3], 1.0)
	_expect("where the night ends", skies[0] == Palette.SPACE_BLACK and skies[1] != Palette.SPACE_BLACK, true)
	_expect("where the day starts", skies[4] != Palette.DEEP_BLUE and skies[5] == Palette.DEEP_BLUE, true)
	_expect("a weak light at night, and more by day", weak[0] > 0 and weak[5] > weak[0] and weak[5] < 1, true)

	# The last sky above is a day. The lamp leaves it as it was.
	_expect("by day the lamp is off", _lamp_is_on(), false)
	_expect("by day the light of the star", _scene.sky.light.light_color, Color.WHITE)
	_expect("by day the weak light", is_equal_approx(weak[5], 0.2), true)
	_expect("by day the colour of the weak light", _scene.get_world_3d().environment.ambient_light_color, Palette.LIGHT_GREY)

	# The lamp follows the sky that is given: it goes on and off with the star.
	var lamps := []
	for sine: float in [-0.01, 0.01]:
		bodies[0]["direction"] = Vector3(sqrt(1 - sine * sine), sine, 0)
		_scene.sky.show_bodies(bodies)
		lamps.append(_lamp_is_on())
	_expect("the lamp is on just under the horizon, and off just above it", lamps, [true, false])
	var moon: Array[Dictionary] = [{"id": "c", "kind": "moon", "direction": Vector3.UP, "angular_radius": 0.01}]
	_scene.sky.show_bodies(moon)
	_expect("the lamp is on where a moon is up and no star", _lamp_is_on(), true)


func _show_without_a_game() -> void:
	await _show("res://no-such/setting.toml")
	_expect("the reason why there is no game", _readout("No game").contains("no-such/setting.toml"), true)
	_expect("no light without a game", _scene.sky.light.visible, false)
	_expect("the sky without a game", _background(), Palette.SPACE_BLACK)
	_expect("no frame without a game", _scene.is_processing(), false)
	_expect("no step without a game", _scene.is_physics_processing(), false)
	# What a panic in the binding leaves (ADR 0015, D8).
	_scene.start(null)
	var words := _readout("No game")
	_expect("words of its own", words.length() > 20 and not words.contains("null"), true)


func _show_a_still_body() -> void:
	# It has more regions within 200 m than the core reads at once.
	await _show_a_body(2000)
	_expect("the reason why there is no gravity", _readout("Gravity").contains("has no gm"), true)
	_expect("the reason why nothing is near", _readout("Near").contains("regions"), true)
	_expect("nothing has a node without an answer", _scene.nodes.size(), 0)
	_expect_no_sky("a body that does not turn")

	_scene.set_physics_process(true)
	await process_frame
	_expect("the reason why there is no step", _readout("Step").contains("has no gm"), true)
	_expect("a step that is refused takes no time", _scene.core.time(), 0)
	_expect("the game goes on after it", _scene.is_physics_processing(), true)
	_scene.start(_new_game())
	await process_frame
	_expect("a step in another game", _scene.core.time() > 0, true)
	_expect("the reason goes with the next step", _readout("Step"), "")
	_scene.set_physics_process(false)


## Here only the query for 250 m would read too many regions.
func _show_small_regions() -> void:
	await _show_a_body(700)
	var core := _scene.core
	var near: Variant = core.nearby(200.0, _scene.origin)
	var why: Variant = core.nearby(250.0, _scene.origin)
	_expect("200 m has an answer, and 250 m has none", near is Array and why is String, true)
	if near is Array:
		var ids: Array[String] = []
		for entity: Dictionary in near:
			ids.append(entity["id"])
		_expect("something is within 200 m", ids.size() > 0, true)
		_expect("a node for each entity within 200 m", _scene.nodes.keys() == ids, true)
		_expect("the nodes in the scene there", _scene.get_node("Entities").get_child_count(), ids.size())
	_expect("the reason why 250 m has none", _readout("Near").contains(str(why)), true)

	# And here also the one for what the player can reach.
	await _show_a_body(100_000)
	_expect("the reason why nothing is in reach", _readout("In reach").contains("regions"), true)


func _show_a_body(region_grid: int) -> void:
	DirAccess.make_dir_recursive_absolute("user://still/pack/records")
	_write("user://still/setting.toml", 'id = "still"\npacks = ["pack"]')
	_write("user://still/pack/pack.toml", 'id = "still"\nversion = "0.1.0"')
	_write("user://still/pack/records/world.toml", STILL % region_grid)
	await _show("user://still/setting.toml")


func _write(path: String, text: String) -> void:
	var file := FileAccess.open(path, FileAccess.WRITE)
	file.store_string(text)
	file.close()


func _expect_no_sky(when: String) -> void:
	var why: String = _scene.core.sky()
	_expect(when + ": the overlay says why", _readout("Sky").contains(why), true)
	_expect(when + ": no light", _scene.sky.light.visible, false)
	_expect(when + ": no discs", _scene.sky.discs.size(), 0)
	_expect(when + ": no discs in the scene", _discs_in_the_scene(), 0)
	_expect(when + ": a black sky", _background(), Palette.SPACE_BLACK)
	_expect(when + ": the lamp is on", _lamp_is_on(), true)
	_expect(when + ": the weak light stays", _weak_light() > 0, true)


## What the binding says of places, against places worked out here from the axes of ADR 0007, D1.
func _check_binding() -> void:
	var core := _new_game()
	var start := core.player_position()
	var line := PackedFloat64Array([-800.0, 0.0, 300.0])
	_expect("the region of the start", core.region(PLANET, start), "gen:/corrowan/dassery/tannerow/r2-1100-960")
	_expect("the region of a centre", core.region(PLANET, PackedFloat64Array([0.0, 0.0, 0.0])), "")
	_expect("the region of a place on no body", core.region(STAR, start), "")
	_expect("the region of no origin", core.region("", PackedFloat64Array()), "")
	_expect("the region of two coordinates", core.region(PLANET, start.slice(1)), "")
	_expect("the region on what is no path ID", core.region("no path", start), "")

	var way := Vector3(300, 40, -500)
	_expect("a teleport", core.teleport(PLANET, _moved(start, way)), "ok")
	var place: Vector3 = core.player_place(start)
	_expect("a place is seen where it is", way.distance_to(place) < 0.001, true)
	_expect("a teleport over the edge", core.teleport(PLANET, _moved(start, Vector3(0, 0, -1900))), "ok")
	_expect("it is in another region", core.region(PLANET, core.player_position()) != core.region(PLANET, start), true)
	place = core.player_place(start)
	_expect("the axes are those of the origin's region", place.distance_to(Vector3(0, 0, -1900)) < 0.01, true)
	_expect("a teleport back", core.teleport(PLANET, start), "ok")
	var turn: float = core.turn(start, _moved(start, Vector3(1900, 0, 0)))
	_expect("the turn is worked out in 64 bits", PackedFloat32Array([turn])[0] != turn, true)

	# The player starts on the ground, so from 50 m above that it is 50 m down.
	_expect("the ground of the start", _depth(core, _above(start, 50.0)), 50.0)
	var ground: PackedVector3Array = core.ground(start, line)
	_expect("the places of a grid", ground.size(), 9)
	for i: int in ground.size():
		@warning_ignore("integer_division")
		var flat := Vector3(line[i % 3], ground[i].y, -line[i / 3])
		_expect("place %d of the grid is where it was asked for" % i, ground[i].distance_to(flat) < 1, true)
		_expect("place %d of the grid is on the ground" % i, _depth(core, _above(_moved(start, ground[i]), 50.0)), 50.0)

	var near: Array[Dictionary] = core.nearby(200.0, start)
	var kinds: Dictionary[String, String] = {}
	for entity: Dictionary in near:
		var id: String = entity["id"]
		var at: Vector3 = entity["place"]
		kinds[id.get_slice("site-0", 1)] = entity["kind"]
		_expect("a teleport to " + id, core.teleport(PLANET, _moved(start, at)), "ok")
		var here: Array[Dictionary] = core.nearby(0.01, start)
		_expect("it is there: " + id, here.has(entity), true)
	_expect("the kind of a site", kinds.get(""), "site/settlement")
	_expect("the kind of a building", kinds.get("/bunkhouse"), "building/house")
	_expect("the kind of an item", kinds.get("/bunkhouse/lamp"), "item/hand-lamp")

	var sky: Array[Dictionary] = core.sky()
	var seen: Dictionary[String, String] = {}
	for body: Dictionary in sky:
		seen[body["id"]] = body["kind"]
	var outer := "auth:/corrowan/dassery/outer-planet"
	# From the radius and how far the body is, give or take the shapes of the orbits.
	var about: Dictionary[String, Vector2] = {
		STAR: Vector2(5.9e8 / 9.4e10, 0.05), MOON: Vector2(1.1e6 / 1.2e8, 0.12), outer: Vector2(2.1e7 / 3.7e11, 1)
	}
	for body: Dictionary in sky:
		var id: String = body["id"]
		var angle: float = body["angular_radius"]
		_expect("the angular radius of " + id, absf(sin(angle) / about[id].x - 1) < about[id].y, true)
	_expect("the bodies in the sky", seen, {STAR: "star", MOON: "moon", outer: "planet"} as Dictionary[String, String])

	# An origin that is no place is an answer too.
	for bad: PackedFloat64Array in [PackedFloat64Array(), PackedFloat64Array([0.0, 0.0, 0.0]), PackedFloat64Array([NAN, 0.0, 1.0])]:
		_expect("a place from no origin", core.player_place(bad) is String, true)
		_expect("what is near no origin", core.nearby(200.0, bad) is String, true)
		_expect("the ground round no origin", core.ground(bad, line) is String, true)
		_expect("what is in reach from no origin", core.in_reach(bad) is String, true)
		_expect("a turn from no origin", core.turn(bad, start) is String, true)
		_expect("a turn to no origin", core.turn(start, bad) is String, true)
	var why := "the origin is in no region of the player's body"
	_expect("the reason why no origin has a place", core.player_place(PackedFloat64Array([0.0, 0.0, 0.0])), why)
	_expect("what is near, too far", core.nearby(1e6, start) is String, true)
	_expect("a grid with a place that is none", core.ground(start, PackedFloat64Array([0.0, INF])), PackedVector3Array())


## How far the ground is below a place, to a tenth of a metre.
func _depth(core: Core, place: PackedFloat64Array) -> float:
	var ground: PackedVector3Array = core.ground(place, PackedFloat64Array([0.0]))
	return snappedf(-ground[0].y, 0.1)


## Puts the player at the generated site that is nearest to a place, 20 m from its middle.
func _go_to_a_site(kind: String, body: String, from: PackedFloat64Array) -> void:
	await _teleport(body, from)
	var near: Variant = _core.nearby(10_000.0, from)
	var best := Vector3.INF
	if near is Array:
		for entity: Dictionary in near:
			var at: Vector3 = entity["place"]
			if str(entity["kind"]).begins_with(kind) and at.length() < best.length():
				best = at
	_expect("%s is near " % kind + str(from), best.is_finite(), true)
	if best.is_finite():
		await _teleport(body, _moved(from, best + Vector3(20, 0, 0)))
		_expect("something is near the site", _near(200.0).size() > 0, true)


func _teleport(body: String, place: PackedFloat64Array) -> void:
	var old_body := _scene.origin_body
	var old := _scene.origin
	_expect("the answer to a teleport", _core.teleport(body, place), "ok")
	_body = body
	_place = place
	await process_frame
	if _scene.origin_body == old_body:
		var north := _axes(_scene.origin) * (_axes(old).transposed() * Vector3.FORWARD)
		_heading += atan2(north.x, -north.z)


func _wait(units: int) -> void:
	_expect("the answer to a wait", _core.wait(units), "ok")
	_time += units
	await process_frame


## The places of the entities within `radius` metres of the player, by their IDs.
func _near(radius: float) -> Dictionary[String, Vector3]:
	var places: Dictionary[String, Vector3] = {}
	var near: Variant = _core.nearby(radius, _scene.origin)
	if near is Array:
		for entity: Dictionary in near:
			places[entity["id"]] = entity["place"]
	return places


## The direction of the star, as the binding has it.
func _star() -> Vector3:
	var bodies: Array[Dictionary] = _core.sky()
	for body: Dictionary in bodies:
		if body["id"] == STAR:
			return body["direction"]
	return Vector3.ZERO


func _lamp() -> OmniLight3D:
	return _scene.sky.get_node_or_null("Lamp")


func _lamp_is_on() -> bool:
	var lamp := _lamp()
	return lamp != null and lamp.is_visible_in_tree() and lamp.light_energy > 0


func _discs_in_the_scene() -> int:
	return _scene.sky.find_children("*", "MeshInstance3D", true, false).size()


func _is_drawn(node: VisualInstance3D) -> bool:
	return node.is_visible_in_tree() and node.layers & _scene.camera.cull_mask != 0


## The colour that Godot draws where nothing else is, or none if it draws no colour there.
func _background() -> Color:
	var environment := _scene.get_world_3d().environment
	if environment == null or environment.background_mode != Environment.BG_COLOR:
		return Color.TRANSPARENT
	return environment.background_color


func _weak_light() -> float:
	var environment := _scene.get_world_3d().environment
	if environment == null or environment.ambient_light_source != Environment.AMBIENT_SOURCE_COLOR:
		return 0
	return environment.ambient_light_energy


## Where the vertices of the ground are in the scene.
func _vertices() -> PackedVector3Array:
	var mesh: ArrayMesh = _scene.terrain.mesh
	if mesh == null:
		return PackedVector3Array()
	var places: PackedVector3Array = mesh.surface_get_arrays(0)[Mesh.ARRAY_VERTEX]
	return _scene.terrain.global_transform * places


## Unlike the base's, this keeps the caption in the text.
func _readout(caption: String) -> String:
	var label: Label = _scene.overlay.readouts.get(caption)
	return label.text if label != null and label.is_visible_in_tree() else ""


func _parts(kind: String) -> int:
	var piece := Kit.make(kind)
	var parts := piece.get_child_count()
	piece.free()
	return parts


## Of each surface of a piece: where its corners are from the piece, and its colour.
func _look_of(piece: Node3D) -> Array:
	var look := []
	for part: MeshInstance3D in piece.find_children("*", "MeshInstance3D", true, false):
		var place := Transform3D.IDENTITY
		var node: Node3D = part
		while node != piece:
			place = node.transform * place
			node = node.get_parent()
		for i: int in part.mesh.get_surface_count():
			var corners: PackedVector3Array = part.mesh.surface_get_arrays(i)[Mesh.ARRAY_VERTEX]
			var material: StandardMaterial3D = part.mesh.surface_get_material(i)
			look.append([place * corners, material.albedo_color if material != null else null])
	return look


func _freed_look_of(piece: Node3D) -> Array:
	var look := _look_of(piece)
	piece.free()
	return look


## The place of the core that is `way` from `origin` along Godot's axes.
func _moved(origin: PackedFloat64Array, way: Vector3) -> PackedFloat64Array:
	var turned := _axes(origin).transposed() * way
	return PackedFloat64Array([origin[0] + turned.x, origin[1] + turned.y, origin[2] + turned.z])


func _seen_from(origin: PackedFloat64Array, place: PackedFloat64Array) -> Vector3:
	return _axes(origin) * Vector3(place[0] - origin[0], place[1] - origin[1], place[2] - origin[2])


## Turns a way in the frame of the body, which the origin is on, into Godot's axes: east is +X,
## up is +Y and north is -Z, in the middle of the region of the origin.
func _axes(origin: PackedFloat64Array) -> Basis:
	var grid := GRIDS[_body]
	var axis := 0
	for k: int in 3:
		if absf(origin[k]) > absf(origin[axis]):
			axis = k
	var up := Vector3.ZERO
	up[axis] = signf(origin[axis])
	for side: int in [(axis + 1) % 3, (axis + 2) % 3]:
		var part := 0.5 + atan(origin[side] / absf(origin[axis])) / (PI / 2)
		up[side] = tan(((floorf(part * grid) + 0.5) / grid - 0.5) * PI / 2)
	up = up.normalized()
	var east := Vector3(-up.y, up.x, 0).normalized()
	return Basis(east, up, east.cross(up)).transposed()


func _above(place: PackedFloat64Array, height: float) -> PackedFloat64Array:
	var part := 1 + height / _length(place, PackedFloat64Array([0.0, 0.0, 0.0]))
	return PackedFloat64Array([place[0] * part, place[1] * part, place[2] * part])


func _length(a: PackedFloat64Array, b: PackedFloat64Array) -> float:
	return sqrt((a[0] - b[0]) ** 2 + (a[1] - b[1]) ** 2 + (a[2] - b[2]) ** 2)


func _new_game() -> Core:
	return Core.new_game(ProjectSettings.globalize_path(SETTING), Main.SEED)
