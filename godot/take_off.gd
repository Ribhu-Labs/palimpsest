## Take-off and landing (ADR 0016, D13): on foot the ship action of D8 takes off, and aboard it opens
## the page of the landing, which the panel has while the player is aboard. A take-off and a landing
## put a cover over the window. On foot a mark says that the player is near enough to take off.
extends "res://main.gd".Feature

const Main := preload("res://main.gd")
const Overlay := preload("res://overlay.gd")
const Palette := preload("res://palette.gd")
const Flight := preload("res://flight.gd")
const Landing := preload("res://landing.gd")

## On how many drawn frames the cover is up.
const FRAMES := 30

# Made in `_ready`, so that a node that is freed before that leaves nothing behind.
var _cover: ColorRect
var _words: Label
var _mark: PanelContainer
## The drawn frames that the cover still has.
var _left := 0

@onready var main: Main = owner


func _ready() -> void:
	_mark = PanelContainer.new()
	Overlay.dress(_mark)
	var text := Label.new()
	text.add_theme_color_override("font_color", Palette.WARM_WHITE)
	text.text = "TAKE OFF"
	_mark.add_child(text)
	_mark.name = "Mark"
	add_child(_mark)
	# Where the panel of the flight is aboard: this mark is on foot alone.
	_mark.set_anchors_and_offsets_preset(Control.PRESET_BOTTOM_RIGHT, Control.PRESET_MODE_MINSIZE, 24)
	_mark.offset_left = -Flight.FROM_THE_RIGHT
	_mark.offset_right = -Flight.FROM_THE_RIGHT
	_mark.grow_horizontal = Control.GROW_DIRECTION_BEGIN
	_mark.grow_vertical = Control.GROW_DIRECTION_BEGIN
	_mark.hide()

	var layer := CanvasLayer.new()
	layer.name = "Layer"
	# In front of `Screen`, which has the overlay and the paged panel.
	layer.layer = 2
	add_child(layer)
	_cover = ColorRect.new()
	_cover.name = "Cover"
	_cover.color = Palette.SPACE_BLACK
	_cover.theme = _mark.theme
	layer.add_child(_cover)
	_cover.set_anchors_and_offsets_preset(Control.PRESET_FULL_RECT)
	_words = Label.new()
	_words.add_theme_color_override("font_color", Palette.WARM_WHITE)
	_words.horizontal_alignment = HORIZONTAL_ALIGNMENT_CENTER
	_words.vertical_alignment = VERTICAL_ALIGNMENT_CENTER
	_cover.add_child(_words)
	_words.set_anchors_and_offsets_preset(Control.PRESET_FULL_RECT)
	# Words wider than the window stay in its middle.
	_words.grow_horizontal = Control.GROW_DIRECTION_BOTH
	_cover.hide()


func act(_delta: float) -> bool:
	if main.controls.just_pressed("take_off"):
		return done(main.core.take_off(), "TAKING OFF")
	if main.controls.just_pressed("land"):
		main.panel.open()
		main.panel.tabs.current_tab = main.panel.tabs.get_node("Landing").get_index()
	return true


## Shows why the core refused a take-off or a landing, or puts up the cover for one that was done.
## Says whether the frame goes on: after one that was done it does not.
func done(answer: String, words: String) -> bool:
	var goes_on := main.check_answer("Refused", answer)
	if answer != "ok":
		return goes_on
	_words.text = words
	_cover.show()
	_left = FRAMES
	# So that no key of play is read, and the game stands still. The scene is still drawn.
	main.set_physics_process(false)
	return false


func show_lines() -> void:
	_keep_the_page()
	var near: Variant = main.core.at_ship()
	_mark.visible = near is bool and near


## The first drawn frame after a take-off or a landing makes the scene anew, under the cover.
func _process(_delta: float) -> void:
	if not _cover.visible:
		return
	if _left > 0:
		_left -= 1
		return
	_cover.hide()
	# A game that stopped draws no frames of `main.gd`, and stays stopped.
	main.set_physics_process(main.is_processing())


## The page of the landing is among those of the panel just while the player is aboard, which
## `space.gd` has asked the core in this frame.
func _keep_the_page() -> void:
	var page := main.panel.tabs.get_node_or_null("Landing")
	if main.space.flight.is_empty():
		if page != null:
			page.free()
	elif page == null:
		var made := Landing.new()
		made.name = "Landing"
		made.main = main
		made.ship_action = self
		main.panel.tabs.add_child(made)
