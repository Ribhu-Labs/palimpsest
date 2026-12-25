## Makes a text of a byte that is no UTF-8, and then ends like a session that passed. Godot logs that
## without `ERROR:`. The runner must not pass it (scripts/test-godot-session.sh).
extends SceneTree


func _initialize() -> void:
	var _text := PackedByteArray([0xFF]).get_string_from_utf8()
	print("SESSION-OK")
	quit(0)
