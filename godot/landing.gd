## The page of the panel that lands the ship (ADR 0016, D13): the sites that the core offers, the
## nearest first. `take_off.gd` has it in the panel while the player is aboard.
extends "res://panel.gd".Page

const Main := preload("res://main.gd")
const TakeOff := preload("res://take_off.gd")

var main: Main
var ship_action: TakeOff
## In the order of the rows, in the form of `Core.landing_sites`.
var _sites: Array[Dictionary] = []


func fill() -> bool:
	clear()
	_sites = []
	var sites: Variant = main.core.landing_sites()
	if sites is not Array:
		main._show_reason("Refused", sites)
		return false
	_sites = sites
	_sites.sort_custom(func(a: Dictionary, b: Dictionary) -> bool: return a["distance"] < b["distance"])
	for site: Dictionary in _sites:
		add_item(_title(site))
	if _sites.is_empty():
		add_item("No site to land at")
	return true


func choose(row: int) -> bool:
	if _sites.is_empty():
		return true
	var site: String = _sites[row]["id"]
	return ship_action.done(main.core.land(site), "LANDING")


## The name that a pack gives the site, or else its kind and the last part of its ID: the whole ID of
## a generated site is too long for a row.
func _title(site: Dictionary) -> String:
	var id: String = site["id"]
	var name_given: String = site["name"]
	var kind: String = site["kind"]
	return name_given if name_given != id else "%s %s" % [kind.trim_prefix("site/"), id.get_file()]
