## Flying the ship (ADR 0016, D12): on every physics frame of play aboard it gives the core the
## flight input from the flying column of the control table (D8), and it shows the readout of the
## flight on a panel in the lower right. It computes no motion.
extends "res://main.gd".Feature

const Main := preload("res://main.gd")
const Overlay := preload("res://overlay.gd")
const Palette := preload("res://palette.gd")

## How far the panel is from the right of the window, in pixels: left of that of the condition
## (`vitals.gd`).
const FROM_THE_RIGHT := 436.0

# Made in `_ready`, so that a node that is freed before that leaves nothing behind.
var _panel: PanelContainer
var _text: Label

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
	_panel.offset_left = -FROM_THE_RIGHT
	_panel.offset_right = -FROM_THE_RIGHT
	_panel.grow_horizontal = Control.GROW_DIRECTION_BEGIN
	_panel.grow_vertical = Control.GROW_DIRECTION_BEGIN
	_panel.hide()


## The flight of `space.gd` is the one that the core gave in this frame.
func act(_delta: float) -> bool:
	var flight := main.space.flight
	if flight.is_empty():
		return true
	var controls := main.controls
	var way := controls.vector("strafe_left", "strafe_right", "thrust_back", "thrust_forward")
	var thrust := Vector3(way.x, way.y, controls.axis("descend", "ascend"))
	var turn := Vector3(controls.axis("turn_down", "turn_up"), controls.axis("roll_left", "roll_right"), controls.axis("turn_right", "turn_left"))
	var assisted: bool = flight["assistance"]
	main.core.set_flight_input(thrust, turn, assisted != controls.just_pressed("flight_assist"))
	return true


func show_lines() -> void:
	var flight := main.space.flight
	_panel.visible = not flight.is_empty()
	if flight.is_empty():
		return
	var velocity: Vector3 = flight["velocity"]
	var lines := PackedStringArray(["SPEED   %.1f m/s" % velocity.length()])
	if flight.has("height"):
		lines.append("HEIGHT  %.0f m" % flight["height"])
	lines.append("BODY    %s" % flight["body"])
	lines.append("ASSIST  %s" % ("on" if flight["assistance"] else "off"))
	_text.text = "\n".join(lines)
