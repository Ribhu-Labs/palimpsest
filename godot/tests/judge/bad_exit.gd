## Prints the sign and exits with 3. The runner must not pass it
## (scripts/test-godot-session.sh).
extends SceneTree


func _initialize() -> void:
	print("SESSION-OK")
	quit(3)
