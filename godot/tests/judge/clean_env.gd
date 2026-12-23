## Passes only if the variable that scripts/test-godot-session.sh plants is not in the
## environment. The runner must pass it. It never prints a variable.
extends SceneTree


func _initialize() -> void:
	if OS.has_environment("PALIMPSEST_CANARY"):
		print("the caller's PALIMPSEST_CANARY reached Godot")
		quit(1)
		return
	print("SESSION-OK")
	quit(0)
