## Plays a game: it gives the core the player's input and one live step on every physics frame but
## those under the cover of a take-off, a landing or a jump (`take_off.gd`), and shows the world
## around the player. It gives a command, saves and loads only for a key or its control on a pad. On every frame
## it asks the core again, and what it keeps between frames is no state that a save needs: the origin
## and the nodes can be made again at any time, and the view is the client's own
## (docs/adr/0016-client-rendering-and-floating-origin.md).
##
## Each child of the node `Features` is a `Feature` of the client. They act, and show, in the order of
## the children.
extends Node3D

## Emitted in a frame of play, after every feature has acted and right before the live step: for what
## a feature has to send after the commands of all of them.
signal stepping

const Pieces := preload("res://pieces.gd")
const Overlay := preload("res://overlay.gd")
const PagedPanel := preload("res://panel.gd")
const Controls := preload("res://controls.gd")
const SkyView := preload("res://sky.gd")
const Terrain := preload("res://terrain.gd")
const SpaceView := preload("res://space.gd")

const SEED := 1
## How far the player goes from the origin before it moves to them, in metres.
const FARTHEST := 1024.0
## An entity gets a node within the first distance, and loses it beyond the second.
const HYDRATE := 200.0
const DEHYDRATE := 250.0
const EYES := Vector3(0, 1.7, 0)

## The core reads files and not the project, so an export has the settings and the packs beside the
## program (docs/adr/0017-release-package.md, D7).
var setting := ("res://.." if OS.has_feature("editor") else OS.get_executable_path().get_base_dir()).path_join("settings/demo/setting.toml")
## The one save of that setting. Another setting needs another file.
var save_file := "user://saves/demo.jsonl"

var core: Core
## What the scripts of the client read the input through.
var controls := Controls.new()
## The render origin, a place on the player's body.
var origin_body := ""
var origin := PackedFloat64Array()
## The angle of the view on foot from north to east, along the axes of the origin's region, and the
## one upwards, in radians.
var heading := 0.0
var pitch := 0.0
## What shows the entities of this game.
var pieces := Pieces.new([])
## The node of each hydrated entity, by its path ID.
var nodes: Dictionary[String, Node3D] = {}
## Whether the ground was left out at the origin, for the globe of `space.gd`.
var _far_up := false

@onready var camera: Camera3D = $Camera
@onready var terrain: Terrain = $Terrain
@onready var sky: SkyView = $Sky
@onready var overlay: Overlay = $Screen/Overlay
@onready var panel: PagedPanel = $Screen/Panel
@onready var space: SpaceView = $Features/Space


## A part of the client, under the node `Features`.
class Feature extends Node:
	## Reads the input of this physics frame and sends commands for it. Says whether the frame goes on.
	func act(_delta: float) -> bool:
		return true


	## Updates what it shows.
	func show_lines() -> void:
		pass


	func first_id(items: Variant) -> String:
		if items is Array:
			for item: Dictionary in items:
				return item["id"]
		return ""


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


## Takes what a load of a save gave, for the key and for the page of the saves. Says whether it gave a
## game, which then goes in place of this one.
func take_load(game: Variant) -> bool:
	if game is not Core:
		overlay.show_readout("Refused", _why_none(game))
		return false
	start(game)
	_read_narrator()
	return true


## Not a part of `start`, which a session calls with a game of its own: that game gets no narrator.
func _read_narrator() -> void:
	var path := ProjectSettings.globalize_path(setting)
	# The name of the file without its path, which can fill the rows of the line by itself.
	check_answer("Narrator", core.read_narrator(path).trim_prefix(path.get_base_dir() + "/"))


## Shows why the core refused a command, an attack, a throw or a step, or that it did not. An empty
## answer means that the call failed: that ends the game (ADR 0015, D8). Says whether the game goes on.
func check_answer(caption: String, answer: String) -> bool:
	if answer == "":
		_stop("The game has stopped, because a call failed. Godot's log may have the reason.")
		return false
	overlay.show_readout(caption, "" if answer == "ok" else answer)
	return true


func _physics_process(delta: float) -> void:
	# Before the step, which takes the heading along the axes of the player's region.
	_move_origin()
	controls.enter(_mode())
	if panel.visible or controls.just_pressed("panel"):
		if _use_the_panel():
			core.set_move_input(Vector2.ZERO, heading)
			if not space.flight.is_empty():
				var assisted: bool = space.flight["assistance"]
				core.set_flight_input(Vector3.ZERO, Vector3.ZERO, assisted)
			_step()
		# What is held as the panel opens or closes counts only after it was let go of.
		controls.enter(_mode())
		return
	if controls.just_pressed("load"):
		if take_load(Core.load(ProjectSettings.globalize_path(setting), ProjectSettings.globalize_path(save_file))):
			return
	if controls.just_pressed("save"):
		var answer := core.save(ProjectSettings.globalize_path(save_file))
		if not check_answer("Refused", answer):
			return
		if answer == "ok":
			overlay.show_readout("Saved", _clock(core.time()))
	for feature: Feature in $Features.get_children():
		if not feature.act(delta):
			return
	stepping.emit()
	# A feature's command can have stopped the game.
	if is_physics_processing():
		_step()


func _step() -> void:
	if check_answer("Step", core.pump()):
		check_answer("Step", core.step())


## The mode that the player is in: that of the open panel, and else flying as the core has the
## flight, which `space.gd` asked for in this frame, and else on a ride or on foot as it says now.
func _mode() -> Controls.Mode:
	if panel.visible:
		return Controls.Mode.PANEL
	if not space.flight.is_empty():
		return Controls.Mode.FLIGHT
	return Controls.Mode.FOOT if core.ride().is_empty() else Controls.Mode.RIDE


## Opens the panel, or does what a press asks of the open one. In such a frame no other key plays:
## the same buttons and keys also walk, jump and drop. Says whether the frame goes on.
func _use_the_panel() -> bool:
	if not panel.visible:
		panel.open()
	elif controls.just_pressed("panel") or controls.just_pressed("ui_cancel"):
		panel.hide()
	elif controls.just_pressed("ui_accept"):
		return panel.choose()
	else:
		panel.turn(int(controls.just_pressed("page_right")) - int(controls.just_pressed("page_left")))
		panel.move(int(controls.just_pressed("ui_down")) - int(controls.just_pressed("ui_up")))
	return true


func _process(delta: float) -> void:
	_move_origin()
	var here: Variant = core.player_place(origin)
	if here is Vector3:
		camera.position = here + EYES
	if space.flight.is_empty():
		camera.rotation = Vector3(pitch, -heading, 0)
	else:
		# The camera turns with the ship, whose node has its front at +Z.
		var attitude: Quaternion = space.flight["attitude"]
		camera.quaternion = attitude * Quaternion(Vector3.UP, PI)
	sky.position = camera.position
	_hydrate(delta)
	var bodies: Array[Dictionary] = []
	var seen: Variant = core.sky()
	if seen is Array:
		bodies = seen
	sky.show_bodies(bodies, space.flight)
	_show_reason("Sky", seen)
	_show_readouts()


## Why `Core.new_game` or `Core.load` gave no game.
func _why_none(given: Variant) -> String:
	return given if given is String else "The core gave no reason. Godot's log may have one."


func _stop(why: String) -> void:
	overlay.show_readout("No game", why)
	sky.show_bodies([])
	panel.hide()
	set_process(false)
	set_physics_process(false)


## The origin moves to the player when they are far from it or in another region. That is also
## when they are on another body, because the path in the ID of a region, after its layer, starts
## with that of its body. A load can give a player who has no place from any origin: then it moves on
## every frame, and the ground says why. The view goes straight on: the heading turns with the north
## of the origin's region. It also moves when the globe takes the place of the ground or gives it back
## (ADR 0016, D11).
func _move_origin() -> void:
	var body := core.player_body()
	var here := core.player_position()
	var far_up := space.look(here)
	if far_up == _far_up and core.region(body, here) == core.region(origin_body, origin):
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
	_far_up = far_up
	var places := PackedVector3Array()
	# Where the globe stands for the ground, the core is not asked for any.
	var ground: Variant = places if far_up else core.ground(origin, terrain.offsets)
	if ground is PackedVector3Array:
		places = ground
	terrain.show_ground(places)
	_show_reason("Ground", ground)


func _hydrate(seconds: float) -> void:
	# Aboard, the camera looks along the row of modules, and their names would lie on each other.
	const Kit := preload("res://kit.gd")
	camera.set_cull_mask_value(Kit.NAME_LAYER, space.flight.is_empty())
	var near := _nearby(HYDRATE)
	var around := _nearby(DEHYDRATE)
	# The wider query can be refused alone. What it has is never less than `near`.
	if around.is_empty():
		around = near
	# An animal is built from parts, so its node is not among these.
	const Wildlife := preload("res://wildlife.gd")
	var wildlife: Wildlife = $Wildlife
	wildlife.show_animals(near, around, seconds)
	const Marks := preload("res://marks.gd")
	var marks: Marks = $Marks
	marks.show_marks(near, around)
	for entity: Dictionary in near:
		var id: String = entity["id"]
		var kind: String = entity["kind"]
		# The node of the ship is made of its modules, and anew when they are others.
		var layout: Array = []
		if kind == "ship":
			var ship: Variant = core.ship()
			if ship is Dictionary:
				layout = ship["layout"]
			if nodes.has(id) and nodes[id].get_meta("layout") != layout:
				nodes[id].free()
				nodes.erase(id)
		if kind != "animal" and not nodes.has(id):
			nodes[id] = pieces.make_ship(layout) if kind == "ship" else pieces.make(kind)
			$Entities.add_child(nodes[id])
	overlay.show_readout("Pieces", pieces.refused)
	var gone := nodes.duplicate()
	for entity: Dictionary in around:
		var id: String = entity["id"]
		if nodes.has(id):
			nodes[id].position = entity["place"]
			if entity.has("turn"):
				nodes[id].quaternion = entity["turn"]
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


func _show_readouts() -> void:
	overlay.show_readout("Time", _clock(core.time()))
	overlay.show_readout("Body", core.player_body())
	var gravity: Variant = core.gravity()
	overlay.show_readout("Gravity", "%.2f m/s²" % gravity if gravity is float else str(gravity))
	var here := core.player_position()
	overlay.show_readout("Position", "%.1f  %.1f  %.1f m" % [here[0], here[1], here[2]])
	for feature: Feature in $Features.get_children():
		feature.show_lines()


func _clock(units: int) -> String:
	@warning_ignore("integer_division")
	var seconds := units / Core.SECOND
	@warning_ignore("integer_division")
	return "%d d %02d:%02d:%02d" % [seconds / 86400, seconds / 3600 % 24, seconds / 60 % 60, seconds % 60]


## Shows the reason that a query gave in place of an answer, if it gave one.
func _show_reason(caption: String, answer: Variant) -> void:
	overlay.show_readout(caption, str(answer) if answer is String else "")
