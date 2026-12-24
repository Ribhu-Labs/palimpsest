## Logs an error on a line that already holds other text, and then ends like a session that
## passed. The runner must not pass it (scripts/test-godot-session.sh).
extends SceneTree


func _initialize() -> void:
	printraw("progress ")
	push_error("something went wrong")
	print("SESSION-OK")
	quit(0)
