## Starts a game in the demo setting and shows what the core says about it.
extends Label

const SETTING := "res://../settings/demo/setting.toml"
const SEED := 1


func _ready() -> void:
	var game: Variant = Core.new_game(ProjectSettings.globalize_path(SETTING), SEED)
	if game is not Core:
		text = str(game)
		return
	var core: Core = game
	# No time passes: it is here to show how a script calls a command (ADR 0015, D8).
	var answer := core.wait(0)
	if answer != "ok":
		text = "The wait was not done: %s" % answer
		return
	@warning_ignore("integer_division")
	var seconds: int = core.time() / Core.SECOND
	text = "Game time: %d s\nBody: %s" % [seconds, core.player_body()]
