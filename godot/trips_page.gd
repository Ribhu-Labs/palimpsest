## The page of the panel for the transport network (ADR 0016, D14): the money of the player.
extends "res://panel.gd".Page

const Main := preload("res://main.gd")

@onready var main: Main = owner


func fill() -> bool:
	clear()
	add_item("Money: %d" % main.core.money())
	add_item("No stop of a line is here")
	return true
