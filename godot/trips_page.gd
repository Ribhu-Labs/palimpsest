## The page of the panel for the transport network (ADR 0016, D14): the money of the player and what
## leaves the stop that they are at.
extends "res://panel.gd".Page

const Main := preload("res://main.gd")

## How many departures the page has.
const NEXT := 4

@onready var main: Main = owner


func fill() -> bool:
	clear()
	add_item("Money: %d" % main.core.money())
	var found: Variant = main.core.departures(NEXT)
	if found is not Array:
		add_item(str(found))
		return false
	var departures: Array[Dictionary] = found
	if departures.is_empty():
		add_item("No stop of a line is here")
	for it: Dictionary in departures:
		var time: int = it["time"]
		add_item("%s %s to %s, %d" % [_clock(time), it["name"], it["to_name"], it["fare"]])
	return true


## A game time without its seconds: a row is narrow.
func _clock(units: int) -> String:
	return main._clock(units).left(-3)
