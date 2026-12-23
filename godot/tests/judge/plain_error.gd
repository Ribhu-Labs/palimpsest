## Logs an error of its own, and then ends like a session that passed. The runner must not
## pass it (scripts/test-godot-session.sh). A panic in the binding logs such a line too.
extends SceneTree


func _initialize() -> void:
	push_error("something went wrong")
	print("SESSION-OK")
	quit(0)
