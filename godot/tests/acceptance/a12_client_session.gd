## The acceptance test of A12 in VISION.md: a headless run of the client loads the demo, walks, takes,
## drops, waits, saves and loads, and exits non-zero on any failure. Once on main it changes only by
## the owner's decision (docs/verification.md).
##
## It plays as a person does, with the keys, and reads what came of it from the game that the scene
## has at that moment. It loads no script of the client but through the main scene.
extends SceneTree

const DEMO := "res://../settings/demo/setting.toml"
## In time units. Far more than what the live steps pass while a key is held for a moment.
const MINUTE := 60 * Core.SECOND
## How far around the player the session looks for an item, in metres.
const NEAR := 50.0

var _failed := false
var _scene: Node
## A place near the start. All places of this session are seen from there.
var _home: PackedFloat64Array
## The item that the session drops.
var _item := ""


func _initialize() -> void:
	# This session writes over saves, so it does not start where somebody has some.
	if DirAccess.dir_exists_absolute("user://saves"):
		print("user://saves is there already. Run this session with scripts/godot-session.sh, which gives it a directory of its own.")
		quit(1)
		return
	await _open_the_client()
	var game: Variant = Core.new_game(ProjectSettings.globalize_path(DEMO), 1)
	if _scene.get("core") is not Core or game is not Core:
		print("no game: the main scene has %s, and the demo setting gives %s" % [_scene.get("core"), game])
		quit(1)
		return
	var fresh: Core = game
	_check("the body of the player", _core().player_body(), _core().player_body() == fresh.player_body())
	_home = _core().player_position()

	await _walk()
	await _take()
	await _drop()
	var before := _core().time()
	await _press("wait")
	_check("the time units that a wait took", _core().time() - before, _core().time() - before > MINUTE)
	await _save_and_load()

	if _failed:
		quit(1)
		return
	print("SESSION-OK")
	quit(0)


## Makes the main scene of the project, as when the player starts the client.
func _open_the_client() -> void:
	if _scene != null:
		_scene.free()
	var path: String = ProjectSettings.get_setting("application/run/main_scene")
	var main_scene: PackedScene = load(path)
	_scene = main_scene.instantiate()
	root.add_child(_scene)
	await physics_frame


func _walk() -> void:
	await _frames(30)
	_check("the metres that the player went with no key", _way_from(_home), _way_from(_home) < 0.1)
	await _press("move_forward", 60)
	var there := _core().player_position()
	var far := _way_from(_home)
	_check("the metres of a walk of a second", far, far > 1)
	await _frames(30)
	_check("the metres that the player went on after it", _way_from(there), _way_from(there) < 0.1)
	await _press("move_back", 60)
	_check("the metres from the start after a second back", _way_from(_home), _way_from(_home) < far - 1)


func _take() -> void:
	var before := _carried()
	var in_reach: Array[Dictionary] = _core().in_reach(_home)
	_check("the items in reach (the demo has to have an item within the core's reach of the start)", in_reach, not in_reach.is_empty())
	await _press("take")
	var taken := _without(_carried(), before)
	_check("the items that a take added", taken, taken.size() == 1 and _carried().size() == before.size() + 1)
	for id: String in taken:
		_check("the place of the item that is carried", _place_of(id), not _place_of(id).is_finite())


func _drop() -> void:
	await _press("move_forward", 45)
	var before := _carried()
	await _press("drop")
	var dropped := _without(before, _carried())
	_check("the items that a drop took away", dropped, dropped.size() == 1 and _carried().size() == before.size() - 1)
	if not dropped.is_empty():
		_item = dropped[0]
	var way := _place_of(_item).distance_to(_player())
	_check("the metres from the player to the item that they dropped", way, way < 0.5)


func _save_and_load() -> void:
	var first := _state()
	await _press("save")
	var files := _files("user://")

	# The second save goes in place of the first. The player carries the item now.
	await _press("take")
	_check("the items carried before the second save", _carried(), _carried().has(_item))
	await _press("move_forward", 60)
	await _press("wait")
	var second := _state()
	await _press("save")

	# The player quits, comes back and does something else.
	await _open_the_client()
	await _press("wait")
	await _press("move_back", 60)
	var time: int = second["time"]
	var player: Vector3 = second["player"]
	_check("the time units from the second save to the new game", _core().time() - time, absi(_core().time() - time) > MINUTE)
	_check("the metres from the second save to the new game", _player().distance_to(player), _player().distance_to(player) > 1)

	await _press("load")
	_compare("the second save", second)
	# As when a player puts back a copy of their files. No game in memory can stand in for that.
	_put_back(files)
	await _press("load")
	_compare("the first save, put back", first)

	var loaded_at := _core().player_position()
	await _press("move_forward", 60)
	_check("the metres of a walk after the load", _way_from(loaded_at), _way_from(loaded_at) > 1)


## What a save has to bring back, as far as A12 names it.
func _state() -> Dictionary[String, Variant]:
	return {
		"time": _core().time(), "body": _core().player_body(), "player": _player(),
		"carried": _carried(), "item": _place_of(_item),
	}


## The game is that of a save, and a moment older.
func _compare(what: String, saved: Dictionary[String, Variant]) -> void:
	var time: int = saved["time"]
	_check(what + ": the time units since then", _core().time() - time, absi(_core().time() - time) < MINUTE)
	var body: String = saved["body"]
	_check(what + ": the body", _core().player_body(), _core().player_body() == body)
	var player: Vector3 = saved["player"]
	_check(what + ": the metres from where the player was", _player().distance_to(player), _player().distance_to(player) < 0.5)
	var carried: Array[String] = saved["carried"]
	_check(what + ": the items carried", _carried(), _carried() == carried)
	var lay: Vector3 = saved["item"]
	var lies := _place_of(_item)
	# Both places are infinite if the player carries it. The difference of such two is no number.
	var in_hand := not lay.is_finite() and not lies.is_finite()
	_check(what + ": the place of the item, which was at %s" % lay, lies, in_hand or lies.distance_to(lay) < 0.5)


## Every file under a directory and below it, with its bytes, but for hidden ones.
func _files(directory: String) -> Dictionary[String, PackedByteArray]:
	var files: Dictionary[String, PackedByteArray] = {}
	for file: String in DirAccess.get_files_at(directory):
		files[directory.path_join(file)] = FileAccess.get_file_as_bytes(directory.path_join(file))
	for below: String in DirAccess.get_directories_at(directory):
		files.merge(_files(directory.path_join(below)))
	return files


## Makes the files of the player those of the copy again.
func _put_back(files: Dictionary[String, PackedByteArray]) -> void:
	var now := _files("user://")
	for path: String in now:
		if not files.has(path):
			DirAccess.remove_absolute(path)
	for path: String in files:
		if not now.has(path) or now[path] != files[path]:
			var file := FileAccess.open(path, FileAccess.WRITE)
			file.store_buffer(files[path])
			file.close()


## Holds the key of an action down for so many frames.
func _press(action: String, count: int = 10) -> void:
	_check("the key of " + action, _key(action), _key(action) != null)
	_send(_key(action), true)
	await _frames(count)
	_send(_key(action), false)


## A copy of the action's own key event, so that an action without its key does nothing here either.
func _key(action: String) -> InputEventKey:
	for event: InputEvent in InputMap.action_get_events(action):
		if event is InputEventKey:
			return event.duplicate()
	return null


func _send(key: InputEventKey, pressed: bool) -> void:
	if key != null:
		key.pressed = pressed
		Input.parse_input_event(key)
		Input.flush_buffered_events()


func _frames(count: int) -> void:
	for i: int in count:
		await physics_frame


## The game that the scene has now. A load can put another one there.
func _core() -> Core:
	return _scene.get("core")


func _player() -> Vector3:
	return _core().player_place(_home)


## How far the player is from a place, in metres.
func _way_from(place: PackedFloat64Array) -> float:
	var way: Vector3 = _core().player_place(place)
	return way.length()


## Where an entity near the player is, or an infinite place if it is not there.
func _place_of(id: String) -> Vector3:
	var near: Array[Dictionary] = _core().nearby(NEAR, _home)
	for entity: Dictionary in near:
		if entity["id"] == id:
			return entity["place"]
	return Vector3.INF


func _carried() -> Array[String]:
	var items: Array[Dictionary] = _core().carried()
	var ids: Array[String] = []
	for item: Dictionary in items:
		ids.append(item["id"])
	return ids


## What the first list has and the second has not.
func _without(ids: Array[String], others: Array[String]) -> Array[String]:
	return ids.filter(func(id: String) -> bool: return not others.has(id))


func _check(what: String, got: Variant, holds: bool) -> void:
	if not holds:
		print("%s: got %s" % [what, got])
		_failed = true
