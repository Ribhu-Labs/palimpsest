## The acceptance test of B26 (#326): on the demo, by keys alone, a run of the client walks from the
## start to the ship, takes off, flies, jumps to the demo's moon, lands at a site, takes off, jumps
## back, lands at a settlement, changes a module on the page "Ship", saves, changes something and
## loads, and exits non-zero on any failure. It names no generated ID. What it relies on is listed in
## docs/adr/0015-godot-binding-and-headless-tests.md, D8. Once on main it changes only by the owner's
## decision (docs/verification.md).
##
## It plays as a person does, with the keys, and reads what came of it from the game that the scene
## has at that moment and from the page of the panel that it shows. It loads no script of the client
## but through the main scene.
extends SceneTree

const DEMO := "res://../settings/demo/setting.toml"
## The names that the demo's packs give: the planet of the start, its moon, the settlement that the
## player starts in, and two module kinds.
const PLANET := "Tannerow"
const MOON := "Pellerby"
## The name of the settlement starts so: the demo's second pack makes it "Gantry Nine Depot".
const SETTLEMENT := "Gantry Nine"
const OLD := "Engine"
const NEW := "Heavy engine"
## How far the ship rises before the jump, in metres.
const FLOWN := 100.0

var _failed := false
var _scene: Node
## The start of the player. All places of this session are seen from there.
var _home: PackedFloat64Array
## The actions whose keys are held.
var _held: Dictionary[String, bool] = {}


func _initialize() -> void:
	# This session writes over saves, so it does not start where somebody has some.
	if DirAccess.dir_exists_absolute("user://saves"):
		print("user://saves is there already. Run this session with scripts/godot-session.sh, which gives it a directory of its own.")
		quit(1)
		return
	var path: String = ProjectSettings.get_setting("application/run/main_scene")
	var main_scene: PackedScene = load(path)
	_scene = main_scene.instantiate()
	root.add_child(_scene)
	await physics_frame
	var game: Variant = Core.new_game(ProjectSettings.globalize_path(DEMO), 1)
	if _scene.get("core") is not Core or game is not Core:
		print("no game: the main scene has %s, and the demo setting gives %s" % [_scene.get("core"), game])
		quit(1)
		return
	var fresh: Core = game
	_check("on the demo: the body of the player", _core().player_body(), _core().player_body() == fresh.player_body())
	_home = _core().player_position()

	await _walk_to_the_ship()
	await _take_off("the take-off")
	await _fly()
	await _jump(MOON, "moon")
	await _land_at_the_first_site()
	await _take_off("the take-off from the moon")
	await _jump(PLANET, "planet")
	await _land_at_the_settlement()
	await _change_a_module()
	await _save_change_and_load()

	if _failed:
		quit(1)
		return
	print("SESSION-OK")
	quit(0)


## The player turns by the keys of looking until the ship is ahead, and walks until they are at it.
func _walk_to_the_ship() -> void:
	await _frames(30)
	_check("the start is not at the ship", _core().at_ship(), _is(_core().at_ship(), false))
	var camera := root.get_camera_3d()
	var frames := 0
	while not _is(_core().at_ship(), true) and frames < 1800:
		var to := _place_of_the_ship() - _player()
		var ahead := -camera.global_basis.z
		var angle := Vector2(ahead.x, ahead.z).angle_to(Vector2(to.x, to.z))
		_hold("look_right", angle > 0.05)
		_hold("look_left", angle < -0.05)
		_hold("move_forward", absf(angle) < 0.3)
		await physics_frame
		frames += 1
	for action: String in ["look_right", "look_left", "move_forward"]:
		_hold(action, false)
	await _frames(10)
	_check("the player walks from the start to the ship", _core().at_ship(), _is(_core().at_ship(), true))
	_check("the metres from the start to where the player then stands", _way(_home, _core().player_position()), _way(_home, _core().player_position()) > 10)


func _take_off(what: String) -> void:
	await _tap("take_off")
	await _the_game_goes_on()
	_check(what + ": aboard", _core().aboard(), _is(_core().aboard(), true))


func _fly() -> void:
	var before := _height()
	_hold("ascend", true)
	var frames := 0
	while _height() - before < FLOWN and frames < 1200:
		await physics_frame
		frames += 1
	_hold("ascend", false)
	await _frames(2)
	_check("the metres that the height of the ship changed by", _height() - before, _height() - before >= FLOWN)


## Chooses the body with this name on the page "Jump".
func _jump(name: String, kind: String) -> void:
	var from := _core().player_body()
	await _open("Jump")
	await _choose(func(row: String) -> bool: return row.begins_with(name + ","))
	await _wait_for("the jump to %s" % name, func() -> bool: return _core().player_body() != from)
	await _the_game_goes_on()
	var found: Array = []
	var bodies: Array[Dictionary] = _core().system_bodies("")
	for body: Dictionary in bodies:
		if body["id"] == _core().player_body():
			found = [body["name"], body["kind"]]
	_check("the jump to %s: the body of the player" % name, found, found == [name, kind])
	_check("the jump to %s: still aboard" % name, _core().aboard(), _is(_core().aboard(), true))


func _land_at_the_first_site() -> void:
	var sites: Variant = _core().landing_sites()
	_check("on the moon: there is a site to land at", sites, sites is Array and str(sites) != "[]")
	await _tap("land")
	await _tap("ui_accept")
	await _wait_for("the landing on the moon", func() -> bool: return _is(_core().aboard(), false))
	await _the_game_goes_on()
	var ship := _ship()
	_check("on the moon: the ship stands at a site", ship["site"], not _is(ship["site"], ""))
	_check("on the moon: the ship is on the body of the player", ship["body"], _is(ship["body"], _core().player_body()))


func _land_at_the_settlement() -> void:
	var sites: Array[Dictionary] = _core().landing_sites()
	var offered := sites.any(func(site: Dictionary) -> bool: return str(site["name"]).begins_with(SETTLEMENT))
	_check("back at the planet: %s is offered" % SETTLEMENT, sites.size(), offered)
	await _tap("land")
	await _choose(func(row: String) -> bool: return row.begins_with(SETTLEMENT))
	await _wait_for("the landing at " + SETTLEMENT, func() -> bool: return _is(_core().aboard(), false))
	await _the_game_goes_on()
	# Any site with such a name: the page lists them by distance, not in the order of the answer.
	var stands := ""
	for site: Dictionary in sites:
		if site["id"] == _ship()["site"]:
			stands = site["name"]
	_check("the ship stands at the settlement", stands, stands.begins_with(SETTLEMENT))


func _change_a_module() -> void:
	var before := _names()
	var money := _core().money()
	await _refit(OLD, NEW)
	var after := _names()
	var changed: Array[Array] = []
	for i: int in mini(before.size(), after.size()):
		if before[i] != after[i]:
			changed.append([before[i], after[i]])
	_check("the change of a module: as many modules as before", after, after.size() == before.size())
	_check("the change of a module: exactly one is another one", changed, changed == [[OLD, NEW]])
	_check("the change of a module: it was paid for", money - _core().money(), _core().money() < money)


func _save_change_and_load() -> void:
	var saved := _state()
	await _tap("save")
	await _frames(5)
	await _refit(NEW, OLD)
	_hold("move_back", true)
	await _frames(60)
	_hold("move_back", false)
	await _frames(5)
	var changed := _state()
	var place: PackedFloat64Array = saved["place"]
	var there: PackedFloat64Array = changed["place"]
	_check("after the save: the modules are others", changed["modules"], not _is(changed["modules"], saved["modules"]))
	_check("after the save: the money is other", changed["money"], not _is(changed["money"], saved["money"]))
	_check("after the save: the metres that the player went", _way(place, there), _way(place, there) > 1)

	await _tap("load")
	await _frames(10)
	var loaded := _state()
	for key: String in ["ship", "site", "body", "modules", "fuel", "money", "aboard", "player body"]:
		_check("after the load, as at the save: " + key, loaded[key], _is(loaded[key], saved[key]))
	for key: String in ["ship place", "place"]:
		var was: PackedFloat64Array = saved[key]
		var now: PackedFloat64Array = loaded[key]
		_check("after the load, as at the save: the metres off for the " + key, _way(was, now), _way(was, now) < 0.5)


## What a save has to bring back: the ship, its modules, the money and the player.
func _state() -> Dictionary[String, Variant]:
	var ship := _ship()
	return {
		"ship": ship["id"], "site": ship["site"], "body": ship["body"], "ship place": ship["position"],
		"modules": ship["modules"], "fuel": ship["fuel"], "money": _core().money(),
		"aboard": _core().aboard(), "player body": _core().player_body(), "place": _core().player_position(),
	}


## On the page "Ship": the bay with the module `old`, and there the module kind `new`. Closes the
## panel.
func _refit(old: String, new: String) -> void:
	await _open("Ship")
	await _choose(func(row: String) -> bool: return row.begins_with("Bay ") and row.ends_with(": " + old))
	await _choose(func(row: String) -> bool: return row.begins_with(new + ","))
	await _tap("ui_cancel")
	_check("the panel closes", _page(), _page() == null)


## Opens the panel and turns to the page with this title.
func _open(title: String) -> void:
	await _tap("panel")
	for i: int in 16:
		if _page() == null or _page().name == title:
			break
		await _tap("page_right")
	_check("the panel has the page " + title, _page(), _page() != null and _page().name == title)


## Moves the mark down to the first row that `wanted` takes, and chooses it.
func _choose(wanted: Callable) -> void:
	var list := _page()
	var rows := 0 if list == null else list.item_count
	for i: int in rows:
		var text := list.get_item_text(i)
		if wanted.call(text):
			for step: int in i:
				await _tap("ui_down")
			_check("the marked row", list.get_selected_items(), list.get_selected_items() == PackedInt32Array([i]))
			await _tap("ui_accept")
			return
	var texts := range(rows).map(func(i: int) -> String: return list.get_item_text(i))
	_check("the page has the row that the session looks for", texts, false)


## The list of the page that the panel shows, or `null` with the panel closed.
func _page() -> ItemList:
	for list: Node in _scene.find_children("*", "ItemList", true, false):
		var page: ItemList = list
		if page.is_visible_in_tree():
			return page
	return null


## A take-off, a landing or a jump may stop the steps for a while. This waits until they go on.
func _the_game_goes_on() -> void:
	var time := _core().time()
	await _wait_for("the game goes on", func() -> bool: return _core().time() > time)
	await _frames(5)


func _wait_for(what: String, done: Callable) -> void:
	var frames := 0
	while not done.call() and frames < 600:
		await physics_frame
		frames += 1
	var held: bool = done.call()
	# On a failure, what the scene says.
	_check(what, _scene.find_children("*", "Label", true, false).map(func(line: Label) -> String: return line.text), held)


## Holds the key of an action down, or lets go of it. A copy of the action's own key event, so that an
## action without its key does nothing here either.
func _hold(action: String, pressed: bool) -> void:
	if _held.get(action, false) == pressed:
		return
	_held[action] = pressed
	var found := false
	for event: InputEvent in InputMap.action_get_events(action):
		if event is InputEventKey:
			var key: InputEventKey = event.duplicate()
			key.pressed = pressed
			Input.parse_input_event(key)
			Input.flush_buffered_events()
			found = true
			break
	_check("the key of " + action, found, found)


func _tap(action: String) -> void:
	_hold(action, true)
	await _frames(4)
	_hold(action, false)
	await _frames(2)


func _frames(count: int) -> void:
	for i: int in count:
		await physics_frame


## The game that the scene has now. A load can put another one there.
func _core() -> Core:
	return _scene.get("core")


func _ship() -> Dictionary:
	return _core().ship()


## The names of the modules of the ship, in the order of the bays.
func _names() -> Array:
	var layout: Array = _ship()["layout"]
	return layout.map(func(module: Dictionary) -> String: return module["name"])


func _player() -> Vector3:
	return _core().player_place(_home)


func _place_of_the_ship() -> Vector3:
	var near: Array[Dictionary] = _core().nearby(200.0, _home)
	for entity: Dictionary in near:
		if entity["kind"] == "ship":
			return entity["place"]
	return Vector3.ZERO


## The height of the flown ship, by the core's readout.
func _height() -> float:
	var flight: Dictionary = _core().flight(_core().player_position())
	return flight.get("height", 0.0)


## How far two places of a body are apart, in metres.
func _way(from: PackedFloat64Array, to: PackedFloat64Array) -> float:
	return Vector3(to[0] - from[0], to[1] - from[1], to[2] - from[2]).length()


## Whether an answer is this one, and of this type: not a reason in place of a `bool`, say.
func _is(answer: Variant, want: Variant) -> bool:
	return typeof(answer) == typeof(want) and answer == want


func _check(what: String, got: Variant, holds: bool) -> void:
	if not holds:
		print("%s: got %s" % [what, got])
		_failed = true
