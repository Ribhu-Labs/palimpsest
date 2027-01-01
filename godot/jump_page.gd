## The page of the panel for the jumps of the ship (ADR 0016, D15). The rows, their cut and the
## panel that opens again are those of the page of the trips. It lists the bodies of this system and
## the other systems. Choosing a system opens it again with the bodies of that one, after a row that
## goes back. Choosing a body jumps to it, under the cover of a take-off (`take_off.gd`).
extends "res://trips_page.gd"

const TakeOff := preload("res://take_off.gd")

## The path ID and the name of the system whose bodies the panel that is opening lists; empty for
## the first list of the page.
var _system := PackedStringArray()


func fill() -> bool:
	clear()
	_asks = []
	var aboard: Variant = main.core.aboard()
	if aboard is not bool or not aboard:
		_add("The player is not aboard the ship")
		return true
	if _refusal != "":
		_add(_refusal)
	if not _system.is_empty():
		_add("< Back", PackedStringArray(["back"]))
	var ship: Dictionary = main.core.ship()
	_add("Fuel: %d" % ship["fuel"])
	if _system.is_empty():
		_add("Bodies here:")
		_add_bodies("")
		_add("Systems:")
		_add_systems()
	else:
		_add("Bodies of %s:" % _system[1])
		_add_bodies(_system[0])
	return true


func choose(row: int) -> bool:
	var ask := _asks[row]
	if ask.is_empty():
		return true
	match ask[0]:
		"system":
			# One that the core refuses a jump to cannot be chosen.
			var plan: Variant = main.core.jump_plan(ask[1])
			if plan is not Dictionary:
				var why := str(plan)
				_open_again(why)
				return main.check_answer("Refused", why)
			_system = ask.slice(2)
			_open_again()
			_system = PackedStringArray()
		"back":
			_open_again()
		"jump":
			var cover: TakeOff = main.get_node("Features/TakeOff")
			var answer := main.core.jump_to(ask[1])
			# Not for an empty answer: that stops the game.
			if answer != "ok" and answer != "":
				_open_again(answer)
			# After the panel opened, which clears the line `Refused`.
			return cover.done(answer, "JUMPING")
	return true


## The panel hides before a choice, so it opens again on this page; with why the core refused, if it
## did, in its first rows.
func _open_again(why: String = "") -> void:
	_refusal = why
	main.panel.open()
	main.panel.tabs.current_tab = get_index()
	_refusal = ""


func _add_bodies(system: String) -> void:
	var bodies: Array[Dictionary] = main.core.system_bodies(system)
	for body: Dictionary in bodies:
		var id: String = body["id"]
		_add_jump("%s, %s" % [body["name"], body["kind"]], id, PackedStringArray(["jump", id]))


func _add_systems() -> void:
	var found: Variant = main.core.systems_near()
	if found is not Array:
		_add(str(found))
		return
	var systems: Array[Dictionary] = found
	for system: Dictionary in systems:
		var id: String = system["id"]
		var body: String = system["body"]
		var name_of: String = system["name"]
		_add_jump("%s, %.2f ly" % [name_of, system["distance"]], body, PackedStringArray(["system", body, id, name_of]))


## A row with what a jump to this body takes, or why the core refuses it; `ask` is what a choice of
## it asks.
func _add_jump(what: String, body: String, ask: PackedStringArray) -> void:
	var plan: Variant = main.core.jump_plan(body)
	if plan is not Dictionary:
		_add("%s: %s" % [what, plan], ask)
		return
	var time: int = plan["time"]
	_add("%s: %s, fuel %d" % [what, _clock(time), plan["fuel"]], ask)
