## The anomaly within reach of the player.
extends "res://main.gd".Feature

const Main := preload("res://main.gd")

@onready var main: Main = owner


func act(_delta: float) -> bool:
	if Input.is_action_just_pressed("use_anomaly"):
		if not main.check_answer("Refused", main.core.use_anomaly()):
			return false
		main._move_origin()
	return true


## Shows no reason: where there is no answer, the line `Near` says why.
func show_lines() -> void:
	var anomalies := PackedStringArray()
	var in_reach: Variant = main.core.anomalies_in_reach()
	if in_reach is PackedStringArray:
		anomalies = in_reach
	main.overlay.show_readout("Anomaly", ", ".join(anomalies))
