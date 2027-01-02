## The page of the panel for the transport network (ADR 0016, D14): the money of the player, what
## leaves the stop that they are at, and for each other stop of the lines that leave there the trip
## of the core's plan. It computes no route, time or cost. Choosing a departure, or a row of a trip,
## buys a ticket: for a trip that of its first ride. With a ticket, choosing the first row boards.
## The panel hides before a choice, so it opens again for the reason where the core refuses.
extends "res://panel.gd".Page

const Main := preload("res://main.gd")

## How many departures the page has.
const NEXT := 4
## How many characters a row holds, beside the bar that a long list scrolls by.
const WIDE := 38
## How near a stop the player is to be at it, in metres, as the core has it.
# shortcut: a second copy of the core's `STOP_REACH`, which the binding does not give; have it give
# it once a change there is to reach this page.
const STOP_REACH := 5.0
## What a choice of the row of the boarding asks.
const BOARD: PackedStringArray = ["board"]

## For each row, what a choice of it asks: the line and the stop to buy a ticket to, `BOARD`, or
## nothing.
var _asks: Array[PackedStringArray] = []
## Why the core refused the last choice, while the panel opens again to say so.
var _refusal := ""

@onready var main: Main = owner


func fill() -> bool:
	clear()
	_asks = []
	if _refusal != "":
		_add(_refusal)
	var ticket: Dictionary = main.core.ticket()
	if not ticket.is_empty():
		_add_boarding()
		_add("Ticket: %s to %s" % [ticket["name"], ticket["to_name"]])
	_add("Money: %d" % main.core.money())
	var found: Variant = main.core.departures(NEXT)
	if found is not Array:
		_add(str(found))
		return false
	var departures: Array[Dictionary] = found
	if departures.is_empty():
		_add("No vehicle leaves here" if _at_a_stop() else "No stop of a line is here")
	for it: Dictionary in departures:
		var time: int = it["time"]
		var ask := PackedStringArray([it["line"], it["to"]])
		_add("%s %s to %s, %d" % [_clock(time), it["name"], it["to_name"], it["fare"]], ask)
	# Answered, as the departures were: both ask what is near.
	var goals: Array[Dictionary] = main.core.goals()
	for goal: Dictionary in goals:
		var id: String = goal["id"]
		var name_of: String = goal["name"]
		_add_plan(id, name_of)
	return true


func choose(row: int) -> bool:
	var ask := _asks[row]
	if ask.is_empty():
		return true
	var answer := main.core.board() if ask == BOARD else main.core.buy_ticket(ask[0], ask[1])
	if answer != "ok":
		_refusal = answer
		main.panel.open()
		main.panel.tabs.current_tab = get_index()
		_refusal = ""
	# After the panel opened, which clears the line. An empty answer stops the game here, and that
	# hides the panel again.
	return main.check_answer("Refused", answer)


## Whether a site in reach is a stop of a line.
func _at_a_stop() -> bool:
	var near: Variant = main.core.nearby(STOP_REACH, main.origin)
	if near is not Array:
		return false
	var found: Array[Dictionary] = near
	for entity: Dictionary in found:
		var kind: String = entity["kind"]
		if not kind.begins_with("site/"):
			continue
		var id: String = entity["id"]
		var of: Variant = main.core.marks(id, main.origin)
		if of is Dictionary and not (of["lines"] as PackedStringArray).is_empty():
			return true
	return false


## When the ticket's vehicle leaves and arrives, if it is boarded now, or why it cannot be. A tick
## of the wait can still suspend its line.
func _add_boarding() -> void:
	var found: Variant = main.core.boarding()
	if found is not Dictionary:
		_add(str(found), BOARD)
		return
	var boarding: Dictionary = found
	var departure: int = boarding["departure"]
	var arrival: int = boarding["arrival"]
	_add("Board: %s, there %s" % [_clock(departure), _clock(arrival)], BOARD)


## A text that is longer than a row, such as a reason of the core, takes more rows, each for the
## same choice. It is cut at a space, or anywhere in a word as long as a row, such as a path ID.
func _add(text: String, ask := PackedStringArray()) -> void:
	while text.length() > WIDE:
		var at := text.rfind(" ", WIDE)
		# Not in the spaces that a row starts with.
		if at <= 4:
			at = WIDE
		add_item(text.left(at))
		_asks.append(ask)
		text = "  " + text.substr(at).strip_edges(true, false)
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
