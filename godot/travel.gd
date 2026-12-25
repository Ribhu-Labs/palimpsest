## The panel of the places that the player can go to. Milestone 1 has no ships, so this stands in for
## travel (docs/adr/0016-client-rendering-and-floating-origin.md, D11). It takes no input itself:
## `main.gd` moves its mark, opens and closes it and does what is chosen, so that a press does one thing.
extends PanelContainer

const Overlay := preload("res://overlay.gd")

var list := ItemList.new()

## In the order of the list, in the form of `Core.destinations`.
var _places: Array[Dictionary] = []


func _ready() -> void:
	Overlay.dress(self)
	list.custom_minimum_size = Vector2(376, 300)
	# With the focus Godot would move the mark too: Page Down does so.
	list.focus_mode = Control.FOCUS_NONE
	add_child(list)


func open(places: Array[Dictionary]) -> void:
	_places = places
	list.clear()
	for place: Dictionary in places:
		var title: String = place["name"]
		list.add_item(title)
	show()
	if not places.is_empty():
		list.select(0)


## Moves the mark so many places down, and no farther than an end of the list.
func move(places: int) -> void:
	var marked := list.get_selected_items()
	if not marked.is_empty():
		list.select(clampi(marked[0] + places, 0, _places.size() - 1))
		list.ensure_current_is_visible()


## The marked place, or an empty one if the list has none.
func chosen() -> Dictionary:
	var marked := list.get_selected_items()
	return _places[marked[0]] if not marked.is_empty() else {}
