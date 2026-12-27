## Plays a game: it gives the core the player's input and one live step on every physics frame, and
## shows the world around the player. It gives a command, saves and loads only for a key or its
## control on a pad. On every frame it asks the core again, and what it keeps between frames is no
## state that a save needs: the origin and the nodes can be made again at any time, and the view is
## the client's own (docs/adr/0016-client-rendering-and-floating-origin.md).
extends Node3D

const Pieces := preload("res://pieces.gd")
const Overlay := preload("res://overlay.gd")
const Travel := preload("res://travel.gd")
const SkyView := preload("res://sky.gd")
const Terrain := preload("res://terrain.gd")

const SEED := 1
## How far the player goes from the origin before it moves to them, in metres.
const FARTHEST := 1024.0
## An entity gets a node within the first distance, and loses it beyond the second.
const HYDRATE := 200.0
const DEHYDRATE := 250.0
const EYES := Vector3(0, 1.7, 0)
## How fast the view turns, in radians per second.
const TURNING := PI / 2
## How near the centre of a site is whose market is shown, in metres. It is no rule: the core decides
## whether a consult can be there.
const MARKET_NEAR := 60.0
## One game hour, in time units.
const HOUR := 3600 * Core.SECOND

## The core reads files and not the project, so an export has the settings and the packs beside the
## program (docs/adr/0017-release-package.md, D7).
var setting := ("res://.." if OS.has_feature("editor") else OS.get_executable_path().get_base_dir()).path_join("settings/demo/setting.toml")
## The one save of that setting. Another setting needs another file.
var save_file := "user://saves/demo.jsonl"

var core: Core
## The render origin, a place on the player's body.
var origin_body := ""
var origin := PackedFloat64Array()
## The angle of the view from north to east, along the axes of the origin's region, and the one
## upwards, in radians.
var heading := 0.0
var pitch := 0.0
## What shows the entities of this game.
var pieces := Pieces.new([])
## The node of each hydrated entity, by its path ID.
var nodes: Dictionary[String, Node3D] = {}

@onready var camera: Camera3D = $Camera
@onready var terrain: Terrain = $Terrain
@onready var sky: SkyView = $Sky
@onready var overlay: Overlay = $Screen/Overlay
@onready var travel: Travel = $Screen/Travel


func _ready() -> void:
	start(Core.new_game(ProjectSettings.globalize_path(setting), SEED))
	if core != null:
		_read_narrator()


## Takes what `Core.new_game` or `Core.load` gave: a game, or the reason why there is none. A game
## goes in place of the one before, and the scene is made anew for it.
func start(game: Variant) -> void:
	if game is not Core:
		_stop(_why_none(game))
		return
	core = game
	pieces = Pieces.new(core.pack_directories())
	for id: String in nodes:
		nodes[id].free()
	nodes.clear()
	origin_body = ""
	origin = PackedFloat64Array()
	heading = 0.0
	pitch = 0.0
	overlay.show_readout("Refused", "")
	var differences := core.differences()
	overlay.show_readout("Loaded", "differences between this save and this world: %d" % differences if differences > 0 else "")
	_process(0)


## Not a part of `start`, which a session calls with a game of its own: that game gets no narrator.
func _read_narrator() -> void:
	var path := ProjectSettings.globalize_path(setting)
	# The name of the file without its path, which can fill the rows of the line by itself.
	check_answer("Narrator", core.read_narrator(path).trim_prefix(path.get_base_dir() + "/"))


## Shows why the core refused a command or a step, or that it did not. An empty answer means that
## the call failed: that ends the game (ADR 0015, D8). Says whether the game goes on.
func check_answer(caption: String, answer: String) -> bool:
	if answer == "":
		_stop("The game has stopped, because a call failed. Godot's log may have the reason.")
		return false
	overlay.show_readout(caption, "" if answer == "ok" else answer)
	return true


func _physics_process(delta: float) -> void:
	# Before the step, which takes the heading along the axes of the player's region.
	_move_origin()
	if travel.visible or Input.is_action_just_pressed("travel"):
		if _use_the_panel():
			core.set_move_input(Vector2.ZERO, heading)
			_step()
		return
	heading += Input.get_axis("look_left", "look_right") * TURNING * delta
	pitch = clampf(pitch + Input.get_axis("look_down", "look_up") * TURNING * delta, -PI / 2, PI / 2)
	if Input.is_action_just_pressed("load"):
		var game: Variant = Core.load(ProjectSettings.globalize_path(setting), ProjectSettings.globalize_path(save_file))
		if game is Core:
			start(game)
			_read_narrator()
			return
		overlay.show_readout("Refused", _why_none(game))
	if Input.is_action_just_pressed("save"):
		var answer := core.save(ProjectSettings.globalize_path(save_file))
		if not check_answer("Refused", answer):
			return
		if answer == "ok":
			overlay.show_readout("Saved", _clock(core.time()))
	if Input.is_action_just_pressed("take"):
		var item := _first_id(_nearest_in_reach())
		if item != "" and not check_answer("Refused", core.take(item)):
			return
	if Input.is_action_just_pressed("drop"):
		var item := _first_id(core.carried())
		if item != "" and not check_answer("Refused", core.drop(item)):
			return
	if Input.is_action_just_pressed("wait") and not check_answer("Refused", core.wait(HOUR)):
		return
	if Input.is_action_just_pressed("consult"):
		var market := _first_id(core.markets_near(MARKET_NEAR))
		if market != "" and not check_answer("Refused", core.consult(market)):
			return
	if Input.is_action_just_pressed("use_anomaly"):
		if not check_answer("Refused", core.use_anomaly()):
			return
		_move_origin()
	if Input.is_action_just_pressed("jump"):
		core.jump()
	core.set_move_input(Input.get_vector("move_left", "move_right", "move_back", "move_forward"), heading)
	_step()


func _step() -> void:
	if check_answer("Step", core.pump()):
		check_answer("Step", core.step())


## Opens the travel panel, or does what a press asks of the open one. In such a frame no other key
## plays: the same buttons and keys also walk, jump and drop. Says whether the game goes on.
func _use_the_panel() -> bool:
	if not travel.visible:
		var places: Variant = core.destinations()
		if places is Array:
			var offer: Array[Dictionary] = places
			travel.open(offer)
		_show_reason("Refused", places)
	elif Input.is_action_just_pressed("travel") or Input.is_action_just_pressed("ui_cancel"):
		travel.hide()
	elif Input.is_action_just_pressed("ui_accept"):
		travel.hide()
		var place := travel.chosen()
		if not place.is_empty():
			var body: String = place["body"]
			var position_there: PackedFloat64Array = place["position"]
			return check_answer("Refused", core.teleport(body, position_there))
	else:
		travel.move(int(Input.is_action_just_pressed("ui_down")) - int(Input.is_action_just_pressed("ui_up")))
	return true


func _process(_delta: float) -> void:
	_move_origin()
	var here: Variant = core.player_place(origin)
	if here is Vector3:
		camera.position = here + EYES
	camera.rotation = Vector3(pitch, -heading, 0)
	sky.position = camera.position
	_hydrate()
	var bodies: Array[Dictionary] = []
	var seen: Variant = core.sky()
	if seen is Array:
		bodies = seen
	sky.show_bodies(bodies)
	_show_reason("Sky", seen)
	_show_readouts()


## Why `Core.new_game` or `Core.load` gave no game.
func _why_none(given: Variant) -> String:
	return given if given is String else "The core gave no reason. Godot's log may have one."


func _stop(why: String) -> void:
	overlay.show_readout("No game", why)
	sky.show_bodies([])
	travel.hide()
	set_process(false)
	set_physics_process(false)


## The origin moves to the player when they are far from it or in another region. That is also
## when they are on another body, because the path in the ID of a region, after its layer, starts
## with that of its body. A load can give a player who has no place from any origin: then it moves on
## every frame, and the ground says why. The view goes straight on: the heading turns with the north
## of the origin's region.
func _move_origin() -> void:
	var body := core.player_body()
	var here := core.player_position()
	if core.region(body, here) == core.region(origin_body, origin):
		var place: Variant = core.player_place(origin)
		if place is Vector3:
			var way: Vector3 = place
			if way.length() <= FARTHEST:
				return
	if origin_body == body:
		var turn: Variant = core.turn(origin, here)
		if turn is float:
			heading += turn
	origin_body = body
	origin = here
	var ground: Variant = core.ground(origin, terrain.offsets)
	var places := PackedVector3Array()
	if ground is PackedVector3Array:
		places = ground
	terrain.show_ground(places)
	_show_reason("Ground", ground)


func _hydrate() -> void:
	var near := _nearby(HYDRATE)
	var around := _nearby(DEHYDRATE)
	# The wider query can be refused alone. What it has is never less than `near`.
	if around.is_empty():
		around = near
	for entity: Dictionary in near:
		var id: String = entity["id"]
		if not nodes.has(id):
			var kind: String = entity["kind"]
			nodes[id] = pieces.make(kind)
			$Entities.add_child(nodes[id])
	overlay.show_readout("Pieces", pieces.refused)
	var gone := nodes.duplicate()
	for entity: Dictionary in around:
		var id: String = entity["id"]
		if nodes.has(id):
			nodes[id].position = entity["place"]
			gone.erase(id)
	for id: String in gone:
		nodes[id].free()
		nodes.erase(id)


func _nearby(radius: float) -> Array[Dictionary]:
	var entities: Array[Dictionary] = []
	var near: Variant = core.nearby(radius, origin)
	if near is Array:
		entities = near
	_show_reason("Near", near)
	return entities


## The item within the core's reach that is nearest to the player, and of two equally near the
## first one by ID. An array with no item or with one, or what the core gave for no answer.
func _nearest_in_reach() -> Variant:
	var items: Variant = core.in_reach(origin)
	if items is not Array:
		return items
	var here: Vector3 = core.player_place(origin)
	var nearest: Array[Dictionary] = []
	var least := INF
	for item: Dictionary in items:
		var place: Vector3 = item["place"]
		if place.distance_to(here) < least:
			least = place.distance_to(here)
			nearest = [item]
	return nearest


func _first_id(items: Variant) -> String:
	if items is Array:
		for item: Dictionary in items:
			return item["id"]
	return ""


## What a query of items gave: their kinds, or the reason why it has no answer.
func _kinds(items: Variant) -> String:
	if items is not Array:
		return str(items)
	var kinds := PackedStringArray()
	for item: Dictionary in items:
		var kind: String = item["kind"]
		kinds.append(kind.trim_prefix("item/"))
	return ", ".join(kinds)


func _show_readouts() -> void:
	overlay.show_readout("Time", _clock(core.time()))
	overlay.show_readout("Body", core.player_body())
	var gravity: Variant = core.gravity()
	overlay.show_readout("Gravity", "%.2f m/s²" % gravity if gravity is float else str(gravity))
	var here := core.player_position()
	overlay.show_readout("Position", "%.1f  %.1f  %.1f m" % [here[0], here[1], here[2]])
	overlay.show_readout("Carried", _carried(core.carried()))
	overlay.show_readout("In reach", _kinds(_nearest_in_reach()))
	# These two show no reason: where they have no answer, the line `Near` says why.
	overlay.show_readout("Market", _market(core.markets_near(MARKET_NEAR)))
	var anomalies := PackedStringArray()
	var in_reach: Variant = core.anomalies_in_reach()
	if in_reach is PackedStringArray:
		anomalies = in_reach
	overlay.show_readout("Anomaly", ", ".join(anomalies))
	overlay.show_readout("News", _news(core.news()))


## The number comes first, because the kinds can be cut.
func _carried(items: Variant) -> String:
	var kinds := _kinds(items)
	return "%d: %s" % [len(items), kinds] if items is Array and kinds != "" else kinds


## The first market that `Core.markets_near` gave.
func _market(markets: Variant) -> String:
	if markets is Array:
		for market: Dictionary in markets:
			return "near, at %s: %s, stock %d, price %d" % [market["name"], market["good"], market["stock"], market["price"]]
	return ""


## The text is of the narrator, so it never stands alone (ADR 0011).
func _news(news: Dictionary) -> String:
	if news.is_empty():
		return ""
	if news["open"]:
		return "%s: no answer yet" % news["name"]
	return "%s, from the %s: %s" % [news["name"], news["source"], news["text"]]


func _clock(units: int) -> String:
	@warning_ignore("integer_division")
	var seconds := units / Core.SECOND
	@warning_ignore("integer_division")
	return "%d d %02d:%02d:%02d" % [seconds / 86400, seconds / 3600 % 24, seconds / 60 % 60, seconds % 60]


## Shows the reason that a query gave in place of an answer, if it gave one.
func _show_reason(caption: String, answer: Variant) -> void:
	overlay.show_readout(caption, str(answer) if answer is String else "")
