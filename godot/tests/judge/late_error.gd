## Has a script error in a frame, and then ends like a session that passed. The runner must
## not pass it (scripts/test-godot-session.sh).
extends SceneTree

var _frames := 0


func _process(_delta: float) -> bool:
	_frames += 1
	if _frames == 2:
		_break()
	if _frames == 3:
		print("SESSION-OK")
		quit(0)
	return false


func _break() -> void:
	var nothing: Callee = null
	nothing.call_what_is_not_there()


class Callee:
	func call_what_is_not_there() -> void:
		pass
