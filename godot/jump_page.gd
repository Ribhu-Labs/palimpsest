## The page of the panel for the jumps of the ship (ADR 0016, D15). The rows, their cut and the
## panel that opens again are those of the page of the trips. Choosing a body jumps to it, under the
## cover of a take-off (`take_off.gd`).
extends "res://trips_page.gd"

const TakeOff := preload("res://take_off.gd")


func fill() -> bool:
	clear()
	_asks = []
	var aboard: Variant = main.core.aboard()
	if aboard is not bool or not aboard:
		_add("The player is not aboard the ship")
		return true
	if _refusal != "":
		_add(_refusal)
	var ship: Dictionary = main.core.ship()
	_add("Fuel: %d" % ship["fuel"])
	_add("Bodies here:")
	_add_bodies()
	_add("Systems:")
	_add_systems()
	return true


func choose(row: int) -> bool:
	var ask := _asks[row]
	if ask.is_empty():
		return true
	var cover: TakeOff = main.get_node("Features/TakeOff")
	var answer := main.core.jump_to(ask[0])
	# Not for an empty answer: that stops the game.
	if answer != "ok" and answer != "":
		_open_again(answer)
	# After the panel opened, which clears the line `Refused`.
	return cover.done(answer, "JUMPING")


## The panel hides before a choice, so it opens again on this page, with why the core refused in its
## first rows.
func _open_again(why: String) -> void:
	_refusal = why
	main.panel.open()
	main.panel.tabs.current_tab = get_index()
	_refusal = ""


func _add_bodies() -> void:
	var bodies: Array[Dictionary] = main.core.system_bodies()
	for body: Dictionary in bodies:
		var id: String = body["id"]
		_add_jump("%s, %s" % [body["name"], body["kind"]], id, PackedStringArray([id]))


func _add_systems() -> void:
	var systems: Array[Dictionary] = main.core.systems_near()
	for system: Dictionary in systems:
		var body: String = system["body"]
		_add_jump("%s, %.2f ly" % [system["name"], system["distance"]], body, PackedStringArray())


## A row with what a jump to this body takes, or why the core refuses it; `ask` is what a choice of
## it asks.
func _add_jump(what: String, body: String, ask: PackedStringArray) -> void:
	var plan: Variant = main.core.jump_plan(body)
	if plan is not Dictionary:
		_add("%s: %s" % [what, plan], ask)
		return
	var time: int = plan["time"]
	_add("%s: %s, fuel %d" % [what, _clock(time), plan["fuel"]], ask)
