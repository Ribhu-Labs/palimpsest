## The page of the panel for the transport network (ADR 0016, D14): the money of the player, what
## leaves the stop that they are at, and for each other stop of the lines there the trip of the
## core's plan. It computes no route, time or cost.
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
	var goals: Variant = main.core.goals()
	if goals is not Array:
		add_item(str(goals))
		return false
	var others: Array[Dictionary] = goals
	for goal: Dictionary in others:
		var id: String = goal["id"]
		var name_of: String = goal["name"]
		_add_plan(id, name_of)
	return true


## Where the trip goes, its cost and its risk, and for each walk and ride of it a row for the start
## and one for the end, or the reason why the core has no plan.
func _add_plan(goal: String, name_of: String) -> void:
	var found: Variant = main.core.trip(goal)
	if found is not Dictionary:
		add_item("To %s: %s" % [name_of, found])
		return
	var plan: Dictionary = found
	var risk: int = plan["risk"]
	add_item("To %s: fare %d, risk %.1f%%" % [name_of, plan["fare"], risk / 10.0])
	var legs: Array[Dictionary] = plan["legs"]
	for leg: Dictionary in legs:
		var departure: int = leg["departure"]
		var arrival: int = leg["arrival"]
		add_item("  %s  %s" % [leg["name"] if leg["name"] != "" else "walk", _clock(departure)])
		add_item("    to %s  %s" % [leg["to_name"], _clock(arrival)])


## A game time without its seconds: a row is narrow.
func _clock(units: int) -> String:
	return main._clock(units).left(-3)
