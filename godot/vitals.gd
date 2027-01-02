## The condition of the player on a panel of its own in the lower right, what is in hand, and its use
## (docs/adr/0016-client-rendering-and-floating-origin.md, D10). Its node is the first under
## `Features`, so that no other feature acts for a player who is dead.
extends "res://main.gd".Feature

const Main := preload("res://main.gd")
const Overlay := preload("res://overlay.gd")
const Palette := preload("res://palette.gd")

## The path ID of the item in hand, which the next use takes, and an attack and a throw. It is input,
## as the heading is, and a load resets it.
var _held := ""
## The game that `_held` is of.
var _of: Core
var _panel := PanelContainer.new()
var _text := Label.new()

@onready var main: Main = owner


func _ready() -> void:
	Overlay.dress(_panel)
	_text.add_theme_color_override("font_color", Palette.WARM_WHITE)
	_text.custom_minimum_size.x = 376
	_text.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	_panel.add_child(_text)
	_panel.name = "Panel"
	add_child(_panel)
	_panel.set_anchors_and_offsets_preset(Control.PRESET_BOTTOM_RIGHT, Control.PRESET_MODE_MINSIZE, 24)
	_panel.grow_horizontal = Control.GROW_DIRECTION_BEGIN
	_panel.grow_vertical = Control.GROW_DIRECTION_BEGIN
	# Until the core has been asked, there is nothing to show.
	_panel.hide()


func act(_delta: float) -> bool:
	if main.core.condition()["dead"]:
		return false
	var turn := int(main.controls.just_pressed("item_next")) - int(main.controls.just_pressed("item_previous"))
	var use := main.controls.just_pressed("use_item")
	if turn == 0 and not use:
		return true
	var items := _items()
	if items.is_empty():
		return true
	_held = items[clampi(_in_hand(items) + turn, 0, items.size() - 1)]["id"]
	return not use or main.check_answer("Refused", main.core.use_item(_held))


func show_lines() -> void:
	var condition: Dictionary = main.core.condition()
	var lines := PackedStringArray()
	if condition["dead"]:
		lines.append(_line("DEAD", "load: F9, or Back on a pad"))
		# The core refuses the steps of a dead player, and this says it better.
		main.overlay.show_readout("Step", "")
	lines.append(_line("HEALTH", "%d of %d" % [condition["health"], condition["ceiling"]]))
	for harm: String in ["oxygen", "temperature"]:
		lines.append(_line(harm.to_upper(), _taken(condition, harm)))
	for need: String in ["fatigue", "hunger", "thirst"]:
		lines.append(_line(need.to_upper(), str(condition[need])))
	for harm: String in ["radiation", "toxins"]:
		if condition[harm] > 0:
			lines.append(_line(harm.to_upper(), _taken(condition, harm)))
	var items := _items()
	if not items.is_empty():
		var at := _in_hand(items)
		_held = items[at]["id"]
		var kind: String = items[at]["kind"]
		lines.append(_line("IN HAND", "%s (%d of %d)" % [kind.trim_prefix("item/"), at + 1, items.size()]))
	_text.text = "\n".join(lines)
	_panel.show()


## The path ID of what is in hand, or an empty text with nothing in hand.
func in_hand() -> String:
	var items := _items()
	if items.is_empty():
		return ""
	return items[_in_hand(items)]["id"]


func _items() -> Array[Dictionary]:
	var items: Array[Dictionary] = []
	var carried: Variant = main.core.carried()
	if carried is Array:
		items = carried
	return items


## Where `_held` is in `items`, or 0, the first, where it is not carried.
func _in_hand(items: Array[Dictionary]) -> int:
	if _of != main.core:
		_of = main.core
		_held = ""
	for i: int in items.size():
		if items[i]["id"] == _held:
			return i
	return 0


func _line(caption: String, text: String) -> String:
	return "%-12s%s" % [caption, text]


## What a harm takes, in points of health an hour.
func _taken(condition: Dictionary, harm: String) -> String:
	var points: int = condition[harm]
	return "-%d health an hour" % points if points > 0 else "ok"
