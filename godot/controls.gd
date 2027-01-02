## Which mode reads which action, and when an action that is held counts
## (docs/adr/0016-client-rendering-and-floating-origin.md, D8). A control belongs to other actions
## in other modes, so the scripts of the client read the input through this: an action of another mode
## reads as not pressed. `main.gd` says which mode it is.
extends RefCounted

enum Mode { FOOT, FLIGHT, PANEL, RIDE }

const ACTIONS: Dictionary[Mode, Array] = {
	Mode.FOOT: [
		"move_forward", "move_back", "move_left", "move_right",
		"look_up", "look_down", "look_left", "look_right",
		"jump", "drop", "throw", "take", "wait", "consult", "panel", "attack", "aim",
		"take_off", "use_item", "item_previous", "item_next", "use_anomaly", "save", "load",
	],
	Mode.FLIGHT: [
		"thrust_forward", "thrust_back", "strafe_left", "strafe_right",
		"turn_up", "turn_down", "turn_left", "turn_right",
		"ascend", "descend", "flight_assist", "panel", "fire", "next_target",
		"land", "roll_left", "roll_right", "save", "load",
	],
	# Godot's own `ui_left` and `ui_right` hear the left stick too, which only moves the mark, so
	# the pages have actions of their own.
	Mode.PANEL: ["ui_up", "ui_down", "page_left", "page_right", "ui_accept", "ui_cancel", "panel"],
	# On a ride the player is taken along: they look around, and `wait` skips to the arrival.
	Mode.RIDE: ["look_up", "look_down", "look_left", "look_right", "wait", "panel", "save", "load"],
}

var _mode := Mode.FOOT
## The actions of the mode that have been held since it began. They count after they are let go of.
var _waiting: Array = []


## Takes the mode that the player is in now. It is to be called on every physics frame on which the
## input is read, before it is read.
func enter(mode: Mode) -> void:
	_waiting = (_waiting if mode == _mode else ACTIONS[mode]).filter(Input.is_action_pressed)
	_mode = mode


## While the player aims, what drops throws: `drop` reads as not pressed, and `throw` as pressed for
## it. The one button of a pad that is both throws once.
func just_pressed(action: String) -> bool:
	if action == "throw":
		return aiming() and (_newly("throw") or _newly("drop"))
	return _newly(action) and not (action == "drop" and aiming())


## Whether the player aims: `aim` is held, and counts.
func aiming() -> bool:
	return _counts("aim") and Input.is_action_pressed("aim")


func _newly(action: String) -> bool:
	return _counts(action) and Input.is_action_just_pressed(action)


## As `Input.get_axis`.
func axis(negative: String, positive: String) -> float:
	var back := Input.get_action_strength(negative) if _counts(negative) else 0.0
	return (Input.get_action_strength(positive) if _counts(positive) else 0.0) - back


## As `Input.get_vector`, which cannot leave out one of its four actions.
func vector(left: String, right: String, back: String, forward: String) -> Vector2:
	var way := Vector2(_raw(right) - _raw(left), _raw(forward) - _raw(back))
	var dead_zone := InputMap.action_get_deadzone(left)
	return way.normalized() * clampf(inverse_lerp(dead_zone, 1.0, way.length()), 0.0, 1.0)


func _raw(action: String) -> float:
	return Input.get_action_raw_strength(action) if _counts(action) else 0.0


func _counts(action: String) -> bool:
	return ACTIONS[_mode].has(action) and not _waiting.has(action)
