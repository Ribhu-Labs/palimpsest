## Helpers that sessions of the client share: a session extends this script. Its name is no
## `session_*.gd`, so the step `client sessions` of `scripts/gate.sh` does not run it by itself.
extends SceneTree

const Main := preload("res://main.gd")

## The time units of a live step.
const STEP := 24

var _failed := false
var _scene: Main
## The keys that `_press` here sends, by their actions, each by where it lies on the keyboard.
var _keys: Dictionary[String, Key]


## The game that `_steps` takes its time from.
func _game() -> Core:
	return _scene.core


## Lets the scene take so many steps, one on each physics frame. `waited` is the time that passes
## besides.
func _steps(count: int, waited: int = 0) -> void:
	var core := _game()
	var before := core.time()
	for i: int in count:
		await physics_frame
	_expect("the units that pass in %d steps" % count, core.time() - before, count * STEP + waited)


## Holds the key of an action down for so many steps. What a press does once, it does in the second of
## them, because the session presses where a physics frame has begun. `session_play.gd` gives the way
## that the player went, so the type is open.
func _hold(action: String, count: int, waited: int = 0) -> Variant:
	_press(action)
	await _steps(count, waited)
	_press(action, false)
	return null


func _press(action: String, pressed: bool = true) -> void:
	var event := InputEventKey.new()
	event.physical_keycode = _keys[action]
	event.pressed = pressed
	_send(event)


func _send(event: InputEvent) -> void:
	Input.parse_input_event(event)
	Input.flush_buffered_events()


## The text of a line without its caption, or none if the line is not there.
func _readout(caption: String) -> String:
	var line: Label = _scene.overlay.readouts.get(caption)
	return line.text.substr(10) if line != null and line.is_visible_in_tree() else ""


## The window of a headless Godot is 64 by 64, so this is the one that the player gets.
func _window() -> Rect2:
	var width: int = ProjectSettings.get_setting("display/window/size/viewport_width")
	var height: int = ProjectSettings.get_setting("display/window/size/viewport_height")
	return Rect2(0, 0, width, height)


func _expect(what: String, got: Variant, want: Variant) -> void:
	if typeof(got) != typeof(want) or got != want:
		print("%s: got %s, not %s" % [what, got, want])
		_failed = true
