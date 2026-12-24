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
## The item that the session takes, and where it lay before.
var _item := ""
var _taken_from := Vector3.INF


func _initialize() -> void:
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
	var near: Array[Dictionary] = _core().in_reach(_home)
	var in_reach := _ids(near)
	_check("the items in reach (the demo has to have an item within the core's reach of the start)", in_reach, not in_reach.is_empty())
	var places: Dictionary[String, Vector3] = {}
	for id: String in in_reach:
		places[id] = _place_of(id)
	await _press("take")
	var taken := _without(_carried(), before)
	_check("the items that a take added", taken, taken.size() == 1 and _carried().size() == before.size() + 1)
	if taken.is_empty():
		return
	_item = taken[0]
	_taken_from = places.get(_item, Vector3.INF)
	_check("the items that were in reach before the take of " + _item, in_reach, in_reach.has(_item))
	_check("the place of the item that is carried", _place_of(_item), not _place_of(_item).is_finite())


func _drop() -> void:
	await _press("move_forward", 45)
	var before := _carried()
	await _press("drop")
	var dropped := _without(before, _carried())
	_check("the items that a drop took away", dropped, dropped == [_item] and _carried().size() == before.size() - 1)
	var way := _place_of(_item).distance_to(_player())
	_check("the metres from the player to the item that they dropped", way, way < 0.5)
	way = _place_of(_item).distance_to(_taken_from)
	_check("the metres from where the item was taken to where it lies", way, way > 1)


func _save_and_load() -> void:
	var time := _core().time()
	var body := _core().player_body()
	var player := _player()
	var carried := _carried()
	var lies_at := _place_of(_item)
	await _press("save")

	# The player quits, comes back and does something else.
	await _open_the_client()
	await _press("wait")
	await _press("wait")
	await _press("move_back", 60)
	_check("the time units from the save to the new game", _core().time() - time, absi(_core().time() - time) > MINUTE)
	_check("the metres from the save to the new game", _player().distance_to(player), _player().distance_to(player) > 1)

	await _press("load")
	_check("the time units from the save to the load", _core().time() - time, absi(_core().time() - time) < MINUTE)
	_check("the body after the load", _core().player_body(), _core().player_body() == body)
	_check("the metres from the save to the load", _player().distance_to(player), _player().distance_to(player) < 0.5)
	_check("the items carried after the load", _carried(), _carried() == carried)
	var way := _place_of(_item).distance_to(lies_at)
	_check("the metres from where the item lay to where it lies after the load", way, way < 0.5)

	var loaded_at := _core().player_position()
	await _press("move_forward", 60)
	_check("the metres of a walk after the load", _way_from(loaded_at), _way_from(loaded_at) > 1)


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
	return _ids(items)


func _ids(items: Array[Dictionary]) -> Array[String]:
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
