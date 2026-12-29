## The market that is near the player.
extends "res://main.gd".Feature

const Main := preload("res://main.gd")

## How near the centre of a site is whose market is shown, in metres. It is no rule: the core decides
## whether a consult can be there.
const MARKET_NEAR := 60.0

@onready var main: Main = owner


## Shows no reason: where there is no answer, the line `Near` says why.
func show_lines() -> void:
	main.overlay.show_readout("Market", _market(main.core.markets_near(MARKET_NEAR)))


## The first market that `Core.markets_near` gave.
func _market(markets: Variant) -> String:
	if markets is Array:
		for market: Dictionary in markets:
			return "near, at %s: %s, stock %d, price %d" % [market["name"], market["good"], market["stock"], market["price"]]
	return ""
