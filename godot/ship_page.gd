## The page of the panel for the modules of the ship (ADR 0016, D16). It extends the page of the
## trips, for its rows, their cut and the reason of a refusal. It lists the numbers of the ship and its
## bays. Choosing a bay opens it again with each module kind for that bay: what a refit would give by
## the core's plan, or its reason. Choosing one refits. It computes none of the numbers.
extends "res://trips_page.gd"

## The bay whose module kinds the panel that is opening lists, or -1 for the list of the bays.
var _bay := -1


func fill() -> bool:
	clear()
	_asks = []
	var ship: Dictionary = main.core.ship()
	if ship.is_empty():
		_add("There is no ship")
		return true
	var modules: Array = ship["layout"]
	if _refusal != "":
		_add(_refusal)
	if _bay >= 0:
		_add("< Back", PackedStringArray(["back"]))
	_add("Money: %d" % main.core.money())
	for line: String in _numbers(ship):
		_add(line.left(1).to_upper() + line.substr(1))
	if _bay < 0:
		for bay: int in modules.size():
			var module: String = modules[bay]["name"]
			_add_bay(bay, module)
		# Only the first empty bay takes a module.
		if modules.size() < ship["bays"]:
			_add_bay(modules.size(), "empty")
		return true
	var filled := _bay < modules.size()
	_add("Bay %d: %s" % [_bay + 1, modules[_bay]["name"] if filled else "empty"])
	for kind: Dictionary in main.core.module_kinds():
		var id: String = kind["id"]
		_add_refit("%s, price %d" % [kind["name"], kind["price"]], id)
	if filled:
		_add_refit("Take it out", "")
	return true


func choose(row: int) -> bool:
	var ask := _asks[row]
	if ask.is_empty():
		return true
	match ask[0]:
		"bay":
			_open_again(ask[1].to_int())
		"back":
			_open_again(-1)
		"refit":
			var bay := ask[1].to_int()
			var answer := main.core.refit(bay, ask[2])
			if answer == "ok":
				_open_again(-1)
				# The mark is on the changed bay, which has what moved into it. If that bay is listed no
				# more, as with no record of the ship, it stays on the first row.
				main.panel.move(_asks.find(PackedStringArray(["bay", ask[1]])))
			else:
				_open_again(bay, answer)
			# After the panel opened, which clears the line `Refused`.
			return main.check_answer("Refused", answer)
	return true


## The panel hides before a choice, so it opens again on this page, on the list of a bay or of the
## bays; with why the core refused, if it did, in its first rows.
func _open_again(bay: int, why: String = "") -> void:
	_bay = bay
	_refusal = why
	main.panel.open()
	main.panel.tabs.current_tab = get_index()
	_bay = -1
	_refusal = ""


func _add_bay(bay: int, module: String) -> void:
	_add("Bay %d: %s" % [bay + 1, module], PackedStringArray(["bay", str(bay)]))


## What a refit of the listed bay with this module kind, or none, would give, or why the core refuses
## it. Each of its rows chooses it.
func _add_refit(title: String, module: String) -> void:
	var ask := PackedStringArray(["refit", str(_bay), module])
	var plan: Variant = main.core.refit_plan(_bay, module)
	if plan is not Dictionary:
		_add("%s: %s" % [title, plan], ask)
		return
	var after: Dictionary = plan
	_add(title, ask)
	_add("  pay %d, get %d, money %d" % [after["paid"], after["returned"], after["balance"]], ask)
	for line: String in _numbers(after):
		_add("  " + line, ask)
	if not after["can_take_off"]:
		_add("  WARNING: could not take off here", ask)


## The numbers of the ship, or of what a refit would make of it.
func _numbers(of: Dictionary) -> PackedStringArray:
	var jumps := "%.1f ly" % of["jump_range"] if of.has("jump_range") else "none"
	return PackedStringArray(["mass %.0f kg, thrust %.0f N" % [of["mass"], of["thrust"]], "fuel capacity %d, range %s" % [of["fuel_capacity"], jumps]])
