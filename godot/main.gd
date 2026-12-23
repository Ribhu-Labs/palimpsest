## Starts a game in the demo setting and shows what the core says about it.
extends Label

const SETTING := "res://../settings/demo/setting.toml"
const SEED := 1


func _ready() -> void:
	var core: Variant = Core.new_game(ProjectSettings.globalize_path(SETTING), SEED)
	if core is String:
		text = core
		return
	@warning_ignore("integer_division")
	var seconds: int = core.time() / Core.SECOND
	text = "Game time: %d s\nBody: %s" % [seconds, core.player_body()]
