## Prints the sign and exits with 60 if each of its two frames is 1/60 s long, and else exits
## with 1. The runner must not pass it (scripts/test-godot-session.sh).
extends SceneTree

var _frames := 0


func _process(delta: float) -> bool:
	_frames += 1
	if delta != 1.0 / 60:
		print("frame ", _frames, " took ", delta, " s")
		quit(1)
	elif _frames == 2:
		print("SESSION-OK")
		quit(60)
	return false
