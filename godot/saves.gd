## The page of the panel that loads the save before the last one
## (docs/adr/0016-client-rendering-and-floating-origin.md, D9).
extends "res://panel.gd".Page

const Main := preload("res://main.gd")

@onready var main: Main = owner


func fill() -> bool:
	clear()
	add_item("Load the earlier save" if Core.has_earlier_save(_file()) else "There is no earlier save")
	return true


func choose(_row: int) -> bool:
	if not Core.has_earlier_save(_file()):
		return true
	# As with the key, the frame ends with a load that works.
	return not main.take_load(Core.load_earlier(ProjectSettings.globalize_path(main.setting), _file()))


func _file() -> String:
	return ProjectSettings.globalize_path(main.save_file)
