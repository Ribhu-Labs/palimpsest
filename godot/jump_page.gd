## The page of the panel for the jumps of the ship (ADR 0016, D15). The rows, their cut and the
## panel that opens again are those of the page of the trips.
extends "res://trips_page.gd"


func fill() -> bool:
	clear()
	_asks = []
	var aboard: Variant = main.core.aboard()
	if aboard is not bool or not aboard:
		_add("The player is not aboard the ship")
	return true


func choose(_row: int) -> bool:
	return true
