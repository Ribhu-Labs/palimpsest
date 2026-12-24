## Calls a method of a game through a `Variant`, and else is a session that passes. Godot must
## not load it (scripts/test-godot-session.sh; ADR 0015, D8).
extends SceneTree


func _initialize() -> void:
	var game: Variant = Core.new_game(ProjectSettings.globalize_path("res://../settings/demo/setting.toml"), 1)
	if game is Core:
		print("the answer to a wait: ", game.wait(13))
	print("SESSION-OK")
	quit(0)
