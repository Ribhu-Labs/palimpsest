## The vehicles, and the marks of the stops and the landing places (ADR 0018, D12), in the
## setting `godot/tests/fixtures/ride/`: the player starts at the berth, which is the first stop of the
## tram, and vehicle 0 of the tram leaves there then. The live steps are stopped, so that the time is
## that of the waits.
extends "res://tests/client_session.gd"

const Kit := preload("res://kit.gd")
const Marks := preload("res://marks.gd")
## For the box that the piece of a vehicle has to stay in (`docs/pieces.md`).
const PieceLimits := preload("res://tests/session_pieces.gd")

const SETTING := "res://tests/fixtures/ride/setting.toml"
## The same lines and three more, two of which stop at the berth too.
const HUB := "res://tests/fixtures/ride/no_way/setting.toml"
const SLIP := "auth:/dock/home/slip"
const SHIP := "auth:/dock/skiff"
const BERTH := "auth:/dock/home/slip/r0-32-32/berth"
const WHARF := "auth:/dock/home/slip/r0-32-32/wharf"
const JETTY := "auth:/dock/home/slip/r0-32-32/jetty"
const QUAY := "auth:/dock/home/slip/r0-40-32/quay"
const TRAM := "gen:/dock/home/slip/tram/vehicle-0"
## How much ground the frame of a stop has to leave free beside a vehicle that waits there, in metres,
## on either side. A judgement from frames: with some 0.1 m the frame showed only as slivers beside a
## vehicle, and 2 m is more than a vehicle is wide from its middle, so the frame reads as round it.
const SEEN := 2.0

## The body-fixed place of each authored site of the body, by its name.
var _places: Dictionary[String, PackedFloat64Array] = {}


func _initialize() -> void:
	var main_scene: PackedScene = load("res://main.tscn")
	_scene = main_scene.instantiate()
	_scene.setting = ProjectSettings.globalize_path(SETTING)
	# Of this session alone, so that no key pressed in a window writes over a save of the demo.
	_scene.save_file = "user://transport_view/client.jsonl"
	root.add_child(_scene)
	if not _scene.is_node_ready():
		await _scene.ready
	_scene.set_physics_process(false)
	for place: Dictionary in _scene.core.destinations():
		_places[place["name"]] = place["position"]
	await _frames()
	_see_the_marks("at the start", [BERTH], [BERTH])
	_expect("the names at the berth", _names(BERTH), ["Tram"])
	await _load_another_game()
	await _follow_the_tram()
	await _move_the_origin()
	await _fly_and_land()
	await _go_to_other_sites()
	if _failed:
		quit(1)
		return
	print("SESSION-OK")
	quit(0)


## A game of a world with other lines takes the place of the first at the same origin, and then the
## first comes back.
func _load_another_game() -> void:
	var first := _scene.core
	var origin := _scene.origin
	_scene.start(Core.new_game(ProjectSettings.globalize_path(HUB), Main.SEED))
	_scene.set_physics_process(false)
	await _frames()
	_expect("the other game is seen from the same origin", _scene.origin, origin)
	_see_the_marks("in the other game", [BERTH], [BERTH])
	_expect("a hub's mark has all its lines", _names(BERTH), ["Crawler", "Hopper", "Tram"])
	_scene.start(first)
	_scene.set_physics_process(false)
	await _frames()


## 3 and 8 game seconds after it has left, the tram is some 50 and 130 m on.
func _follow_the_tram() -> void:
	var places: Array[Vector3] = []
	var front := Vector3.ZERO
	for units: int in [180, 300]:
		_expect("a wait", _scene.core.wait(units), "ok")
		await _frames()
		var tram: Dictionary = _near().get(TRAM, {})
		var node: Node3D = _scene.nodes.get(TRAM)
		_expect("the tram is near and has a node", not tram.is_empty() and node != null, true)
		if tram.is_empty() or node == null:
			return
		var place: Vector3 = tram["place"]
		var turn: Quaternion = tram["turn"]
		_expect("the node of the tram is where the core has it", node.global_position.distance_to(place) < 0.01, true)
		_expect("and turned as the binding says", node.quaternion.is_equal_approx(turn), true)
		_expect("the names on the tram", _texts(node), ["tram"])
		places.append(node.global_position)
		front = node.global_basis.z
	var way := places[1] - places[0]
	_expect("the tram went %.0f m, which is over 50" % way.length(), way.length() > 50.0, true)
	_expect("its front is where it goes", front.dot(way.normalized()) > 0.999, true)


## 150 m from the berth, which is still near, and a new origin there: every place in the view changes.
func _move_the_origin() -> void:
	var at := _places["Berth"].duplicate()
	at[1] += 150.0
	_expect("150 m from the berth", _scene.core.teleport(SLIP, at), "ok")
	await _frames()
	var before := _scene.origin
	# As `start` of the scene does, which makes it take the player's place.
	_scene.origin_body = ""
	_scene.origin = PackedFloat64Array()
	await _frames()
	_expect("the origin moved", _scene.origin != before, true)
	_see_the_marks("from a new origin", [BERTH], [BERTH])


## The ship goes up at the berth and lands there again, which puts it on the landing place. Aboard, the
## camera still draws what the names of a stop and of a vehicle are drawn on. So far up nothing of the
## ground is near.
func _fly_and_land() -> void:
	_expect("back to the berth", _scene.core.teleport(SLIP, _places["Berth"]), "ok")
	await _frames()
	var layers: Array[int] = []
	for thing: Node in [_mark(BERTH, "Stop"), _scene.nodes.get(TRAM)]:
		var labels: Array = [] if thing == null else thing.find_children("*", "Label3D", true, false)
		for label: Label3D in labels:
			layers.append(label.layers)
	_expect("a name on the stop and one on the tram", layers.size(), 2)
	_expect("take off", _scene.core.take_off(), "ok")
	await _frames()
	_expect("aboard", _scene.space.flight.is_empty(), false)
	_see_the_marks("aboard, far up", [], [])
	for layer: int in layers:
		_expect("aboard the camera draws the layer of a name", layer & _scene.camera.cull_mask != 0, true)
	_expect("land at the berth", _scene.core.land(BERTH), "ok")
	await _frames()
	var ship: Node3D = _scene.nodes.get(SHIP)
	var landing := _mark(BERTH, "Landing")
	_expect("the ship and the landing mark are there", ship != null and landing != null, true)
	if ship != null and landing != null:
		_expect("the ship stands on the landing mark", ship.global_position.distance_to(landing.global_position) < 0.05, true)


## At the wharf the jetty is near too, and at the quay no line stops.
func _go_to_other_sites() -> void:
	_expect("to the wharf", _scene.core.teleport(SLIP, _places["Wharf"]), "ok")
	await _frames()
	_see_the_marks("at the wharf", [JETTY, WHARF], [JETTY, WHARF])
	_expect("the names at the wharf", _names(WHARF), ["Tram"])
	_expect("the names at the jetty", _names(JETTY), ["Ferry"])
	_expect("to the quay", _scene.core.teleport(SLIP, _places["Quay"]), "ok")
	await _frames()
	_see_the_marks("at the quay", [], [QUAY])


func _frames() -> void:
	await process_frame
	await process_frame


## What the binding gives as near, by ID.
func _near() -> Dictionary:
	var found := {}
	for entity: Dictionary in _scene.core.nearby(200.0, _scene.origin):
		found[entity["id"]] = entity
	return found


## The mark of a site with this name, `Stop` or `Landing`, if it has one.
func _mark(site: String, which: String) -> Node3D:
	var marks: Marks = _scene.get_node("Marks")
	return marks.nodes[site].get_node_or_null(which) if marks.nodes.has(site) else null


func _texts(thing: Node) -> Array:
	var labels := [] if thing == null else thing.find_children("*", "Label3D", true, false)
	return labels.map(func(label: Label3D) -> String: return label.text)


## The lines of the names on a site's stop mark, in the order of the letters.
func _names(site: String) -> Array:
	var names := []
	for text: String in _texts(_mark(site, "Stop")):
		names.append_array(text.split("\n"))
	names.sort()
	return names


## The ground that is drawn can be 0.22 m off that of the core, where the marks are (ADR 0016, D4). So
## every bar of a mark goes farther than that over its place and under it.
func _see_the_bars(when: String, mark: Node3D) -> void:
	for mesh: MeshInstance3D in mark.find_children("*", "MeshInstance3D", true, false):
		# As seen from the mark, whose frame can be turned along the ground.
		var box := mark.global_transform.affine_inverse() * mesh.global_transform * mesh.get_aabb()
		var over := box.end.y
		var under := -box.position.y
		_expect(when + ": a bar goes %.2f m over its place and %.2f m under it" % [over, under], over > 0.22 and under > 0.22, true)


## The frame of a stop stays square to north and east, and a vehicle faces along its line, so one
## that waits there stands over it turned any way. Whichever way, a line from the middle of the stop
## across the vehicle meets a bar of the frame as it is built at least `SEEN` past the side of the
## widest vehicle. The widest is the box that a file of a pack can fill, or a piece of the kit that is
## wider.
func _see_it_is_wide(when: String, mark: Node3D) -> void:
	var limit: Vector3 = PieceLimits.LIMITS["vehicle"][1]
	var half := limit.x
	for kind: String in Kit.PIECES:
		if kind.get_slice("/", 0) == "vehicle":
			var piece := Kit.make(kind)
			root.add_child(piece)
			for corner: Vector3 in _corners(piece):
				half = maxf(half, absf(corner.x))
			piece.free()
	var bars: Array[AABB] = []
	for mesh: MeshInstance3D in mark.find_children("*", "MeshInstance3D", true, false):
		bars.append(mark.global_transform.affine_inverse() * mesh.global_transform * mesh.get_aabb())
	var least := INF
	for degrees: int in range(0, 360, 5):
		var across := Vector3.RIGHT.rotated(Vector3.UP, deg_to_rad(degrees))
		var reach := INF
		for bar: AABB in bars:
			var hit: Variant = bar.intersects_segment(Vector3.ZERO, across * 100.0)
			if hit is Vector3:
				var met: Vector3 = hit
				reach = minf(reach, met.length())
		# A side without a bar would leave nothing to see there.
		least = minf(least, reach - half if reach < INF else -half)
	_expect(when + ": the stop mark leaves %.2f m free beside the widest vehicle" % least, least >= SEEN, true)


## The corners of the boxes of all the meshes of a thing, as seen from it.
func _corners(thing: Node3D) -> Array[Vector3]:
	var corners: Array[Vector3] = []
	for mesh: MeshInstance3D in thing.find_children("*", "MeshInstance3D", true, false):
		var from_thing := thing.global_transform.affine_inverse() * mesh.global_transform
		for end: int in 8:
			corners.append(from_thing * mesh.get_aabb().get_endpoint(end))
	return corners


## A mark lies along the ground: the core has the ground under each corner of its frame at the corner.
## A level frame of a stop is some 4 cm off here, and one of a landing place some 5 cm.
func _see_it_lie(when: String, mark: Node3D) -> void:
	var half := 0.0
	for corner: Vector3 in _corners(mark):
		half = maxf(half, corner.x)
	for x: float in [-half, half]:
		for z: float in [-half, half]:
			var corner := mark.to_global(Vector3(x, 0, z))
			# East and north of the origin, and the last but one of the four places is that at both.
			var found: PackedVector3Array = _scene.core.ground(_scene.origin, PackedFloat64Array([corner.x, -corner.z]))
			var off := absf(corner.y - found[2].y)
			_expect(when + ": a corner of the %s mark is %.3f m off the ground" % [mark.name.to_lower(), off], off < 0.02, true)


## The sites with a stop mark and with a landing mark are these, and each mark is where the core says.
func _see_the_marks(when: String, stops: Array, landings: Array) -> void:
	var marks: Marks = _scene.get_node("Marks")
	var sites: Array = marks.nodes.keys()
	sites.sort()
	_expect(when + ": the sites with a stop mark", sites.filter(func(site: String) -> bool: return _mark(site, "Stop") != null), stops)
	_expect(when + ": the sites with a landing mark", sites.filter(func(site: String) -> bool: return _mark(site, "Landing") != null), landings)
	var near := _near()
	for site: String in stops:
		var mark := _mark(site, "Stop")
		if mark == null:
			continue
		var place: Vector3 = near[site]["place"]
		_expect(when + ": the stop mark is at " + site, mark.is_visible_in_tree() and mark.global_position.distance_to(place) < 0.01, true)
		_see_the_bars(when, mark)
		_see_it_is_wide(when, mark)
		_see_it_lie(when, mark)
	for site: String in landings:
		var mark := _mark(site, "Landing")
		if mark == null:
			continue
		var of: Dictionary = _scene.core.marks(site, _scene.origin)
		var place: Vector3 = of["landing"]
		_expect(when + ": the landing mark is at the landing place of " + site, mark.is_visible_in_tree() and mark.global_position.distance_to(place) < 0.01, true)
		_see_the_bars(when, mark)
		_see_it_lie(when, mark)
