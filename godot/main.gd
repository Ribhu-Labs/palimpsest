## Shows the world of a game around the player. It only reads the game: every frame it asks the
## core again, and what it keeps between frames, the origin and the nodes, can be made again at
## any time (docs/adr/0016-client-rendering-and-floating-origin.md).
extends Node3D

const Kit := preload("res://kit.gd")
const Overlay := preload("res://overlay.gd")
const SkyView := preload("res://sky.gd")
const Terrain := preload("res://terrain.gd")

const SEED := 1
## How far the player goes from the origin before it moves to them, in metres.
const FARTHEST := 1024.0
## An entity gets a node within the first distance, and loses it beyond the second.
const HYDRATE := 200.0
const DEHYDRATE := 250.0
const EYES := Vector3(0, 1.7, 0)

@export var setting := "res://../settings/demo/setting.toml"

var core: Core
## The render origin, a place on the player's body.
var origin_body := ""
var origin := PackedFloat64Array()
## The node of each hydrated entity, by its path ID.
var nodes: Dictionary[String, Node3D] = {}

@onready var camera: Camera3D = $Camera
@onready var terrain: Terrain = $Terrain
@onready var sky: SkyView = $Sky
@onready var overlay: Overlay = $Screen/Overlay


func _ready() -> void:
	start(Core.new_game(ProjectSettings.globalize_path(setting), SEED))


## Takes what `Core.new_game` gave: a game, or the reason why there is none.
func start(game: Variant) -> void:
	if game is not Core:
		var why := "The core gave no reason. Godot's log may have one."
		if game is String:
			why = game
		overlay.show_readout("No game", why)
		sky.show_bodies([])
		set_process(false)
		return
	core = game
	_process(0)


func _process(_delta: float) -> void:
	_move_origin()
	var here: Vector3 = core.player_place(origin)
	camera.position = here + EYES
	sky.position = camera.position
	_hydrate()
	var bodies: Array[Dictionary] = []
	var seen: Variant = core.sky()
	if seen is Array:
		bodies = seen
	sky.show_bodies(bodies)
	_show_reason("Sky", seen)
	_show_readouts()


## The origin moves to the player when they are far from it or in another region. That is also
## when they are on another body, because the path in the ID of a region, after its layer, starts
## with that of its body.
func _move_origin() -> void:
	var body := core.player_body()
	var here := core.player_position()
	if core.region(body, here) == core.region(origin_body, origin):
		var way: Vector3 = core.player_place(origin)
		if way.length() <= FARTHEST:
			return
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
			nodes[id] = Kit.make(kind)
			$Entities.add_child(nodes[id])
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


func _show_readouts() -> void:
	@warning_ignore("integer_division")
	var seconds := core.time() / Core.SECOND
	@warning_ignore("integer_division")
	var time := [seconds / 86400, seconds / 3600 % 24, seconds / 60 % 60, seconds % 60]
	overlay.show_readout("Time", "%d d %02d:%02d:%02d" % time)
	overlay.show_readout("Body", core.player_body())
	var gravity: Variant = core.gravity()
	overlay.show_readout("Gravity", "%.2f m/s²" % gravity if gravity is float else str(gravity))
	var here := core.player_position()
	overlay.show_readout("Position", "%.1f  %.1f  %.1f m" % [here[0], here[1], here[2]])


## Shows the reason that a query gave in place of an answer, if it gave one.
func _show_reason(caption: String, answer: Variant) -> void:
	overlay.show_readout(caption, str(answer) if answer is String else "")
