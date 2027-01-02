## Fighting on the ground (docs/adr/0016-client-rendering-and-floating-origin.md, D17): the attack and
## the throw, which go with the live step, the mark of the aim, and the last outcome that the core tells:
## a line, and a white flash on whom it names, no two within half a second. It decides no hit and
## keeps no health.
extends "res://main.gd".Feature

const Main := preload("res://main.gd")
const Overlay := preload("res://overlay.gd")
const Palette := preload("res://palette.gd")
const Vitals := preload("res://vitals.gd")
const Flight := preload("res://flight.gd")
const Wildlife := preload("res://wildlife.gd")

## What the line says of an outcome, before what a person sees of whom it names.
const WORDS: Dictionary[String, String] = {"hit": "HIT", "killed": "KILLED", "hurt": "HURT BY"}
## The least live steps from the start of one flash to the next, whomever each is on: half a second.
const APART := 30
## For how many live steps a flash lasts: the first frame drawn after them ends it.
const FLASH := 12
## How far the line is from the bottom of the window, in pixels: above the mark of the take-off, and
## the panels of a flight and a ride, which are in its column.
const ABOVE := 140.0

# Made in `_ready`, so that a node that is freed before that leaves nothing behind.
var _mark: ColorRect
var _line: PanelContainer
var _text: Label
var _white: StandardMaterial3D
## Whom the flash is on, by its path ID, until its white is taken off.
var _flashed := ""
## The physics frame in which the last flash began, also one of a game that was left. `main.gd`
## takes a live step in each physics frame but those that it ends early, as at a load. Under the cover
## of a take-off, a landing or a jump its `_physics_process` does not run, and the count goes on.
var _began := -APART
## The game that the line is of.
var _of: Core

@onready var main: Main = owner
@onready var vitals: Vitals = $"../Vitals"


func _ready() -> void:
	main.stepping.connect(_fight)
	_mark = ColorRect.new()
	_mark.color = Palette.SIGNAL_YELLOW
	_mark.size = Vector2(6, 6)
	_mark.name = "Mark"
	add_child(_mark)
	_mark.set_anchors_and_offsets_preset(Control.PRESET_CENTER, Control.PRESET_MODE_KEEP_SIZE)
	_mark.hide()
	_line = PanelContainer.new()
	_text = Label.new()
	Overlay.dress(_line)
	_text.add_theme_color_override("font_color", Palette.WARM_WHITE)
	_line.add_child(_text)
	_line.name = "Line"
	add_child(_line)
	_line.set_anchors_and_offsets_preset(Control.PRESET_BOTTOM_RIGHT, Control.PRESET_MODE_MINSIZE, 24)
	_line.offset_left = -Flight.FROM_THE_RIGHT
	_line.offset_right = -Flight.FROM_THE_RIGHT
	_line.offset_top = -ABOVE
	_line.offset_bottom = -ABOVE
	_line.grow_horizontal = Control.GROW_DIRECTION_BEGIN
	_line.grow_vertical = Control.GROW_DIRECTION_BEGIN
	_line.hide()
	_white = StandardMaterial3D.new()
	_white.shading_mode = BaseMaterial3D.SHADING_MODE_UNSHADED
	_white.albedo_color = Palette.WARM_WHITE


## The attack and the throw for the live step, sent after the commands of every feature, as the
## walk's input is: one that passes time or moves the player, such as a wait in the same frame, would
## else drop the attack.
func _fight() -> void:
	if main.controls.just_pressed("attack"):
		# An empty answer has stopped the game: no throw goes after it.
		if not main.check_answer("Refused", main.core.attack(vitals.in_hand(), main.origin, main.heading, main.pitch)):
			return
	if main.controls.just_pressed("throw"):
		var item := vitals.in_hand()
		if item != "":
			main.check_answer("Refused", main.core.throw(item, main.heading, main.pitch))


## The binding keeps what the steps told since the last call, also those with the panel open.
func show_lines() -> void:
	_mark.visible = main.controls.aiming() and not main.core.condition()["dead"]
	if main.core != _of:
		_of = main.core
		_line.hide()
		_flashed = ""
	var named := ""
	for outcome: Dictionary in main.core.take_outcomes():
		var kind: String = outcome["outcome"]
		var id: String = outcome["id"]
		_text.text = "%-9s%s" % [WORDS[kind], outcome["what"]]
		_line.show()
		# One that was killed has no node any more, and its outcome gives no flash.
		if _node(id) != null:
			named = id
	var now := Engine.get_physics_frames()
	if named != "" and now - _began >= APART:
		# The last one is still white where no frame was drawn since it ended.
		_colour(false)
		_flashed = named
		_began = now
	_colour(now - _began < FLASH)


## The node of an animal or a resident, or `null`.
func _node(id: String) -> Node3D:
	var wildlife: Wildlife = main.get_node("Wildlife")
	return wildlife.nodes.get(id, main.nodes.get(id))


## Makes the whole of whom the flash is on white, over whatever colour its node has, or takes that off.
func _colour(white: bool) -> void:
	var node := _node(_flashed)
	if node != null:
		for mesh: MeshInstance3D in node.find_children("*", "MeshInstance3D", true, false):
			mesh.material_overlay = _white if white else null
	if not white:
		_flashed = ""
