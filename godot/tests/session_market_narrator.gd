## Reads the market and asks it for news in the main scene, with the key of the client. It plays in
## settings of its own, with copies of the demo's packs. They have no `narrator.toml`, or a broken one.
## It consults only in a game that it made itself, which has no provider but the recorded fake. Which
## provider a game gets without that file, or beside a broken one, is held not here but by the tests at
## the end of `crates/godot/src/lib.rs`.
extends SceneTree

const Main := preload("res://main.gd")

const PLANET := "auth:/corrowan/dassery/tannerow"
const MARKET := "auth:/corrowan/dassery/tannerow/r2-1100-960/site-0/market"
## A part that never answers, and then a valid answer.
const TRANSCRIPT := "res://tests/fixtures/market-news.json"
const NARRATORS_TEXT := "A survey crew is packing for the far ridge, and it buys rations by the crate."
const SETTING := "user://market/setting.toml"
const BROKEN := "user://broken/setting.toml"
const NAMED := "user://named/setting.toml"
## The time units of a live step, and of a game hour.
const STEP := 24
const HOUR := 3600 * 60

var _failed := false
var _scene: Main
var _core: Core


func _initialize() -> void:
	_write_setting(SETTING)
	_write_setting(BROKEN)
	_write(BROKEN.get_base_dir().path_join("narrator.toml"), "endpoint = 5\n")
	await _start(SETTING)
	_expect("no line of the narrator without a file", _readout("Narrator"), "")
	await _read_the_market()
	await _ask_without_a_provider()
	await _ask_the_fake()
	await _go_away()
	await _load_beside_a_broken_file()
	await _start_beside_a_broken_file()
	await _show_a_name_with_a_placeholder()
	await _show_a_broken_file("a wrong address", 'endpoint = "my-server:8000"')
	await _show_a_broken_file("a long name", "a-name-that-nobody-knows-".repeat(40) + " = 1")
	await _show_a_refused_piece()
	await _make_the_window_larger()
	if _failed:
		quit(1)
		return
	print("SESSION-OK")
	quit(0)


func _start(setting: String) -> void:
	if _scene != null:
		_scene.free()
	var path: String = ProjectSettings.get_setting("application/run/main_scene")
	var main_scene: PackedScene = load(path)
	_scene = main_scene.instantiate()
	_scene.setting = setting
	_scene.save_file = setting.get_base_dir().path_join("save.jsonl")
	root.add_child(_scene)
	# From here on the session is always where a physics frame begins, before the scene's part.
	await physics_frame
	_core = _scene.core
	_expect("a game by the first physics frame", _core != null, true)


## The numbers are those of the record, and of the first tick in ADR 0010.
func _read_the_market() -> void:
	_look_at_the_market("at the start", "4000", "1500")
	_expect("no news before a consult", _readout("News"), "")
	await _hold("wait", 2, HOUR)
	_look_at_the_market("an hour later", "3997", "1501")


func _look_at_the_market(when: String, stock: String, price: String) -> void:
	_scene._process(0)
	var markets: Array[Dictionary] = _core.markets_near(60.0)
	_expect(when + ": the markets near", markets.size(), 1)
	var market: Dictionary = markets[0] if markets.size() == 1 else {}
	_expect(when + ": the market near", market.get("id"), MARKET)
	_expect(when + ": the values of the core", [str(market.get("stock")), str(market.get("price"))], [stock, price])
	var line := _readout("Market")
	for part: String in ["near", "Gantry Nine Depot", "ration-pack", stock, price]:
		_expect(when + ": the line of the market has " + part, line.contains(part), true)


## The fallback answers at once.
func _ask_without_a_provider() -> void:
	_scene.start(Core.new_game(ProjectSettings.globalize_path(SETTING), Main.SEED))
	_core = _scene.core
	await _hold("consult", 2)
	_look_at_the_news("with no provider", "fallback", "The board ")
	_expect("nothing is refused", _readout("Refused"), "")


func _ask_the_fake() -> void:
	var wrong := _core.set_recorded_narrator("no-such-file.json")
	_expect("no fake without its file", wrong != "ok" and wrong != "", true)
	_expect("the answer to a fake", _core.set_recorded_narrator(ProjectSettings.globalize_path(TRANSCRIPT)), "ok")
	await _hold("consult", 2)
	var news := _core.news()
	_expect("a consult is open", news.get("open"), true)
	_expect("no text while it is open", news.get("text"), "")
	var line := _readout("News")
	_expect("the line of an open consult names the market", line.contains("Gantry Nine Depot"), true)
	_expect("the line of an open consult has no old text", line.contains("The board"), false)

	# The game goes on: a step for each frame, and a walk.
	var place := _core.player_position()
	var frames := Engine.get_physics_frames()
	await _hold("move_forward", 60)
	frames = Engine.get_physics_frames() - frames
	print("frames with an open consult: %d" % frames)
	_expect("frames were stepped", frames, 60)
	_expect("the player walked meanwhile", _core.player_position() != place, true)
	_expect("the consult is still open", _core.news().get("open"), true)
	await _hold("consult", 2)
	_expect("a second consult is refused", _readout("Refused").contains("already waits"), true)

	# The narrator is late: after ten game minutes the fallback answers.
	await _steps(1500)
	_look_at_the_news("with a narrator that is late", "fallback", "The board ")
	await _hold("consult", 3)
	_look_at_the_news("with the fake", "narrator", NARRATORS_TEXT)
	_expect("the reason goes with a consult that is done", _readout("Refused"), "")


## The client asks where it shows a market, and the core decides.
func _go_away() -> void:
	var news := _readout("News")
	var facts := _core.time()
	var here := _core.player_position()
	_expect("a teleport", _core.teleport(PLANET, PackedFloat64Array([here[0], here[1], here[2] + 90])), "ok")
	await _steps(1)
	_scene._process(0)
	_expect("no line of a market that is not near", _readout("Market"), "")
	_expect("the time of a step", _core.time(), facts + STEP)
	_expect("the core refuses a consult from there", _core.consult(MARKET).contains("not at the site"), true)
	await _hold("consult", 2)
	_expect("the key asks nothing without a market", _readout("News"), news)
	_expect("and nothing is refused", _readout("Refused"), "")
	_expect("a teleport back", _core.teleport(PLANET, here), "ok")
	await _steps(1)


## The file is read again after a load, and the news are those of the save.
func _load_beside_a_broken_file() -> void:
	var news := _readout("News")
	await _hold("save", 2)
	var file := SETTING.get_base_dir().path_join("narrator.toml")
	_write(file, "endpoint = 5\n")
	await _press_load()
	_expect("the line after a load", _readout("Narrator").contains("narrator.toml: line 1: endpoint"), true)
	_expect("the news after a load", _readout("News"), news)
	DirAccess.remove_absolute(file)
	await _press_load()
	_expect("the line goes with the file", _readout("Narrator"), "")


func _press_load() -> void:
	var core := _scene.core
	_press("load")
	await physics_frame
	await physics_frame
	_press("load", false)
	_expect("the game is a new one", _scene.core != core, true)
	_core = _scene.core
	_scene._process(0)


func _start_beside_a_broken_file() -> void:
	await _start(BROKEN)
	_expect("the line of a broken file", _readout("Narrator").contains("narrator.toml: line 1: endpoint"), true)
	await _steps(5)
	_expect("the line stays", _readout("Narrator") != "", true)


## A name is text of a pack, and what stands in braces in it is no value to fill in.
func _show_a_name_with_a_placeholder() -> void:
	_write_setting(NAMED)
	_write(NAMED.get_base_dir().path_join("demo-addon/records/changes.toml"), '[[site]]\nid = "%s"\nname = "Gantry {price} Depot"\n' % MARKET.get_base_dir())
	await _start(NAMED)
	_scene._process(0)
	_expect("the line of a market whose name has {price}", _readout("Market"), "near, at Gantry {price} Depot: ration-pack, stock 4000, price 1500")


## `mistake` is what the second line of the file has.
func _show_a_broken_file(when: String, mistake: String) -> void:
	_write(BROKEN.get_base_dir().path_join("narrator.toml"), "# A narrator.\n%s\n" % mistake)
	await _start(BROKEN)
	await _show_all_lines(when, "Narrator", "narrator.toml: line 2")


## With names as long as the line can have them (`pieces.gd`).
func _show_a_refused_piece() -> void:
	await _start(SETTING)
	var file := "pieces/item/%s.glb" % "long-name".repeat(8).left(64)
	var start := "directory-".repeat(4) + "/" + file
	_scene.overlay.show_readout("Pieces", "%s: `%s` is a link" % [start, file])
	await _show_all_lines("a refused piece", "Pieces", start)


## The lines of a game with one file that has a mistake, whose line starts with `start`. They have the
## longest text that the news can have, as many items as a settlement has places for, and lines that a
## game rarely has together.
func _show_all_lines(when: String, caption_of_the_file: String, start: String) -> void:
	_scene.set_process(false)
	_scene.set_physics_process(false)
	var items := PackedStringArray()
	items.resize(108)
	items.fill("cable-spool")
	var texts: Dictionary[String, String] = {
		"Carried": "108: " + ", ".join(items),
		"News": "Gantry Nine Depot, from the narrator: " + "seven a".repeat(40),
		"Refused": "the player already waits for news at " + MARKET,
		"Saved": "0 d 01:00:00", "Loaded": "differences between this save and this world: 12",
		"Anomaly": "The Far Margin",
	}
	for caption: String in texts:
		_scene.overlay.show_readout(caption, texts[caption])
	for caption: String in ["Time", "Body", "Gravity", "Position", "Carried", "In reach", "Market", "News", "Anomaly", "Refused", "Saved", "Loaded", caption_of_the_file]:
		_expect("%s: a line for %s" % [when, caption], _readout(caption) != "", true)
	for i: int in 3:
		await process_frame
	# The window of a headless Godot is 64 by 64, so this takes the one that the player gets.
	var width: int = ProjectSettings.get_setting("display/window/size/viewport_width")
	var height: int = ProjectSettings.get_setting("display/window/size/viewport_height")
	var overlay := _scene.overlay.get_global_rect()
	print("%s: the overlay with these lines: %s" % [when, overlay])
	_expect(when + ": the overlay is in the window with these lines", Rect2(0, 0, width, height).encloses(overlay), true)
	_look_at_a_bounded_line(when, "Carried", 1, "108")
	_look_at_a_bounded_line(when, caption_of_the_file, 3, start)


## The way out that the guide gives when the last lines are below the window.
func _make_the_window_larger() -> void:
	_scene.overlay.show_readout("Refused", "a long reason ".repeat(40))
	for height: int in [648, 1000]:
		root.size = Vector2i(1152, height)
		for i: int in 3:
			await process_frame
		var window := root.get_visible_rect()
		var overlay := _scene.overlay.get_global_rect()
		print("a window of %s: the overlay %s" % [window, overlay])
		_expect("a window %d high has all lines" % height, window.encloses(overlay), height == 1000)


## An overlay that fits proves nothing if a line is cut to no height.
func _look_at_a_bounded_line(when: String, caption: String, rows: int, start: String) -> void:
	var line: Label = _scene.overlay.readouts[caption]
	print("%s: %s has %d of %d rows in %s" % [when, caption, line.get_visible_line_count(), line.get_line_count(), line.size])
	_expect("%s: %s starts with %s" % [when, caption, start], _readout(caption).begins_with(start + ": "), true)
	_expect("%s: the rows of %s" % [when, caption], line.get_visible_line_count(), rows)
	_expect("%s: %s has the height of its rows" % [when, caption], line.size.y >= rows * line.get_line_height(), true)
	var last := line.get_character_bounds(line.text.find(start) + start.length() - 1)
	_expect("%s: the start of %s is in what is drawn" % [when, caption], last.has_area() and Rect2(Vector2.ZERO, line.size).encloses(last), true)


func _look_at_the_news(when: String, source: String, text: String) -> void:
	_scene._process(0)
	var news := _core.news()
	_expect(when + ": the consult is over", news.get("open"), false)
	_expect(when + ": the market", news.get("market"), MARKET)
	_expect(when + ": the source", news.get("source"), source)
	_expect(when + ": the text", str(news.get("text")).begins_with(text), true)
	var line := _readout("News")
	for part: String in ["Gantry Nine Depot", source, str(news.get("text"))]:
		_expect(when + ": the line of the news has " + part, line.contains(part), true)


## Writes a setting with copies of the demo's packs beside it: a setting names its packs by a path from
## its own file.
func _write_setting(path: String) -> void:
	for pack: String in ["demo", "demo-addon"]:
		_copy(ProjectSettings.globalize_path("res://../packs").path_join(pack), path.get_base_dir().path_join(pack))
	_write(path, 'id = "demo"\npacks = ["demo", "demo-addon"]\n')


func _copy(from: String, to: String) -> void:
	DirAccess.make_dir_recursive_absolute(to)
	for file: String in DirAccess.get_files_at(from):
		DirAccess.copy_absolute(from.path_join(file), to.path_join(file))
	for directory: String in DirAccess.get_directories_at(from):
		_copy(from.path_join(directory), to.path_join(directory))


func _write(path: String, text: String) -> void:
	var file := FileAccess.open(path, FileAccess.WRITE)
	file.store_string(text)
	file.close()


## Lets the scene take so many steps, one on each physics frame. `waited` is the time that passes
## besides.
func _steps(count: int, waited: int = 0) -> void:
	var before := _core.time()
	for i: int in count:
		await physics_frame
	_expect("the units that pass in %d steps" % count, _core.time() - before, count * STEP + waited)
	_scene._process(0)


## Holds the key of an action down for so many steps. What a press does once, it does in the second of
## them, because the session presses where a physics frame has begun.
func _hold(action: String, count: int, waited: int = 0) -> void:
	_press(action)
	await _steps(count, waited)
	_press(action, false)


func _press(action: String, pressed: bool = true) -> void:
	var keys: Dictionary[String, Key] = {
		"move_forward": KEY_W, "wait": KEY_T, "consult": KEY_N, "save": KEY_F5, "load": KEY_F9,
	}
	var event := InputEventKey.new()
	event.physical_keycode = keys[action]
	event.pressed = pressed
	Input.parse_input_event(event)
	Input.flush_buffered_events()


## The text of a line without its caption, or none if the line is not there.
func _readout(caption: String) -> String:
	var line: Label = _scene.overlay.readouts.get(caption)
	return line.text.substr(10) if line != null and line.is_visible_in_tree() else ""


func _expect(what: String, got: Variant, want: Variant) -> void:
	if typeof(got) != typeof(want) or got != want:
		print("%s: got %s, not %s" % [what, got, want])
		_failed = true
