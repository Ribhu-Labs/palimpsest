## The player on foot: looking, walking, jumping, taking, dropping and waiting. On a ride they look,
## and the wait skips to the arrival (`controls.gd` says which keys count there).
extends "res://main.gd".Feature

const Main := preload("res://main.gd")

## How fast the view turns, in radians per second.
const TURNING := PI / 2
## One game hour, in time units.
const HOUR := 3600 * Core.SECOND

@onready var main: Main = owner


func _ready() -> void:
	main.stepping.connect(_move)


func act(delta: float) -> bool:
	main.heading += main.controls.axis("look_left", "look_right") * TURNING * delta
	main.pitch = clampf(main.pitch + main.controls.axis("look_down", "look_up") * TURNING * delta, -PI / 2, PI / 2)
	if main.controls.just_pressed("take"):
		var item := first_id(_nearest_in_reach())
		if item != "" and not main.check_answer("Refused", main.core.take(item)):
			return false
	if main.controls.just_pressed("drop"):
		var item := first_id(main.core.carried())
		if item != "" and not main.check_answer("Refused", main.core.drop(item)):
			return false
	if main.controls.just_pressed("wait"):
		var ride: Dictionary = main.core.ride()
		# shortcut: the core refuses a wait over 30 standard days, so a ride with more than that left
		# is not skipped; wait in parts when a pack has such a line.
		var units: int = ride.get("left", HOUR)
		return main.check_answer("Refused", main.core.wait(units))
	return true


func show_lines() -> void:
	main.overlay.show_readout("Carried", _carried(main.core.carried()))
	main.overlay.show_readout("In reach", _kinds(_nearest_in_reach()))


## The input of the walk for the live step. It follows the commands of every feature: the heading is
## along the axes of the origin, which an anomaly can move.
func _move() -> void:
	if main.controls.just_pressed("jump"):
		main.core.jump()
	main.core.set_move_input(main.controls.vector("move_left", "move_right", "move_back", "move_forward"), main.heading)


## The item within the core's reach that is nearest to the player, and of two equally near the
## first one by ID. An array with no item or with one, or what the core gave for no answer.
func _nearest_in_reach() -> Variant:
	var items: Variant = main.core.in_reach(main.origin)
	if items is not Array:
		return items
	var here: Vector3 = main.core.player_place(main.origin)
	var nearest: Array[Dictionary] = []
	var least := INF
	for item: Dictionary in items:
		var place: Vector3 = item["place"]
		if place.distance_to(here) < least:
			least = place.distance_to(here)
			nearest = [item]
	return nearest


## What a query of items gave: their kinds, or the reason why it has no answer.
func _kinds(items: Variant) -> String:
	if items is not Array:
		return str(items)
	var kinds := PackedStringArray()
	for item: Dictionary in items:
		var kind: String = item["kind"]
		kinds.append(kind.trim_prefix("item/"))
	return ", ".join(kinds)


## The number comes first, because the kinds can be cut.
func _carried(items: Variant) -> String:
	var kinds := _kinds(items)
	return "%d: %s" % [len(items), kinds] if items is Array and kinds != "" else kinds
