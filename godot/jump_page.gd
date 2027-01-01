## The page of the panel for the jumps of the ship (ADR 0016, D15). The rows, their cut and the
## panel that opens again are those of the page of the trips.
extends "res://trips_page.gd"


func fill() -> bool:
	clear()
	_asks = []
	var aboard: Variant = main.core.aboard()
	if aboard is not bool or not aboard:
		_add("The player is not aboard the ship")
		return true
	var ship: Dictionary = main.core.ship()
	_add("Fuel: %d" % ship["fuel"])
	_add("Bodies here:")
	_add_bodies()
	return true


func choose(_row: int) -> bool:
	return true


func _add_bodies() -> void:
	var bodies: Array[Dictionary] = main.core.system_bodies()
	for body: Dictionary in bodies:
		var id: String = body["id"]
		_add_jump("%s, %s" % [body["name"], body["kind"]], id)


## A row with what a jump to this body takes, or why the core refuses it.
func _add_jump(what: String, body: String) -> void:
	var plan: Variant = main.core.jump_plan(body)
	if plan is not Dictionary:
		_add("%s: %s" % [what, plan])
		return
	var time: int = plan["time"]
	_add("%s: %s, fuel %d" % [what, _clock(time), plan["fuel"]])
