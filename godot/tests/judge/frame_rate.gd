## Exits with 60 only if each of its two frames is 1/60 s long. The runner must fix the
## length of a frame, and must not pass this session (scripts/test-godot-session.sh).
extends SceneTree

var _frames := 0


func _process(delta: float) -> bool:
	_frames += 1
	if delta != 1.0 / 60:
		print("frame ", _frames, " took ", delta, " s")
		quit(1)
	elif _frames == 2:
		quit(60)
	return false
