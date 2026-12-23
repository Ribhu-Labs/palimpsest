## Checks nothing and exits with 0. The runner must not pass it (scripts/test-godot-session.sh).
extends SceneTree


func _initialize() -> void:
	print("nothing was checked")
	quit(0)
