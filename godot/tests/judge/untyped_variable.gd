## Holds a game in a variable with no static type, and else is a session that passes. Godot
## must not load it (scripts/test-godot-session.sh; ADR 0015, D8).
extends SceneTree


func _initialize() -> void:
	var core = _new_game()
	print("the answer to a wait: ", core.wait(13))
	print("SESSION-OK")
	quit(0)


func _new_game() -> Core:
	return Core.new_game(ProjectSettings.globalize_path("res://../settings/demo/setting.toml"), 1)
