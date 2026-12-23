## Prints the sign twice. The runner must not pass it (scripts/test-godot-session.sh).
extends SceneTree


func _initialize() -> void:
	print("SESSION-OK")
	print("SESSION-OK")
	quit(0)
