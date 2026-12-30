## Checks the controls of the client (docs/adr/0016-client-rendering-and-floating-origin.md, D8):
## which actions each mode has, and that within one mode no control belongs to two of them.
extends "res://tests/client_session.gd"

const Controls := preload("res://controls.gd")

## The actions of each mode, from the table of the decision.
const MODES: Dictionary[Controls.Mode, Array] = {
	Controls.Mode.FOOT: [
		"move_forward", "move_back", "move_left", "move_right",
		"look_up", "look_down", "look_left", "look_right",
		"jump", "drop", "throw", "take", "wait", "consult", "panel", "attack", "aim",
		"take_off", "use_item", "item_previous", "item_next", "use_anomaly", "save", "load",
	],
	Controls.Mode.FLIGHT: [
		"thrust_forward", "thrust_back", "strafe_left", "strafe_right",
		"turn_up", "turn_down", "turn_left", "turn_right",
		"ascend", "descend", "flight_assist", "panel", "fire", "next_target",
		"land", "roll_left", "roll_right", "save", "load",
	],
	Controls.Mode.PANEL: [
		"ui_up", "ui_down", "page_left", "page_right", "ui_accept", "ui_cancel", "panel",
	],
}
## The one control that two actions of one mode share: B drops, and throws while the player aims.
const SHARED: Array[String] = ["drop", "throw"]
const SHARED_CONTROL := "button 1"


func _initialize() -> void:
	_look_at_the_modes()
	_look_at_the_controls()
	if _failed:
		quit(1)
		return
	print("SESSION-OK")
	quit(0)


func _look_at_the_modes() -> void:
	var in_a_mode: Array[String] = []
	for mode: Controls.Mode in MODES:
		var want := MODES[mode].duplicate()
		want.sort()
		var got: Array = Controls.ACTIONS[mode].duplicate()
		got.sort()
		_expect("the actions of mode %d" % mode, got, want)
		in_a_mode.append_array(got)
	for action: StringName in InputMap.get_actions():
		if not action.begins_with("ui_"):
			_expect("a mode reads " + action, in_a_mode.has(str(action)), true)


## Every action has a key and a control on a pad, and each of them belongs to one action of a mode.
func _look_at_the_controls() -> void:
	for mode: Controls.Mode in MODES:
		var owners: Dictionary[String, String] = {}
		for action: String in MODES[mode]:
			var controls := InputMap.action_get_events(action).map(_control)
			_expect(action + " has a key", controls.any(func(control: String) -> bool: return control.begins_with("key")), true)
			_expect(action + " has a control on a pad", controls.any(func(control: String) -> bool: return not control.begins_with("key")), true)
			for control: String in controls:
				var other: String = owners.get(control, "")
				if other != "" and other != action and not (control == SHARED_CONTROL and SHARED.has(other) and SHARED.has(action)):
					_expect("in mode %d, the action of %s besides %s" % [mode, control, other], action, other)
				owners[control] = action


func _control(event: InputEvent) -> String:
	if event is InputEventKey:
		return "key %d" % (event.physical_keycode if event.physical_keycode != KEY_NONE else event.keycode)
	if event is InputEventJoypadMotion:
		var motion: InputEventJoypadMotion = event
		return "axis %d %d" % [motion.axis, signf(motion.axis_value)]
	if event is InputEventJoypadButton:
		return "button %d" % event.button_index
	return str(event)
