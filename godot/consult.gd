## Asks the market near the player for news, and shows the last of it.
extends "res://main.gd".Feature

const Main := preload("res://main.gd")
const Market := preload("res://market.gd")

@onready var main: Main = owner


func act(_delta: float) -> bool:
	if Input.is_action_just_pressed("consult"):
		var market := first_id(main.core.markets_near(Market.MARKET_NEAR))
		if market != "" and not main.check_answer("Refused", main.core.consult(market)):
			return false
	return true


func show_lines() -> void:
	main.overlay.show_readout("News", _news(main.core.news()))


## The text is of the narrator, so it never stands alone (ADR 0011).
func _news(news: Dictionary) -> String:
	if news.is_empty():
		return ""
	if news["open"]:
		return "%s: no answer yet" % news["name"]
	return "%s, from the %s: %s" % [news["name"], news["source"], news["text"]]
