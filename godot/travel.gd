## The first page of the panel: the places that the player can go to. Milestone 1 has no ships, so this
## stands in for travel (docs/adr/0016-client-rendering-and-floating-origin.md, M4).
extends "res://panel.gd".Page

const Main := preload("res://main.gd")

## In the order of the list, in the form of `Core.destinations`.
var _places: Array[Dictionary] = []

@onready var main: Main = owner


func fill() -> bool:
	clear()
	_places = []
	var places: Variant = main.core.destinations()
	main._show_reason("Refused", places)
	if places is not Array:
		return false
	_places = places
	for place: Dictionary in _places:
		var title: String = place["name"]
		add_item(title)
	return true


func choose(row: int) -> bool:
	var body: String = _places[row]["body"]
	var position_there: PackedFloat64Array = _places[row]["position"]
	return main.check_answer("Refused", main.core.teleport(body, position_there))
