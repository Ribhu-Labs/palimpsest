## The page of the panel for the transport network (ADR 0016, D14): the money of the player, what
## leaves the stop that they are at, and for each other stop of the lines there the trip of the
## core's plan. It computes no route, time or cost. Choosing a departure, or a row of a trip, buys a
## ticket: for a trip that of its first ride.
extends "res://panel.gd".Page

const Main := preload("res://main.gd")

## How many departures the page has.
const NEXT := 4

## For each row, the line and the stop that a choice of it buys a ticket to, or nothing.
var _asks: Array[PackedStringArray] = []

@onready var main: Main = owner


func fill() -> bool:
	clear()
	_asks = []
	var ticket: Dictionary = main.core.ticket()
	if not ticket.is_empty():
		_add("Ticket: %s to %s" % [ticket["name"], ticket["to_name"]])
	_add("Money: %d" % main.core.money())
	var found: Variant = main.core.departures(NEXT)
	if found is not Array:
		_add(str(found))
		return false
	var departures: Array[Dictionary] = found
	if departures.is_empty():
		_add("No stop of a line is here")
	for it: Dictionary in departures:
		var time: int = it["time"]
		var ask := PackedStringArray([it["line"], it["to"]])
		_add("%s %s to %s, %d" % [_clock(time), it["name"], it["to_name"], it["fare"]], ask)
	var goals: Variant = main.core.goals()
	if goals is not Array:
		_add(str(goals))
		return false
	var others: Array[Dictionary] = goals
	for goal: Dictionary in others:
		var id: String = goal["id"]
		var name_of: String = goal["name"]
		_add_plan(id, name_of)
	return true


func choose(row: int) -> bool:
	var ask := _asks[row]
	if ask.is_empty():
		return true
	return main.check_answer("Refused", main.core.buy_ticket(ask[0], ask[1]))


func _add(text: String, ask := PackedStringArray()) -> void:
	add_item(text)
	_asks.append(ask)


## Where the trip goes, its cost and its risk, and for each walk and ride of it a row for the start
## and one for the end, or the reason why the core has no plan.
func _add_plan(goal: String, name_of: String) -> void:
	var found: Variant = main.core.trip(goal)
	if found is not Dictionary:
		_add("To %s: %s" % [name_of, found])
		return
	var plan: Dictionary = found
	var risk: int = plan["risk"]
	var legs: Array[Dictionary] = plan["legs"]
	# The walk to a stop is not bought: the player is there, or the core says that they are not.
	var ask := PackedStringArray()
	for leg: Dictionary in legs:
		if ask.is_empty() and leg["line"] != "":
			ask = PackedStringArray([leg["line"], leg["to"]])
	_add("To %s: fare %d, risk %.1f%%" % [name_of, plan["fare"], risk / 10.0], ask)
	for leg: Dictionary in legs:
		var departure: int = leg["departure"]
		var arrival: int = leg["arrival"]
		_add("  %s  %s" % [leg["name"] if leg["name"] != "" else "walk", _clock(departure)], ask)
		_add("    to %s  %s" % [leg["to_name"], _clock(arrival)], ask)


## A game time without its seconds: a row is narrow.
func _clock(units: int) -> String:
	return main._clock(units).left(-3)
