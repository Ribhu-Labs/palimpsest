## The page of the panel for sleeping (docs/adr/0016-client-rendering-and-floating-origin.md, D10).
extends "res://panel.gd".Page

const Main := preload("res://main.gd")

## How long a sleep the line asks for, in game hours.
const HOURS := 8

@onready var main: Main = owner


func fill() -> bool:
	clear()
	add_item("Sleep for %d hours" % HOURS)
	return true


func choose(_row: int) -> bool:
	return main.check_answer("Refused", main.core.sleep(HOURS * 3600 * Core.SECOND))
