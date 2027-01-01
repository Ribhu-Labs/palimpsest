## Jumping from the client (ADR 0016, D15): the page "Jump" of the panel, by key and by pad, and the
## jumps. It plays in a setting with systems around the ship of the ship fixture, which has a jump
## drive there. It extends the session of take-off for the controls, the cover and the drawn frames.
## No narrator.toml is beside the setting, so that a key of consulting that breaks reaches no
## narrator (ADR 0016, M6).
extends "res://tests/session_take_off.gd"

const JUMP := "res://tests/fixtures/jump/setting.toml"


func _initialize() -> void:
	if DirAccess.dir_exists_absolute("user://saves"):
		print("user://saves is there, so this session does not run")
		quit(1)
		return
	var main_scene: PackedScene = load("res://main.tscn")
	_scene = main_scene.instantiate()
	_scene.setting = ProjectSettings.globalize_path(JUMP)
	_scene.save_file = "user://saves/jump.jsonl"
	root.add_child(_scene)
	if not _scene.is_node_ready():
		await _scene.ready
	await physics_frame
	_watch.drawn.connect(_see_the_drawn_frame)
	root.add_child(_watch)
	_expect("no narrator.toml is beside the setting", FileAccess.file_exists(ProjectSettings.globalize_path(JUMP).get_base_dir().path_join("narrator.toml")), false)
	for column: int in 2:
		await _see_the_page_on_foot(column)
	if _failed:
		quit(1)
		return
	print("SESSION-OK")
	quit(0)


## Off the ship the page has one line, and choosing it does nothing.
func _see_the_page_on_foot(column: int) -> void:
	var by := "%s, on foot" % _by(column)
	await _open_jump(column)
	_expect("%s: the rows" % by, _rows(), ["The player is not aboard the ship"] as Array[String])
	var time := _scene.core.time()
	await _tap(column, "choose")
	_expect("%s: choosing it, only the steps pass" % by, _scene.core.time() - time, TAP)
	_expect("%s: nothing is refused" % by, _readout("Refused"), "")
	_expect("%s: no cover" % by, _cover_shows(), false)


func _open_jump(column: int) -> void:
	await _tap(column, "panel")
	for i: int in _scene.panel.tabs.get_tab_count():
		if _page_title() == "Jump":
			break
		await _tap(column, "right")
	_expect("the page of the jumps", _page_title(), "Jump")
