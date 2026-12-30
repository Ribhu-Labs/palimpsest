## Which mode reads which action (docs/adr/0016-client-rendering-and-floating-origin.md, D8). A
## control belongs to other actions in other modes, so a script reads the actions of its mode only.
extends RefCounted

## In flight no script reads yet: the core does not know flight.
enum Mode { FOOT, FLIGHT, PANEL }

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
}
