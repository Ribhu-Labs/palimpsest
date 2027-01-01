## While the player rides, a panel in the place of that of the flight has the line, the stop that it
## goes to and the time left (ADR 0016, D14). It asks the core on every drawn frame whether they
## ride, and keeps nothing of how far the ride is.
extends "res://main.gd".Feature

const Main := preload("res://main.gd")
const Overlay := preload("res://overlay.gd")
const Palette := preload("res://palette.gd")
const Flight := preload("res://flight.gd")

# Made in `_ready`, so that a node that is freed before that leaves nothing behind.
var _panel: PanelContainer
var _text: Label
## The names of the line and the stop of the ride, and the game, the line and the stop that they are
## of: asked once a ride (`Core.ride_names`).
var _names := PackedStringArray()
var _of: Array = []

@onready var main: Main = owner


func _ready() -> void:
	_panel = PanelContainer.new()
	_text = Label.new()
	Overlay.dress(_panel)
	_text.add_theme_color_override("font_color", Palette.WARM_WHITE)
	_panel.add_child(_text)
	_panel.name = "Panel"
	add_child(_panel)
	_panel.set_anchors_and_offsets_preset(Control.PRESET_BOTTOM_RIGHT, Control.PRESET_MODE_MINSIZE, 24)
	_panel.offset_left = -Flight.FROM_THE_RIGHT
	_panel.offset_right = -Flight.FROM_THE_RIGHT
	_panel.grow_horizontal = Control.GROW_DIRECTION_BEGIN
	_panel.grow_vertical = Control.GROW_DIRECTION_BEGIN
	_panel.hide()


func show_lines() -> void:
	var ride: Dictionary = main.core.ride()
	_panel.visible = not ride.is_empty()
	if ride.is_empty():
		# It holds the game, which a load or a new game replaces.
		_of = []
		return
	var of: Array = [main.core, ride["line"], ride["to"]]
	if of != _of:
		_of = of
		_names = main.core.ride_names()
	var left: int = ride["left"]
	_text.text = "LINE  %s\nTO    %s\nLEFT  %s" % [_names[0], _names[1], main._clock(left)]
