## Gives a command an argument that is a `Variant`, and else is a session that passes. Godot
## must not load it (scripts/test-godot-session.sh; ADR 0015, D8).
extends SceneTree


func _initialize() -> void:
	var core: Core = Core.new_game(ProjectSettings.globalize_path("res://../settings/demo/setting.toml"), 1)
	var units: Variant = 13
	print("the answer to a wait: ", core.wait(units))
	print("SESSION-OK")
	quit(0)
