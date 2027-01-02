## Fighting on the ground (docs/adr/0016-client-rendering-and-floating-origin.md, D17): the attack
## and the throw by key and by pad, the mark of the aim, and what the client shows of an outcome. It
## plays in a setting with a grazer, a pack hunter and three weapons, and for a resident and a
## generated species in two other settings, and compares the scene with what the core says. It
## teleports the player to the animals, and turns the view by the scene's `heading` and `pitch`. For
## whoever writes the frames it prints the numbers of those that show a grazer's flight and a fight
## with a hunter.
extends "res://tests/client_session.gd"

const Combat := preload("res://combat.gd")
const Flight := preload("res://flight.gd")
const Palette := preload("res://palette.gd")
const Wildlife := preload("res://wildlife.gd")


## No narrator.toml is beside it: a key that breaks then reaches no narrator (ADR 0016, M6).
const SETTING := "res://tests/fixtures/fight/setting.toml"
## The demo, with its residents, and a planet whose species are generated.
const DEMO := "res://tests/fixtures/setting.toml"
const GENERATED := "res://tests/fixtures/wildlife/generated/setting.toml"
const KEYS: Dictionary[String, Key] = {
	"take": KEY_E, "item_previous": KEY_Z, "item_next": KEY_X, "attack": KEY_F, "aim": KEY_R,
	"throw": KEY_G, "drop": KEY_Q, "panel": KEY_M, "save": KEY_F5, "load": KEY_F9, "wait": KEY_T,
}
const PAD: Dictionary[String, JoyButton] = {
	"item_previous": JOY_BUTTON_DPAD_LEFT, "item_next": JOY_BUTTON_DPAD_RIGHT, "drop": JOY_BUTTON_B,
}
const TRIGGERS: Dictionary[String, JoyAxis] = {"attack": JOY_AXIS_TRIGGER_RIGHT, "aim": JOY_AXIS_TRIGGER_LEFT}
## Half the height of each species of the fight setting, which is where the ball that a blow hits is.
const MIDDLE: Dictionary[String, float] = {"browser": 0.6, "stalker": 1.0}
## How often a session presses for one kill, at most.
const PRESSES := 20

var _pad := false
## Where the player starts, at the camp, in the coordinates of the body.
var _camp: PackedFloat64Array
## The animal that the view follows, or none.
var _watched := ""


func _initialize() -> void:
	await _start()
	await _hit_with_nothing_in_hand()
	await _take_the_things()
	await _strike_with_what_is_no_weapon()
	await _kill_at_range_by_keys()
	await _kill_close_up_by_pad()
	await _strike_far_from_the_middle()
	await _keep_a_bounded_number()
	await _aim_with_the_mark()
	await _throw_while_aiming()
	await _drop_without_aiming()
	await _fight_a_hunter()
	await _die()
	await _hit_a_resident()
	await _load_and_clear()
	await _limit_the_flash()
	await _two_bites_close_together()
	await _hit_a_generated_species()
	if _failed:
		quit(1)
		return
	print("SESSION-OK")
	quit(0)


func _start() -> void:
	var path: String = ProjectSettings.get_setting("application/run/main_scene")
	var main_scene: PackedScene = load(path)
	_scene = main_scene.instantiate()
	_scene.setting = SETTING
	_scene.save_file = "user://combat/save.jsonl"
	root.add_child(_scene)
	# From here on the session is always where a physics frame begins, before the scene's part.
	await physics_frame
	_camp = _scene.core.player_position()
	_expect("no narrator.toml is beside the setting", FileAccess.file_exists(ProjectSettings.globalize_path(SETTING).get_base_dir().path_join("narrator.toml")), false)


## An attack with nothing in hand is unarmed, and the line names what it hit.
func _hit_with_nothing_in_hand() -> void:
	var id := _nearest("browser")
	_go_to(id, Vector3(1.2, 0, 0))
	_expect("no line before a fight", _line(), "")
	_aim_at(id)
	_expect("no colour before a fight", _coloured(id), 0)
	# The drawn frames are the session's own, so that it can count them.
	_scene.set_process(false)
	await _tap("attack")
	_expect("an unarmed blow", _line(), "HIT      quadruped")
	_expect("no reason is shown for it", _readout("Refused"), "")
	await _see_the_colour(id)
	_scene.set_process(true)


## How many parts of the node of an animal or a resident have the colour of an outcome, and -1 where
## it has no node.
func _coloured(id: String) -> int:
	var wildlife: Wildlife = _scene.get_node("Wildlife")
	var node: Node3D = wildlife.nodes.get(id, _scene.nodes.get(id))
	if node == null:
		return -1
	var count := 0
	for mesh: MeshInstance3D in node.find_children("*", "MeshInstance3D", true, false):
		var material: StandardMaterial3D = mesh.material_overlay
		if material != null and material.albedo_color == Palette.WARM_WHITE:
			count += 1
	return count


func _is_white(entity: Dictionary) -> bool:
	var id: String = entity["id"]
	return _coloured(id) > 0


## The whole of whom an outcome names is white for `FLASH` live steps from the frame that `_tap` drew
## last, and then has its own colour again.
func _see_the_colour(id: String) -> void:
	var wildlife: Wildlife = _scene.get_node("Wildlife")
	var parts := wildlife.nodes[id].find_children("*", "MeshInstance3D", true, false).size()
	_expect("an animal has more than one part", parts > 1, true)
	_expect("all of the animal is white", _coloured(id), parts)
	for step: int in Combat.FLASH - 1:
		await _draw_after(1)
		_expect("and stays so", _coloured(id), parts)
	await _draw_after(1)
	_expect("after that it has its own colour", _coloured(id), 0)
	# Then the node is left alone: a drawn frame does not go through its parts.
	var part: MeshInstance3D = wildlife.nodes[id].find_children("*", "MeshInstance3D", true, false)[0]
	part.material_overlay = StandardMaterial3D.new()
	_scene._process(0)
	_expect("and is left alone", part.material_overlay != null, true)
	part.material_overlay = null


## The camp has three weapons and a stone, all in reach of the start.
func _take_the_things() -> void:
	_expect("back to the camp", _scene.core.teleport(_scene.core.player_body(), _camp), "ok")
	_scene._process(0)
	for i: int in 4:
		await _tap("take")
	_expect("the player carries all four", _carried().size(), 4)
	await _tap("save")


## With something in hand that is no weapon the core refuses, and no unarmed blow is made of it.
func _strike_with_what_is_no_weapon() -> void:
	await _take_in_hand("stone")
	var id := _nearest("browser")
	_go_to(id, Vector3(1.2, 0, 0))
	_scene._process(0)
	var before := _line()
	_aim_at(id)
	await _tap("attack")
	_expect("the core's reason", _readout("Refused").ends_with("/stone is no weapon"), true)
	_expect("no blow is made", [_line(), _coloured(id)], [before, 0])


## A1: a ranged weapon in hand, the aim at a grazer, and key presses until it is dead. It flees from
## so near, and the aim follows it.
func _kill_at_range_by_keys() -> void:
	await _take_in_hand("bow")
	var id := _nearest("browser")
	_go_to(id, Vector3(-20, 0, 0))
	_scene._process(0)
	_expect("the grazer has a node", _coloured(id), 0)
	_aim_at(id)
	await _tap("attack")
	_expect("one arrow wounds it", _line(), "HIT      quadruped")
	_expect("no reason stays", _readout("Refused"), "")
	await _attack_until_dead(id)
	_expect("the line names the kill", _line(), "KILLED   quadruped")
	_expect("the animal has no node any more", _coloured(id), -1)


## A1: close up by the pad. The player stands beside it, with the spear.
func _kill_close_up_by_pad() -> void:
	_pad = true
	await _take_in_hand("spear")
	var id := _nearest("browser")
	_go_to(id, Vector3(1.2, 0, 0))
	_scene._process(0)
	_expect("the grazer has a node", _coloured(id), 0)
	await _attack_until_dead(id)
	_expect("the line names the kill", _line(), "KILLED   quadruped")
	_expect("the animal has no node any more", _coloured(id), -1)
	_pad = false


## Presses for the attack until `nearby` gives the animal no more, and at most `PRESSES` times.
func _attack_until_dead(id: String) -> void:
	for i: int in PRESSES:
		if _place(id) == null:
			break
		_aim_at(id)
		await _tap("attack")
	_expect("it is dead", _place(id), null)


func _carried() -> Array:
	var items: Array[Dictionary] = _scene.core.carried()
	return items.map(func(item: Dictionary) -> String: return _kind(item))


func _kind(item: Dictionary) -> String:
	var kind: String = item["kind"]
	return kind.trim_prefix("item/")


## What the condition panel says of a caption.
func _panel_line(caption: String) -> String:
	var text: Label = _scene.get_node("Features/Vitals/Panel").get_child(0)
	for line: String in text.text.split("\n"):
		if line.left(12).strip_edges() == caption:
			return line.substr(12)
	return ""


## Takes the item of a kind in hand, by the keys or the pad.
func _take_in_hand(kind: String) -> void:
	for i: int in _carried().size():
		await _tap("item_previous")
	for i: int in _carried().size():
		if _panel_line("IN HAND").begins_with(kind + " "):
			return
		await _tap("item_next")
	_expect("in hand", _panel_line("IN HAND").get_slice(" ", 0), kind)


## The camp is at a corner of four regions, 1.1 km from their middles, where the horizon under the
## player is 0.6 degrees off that of the view. An animal that the mark is on is still struck: one of
## 60 of health falls to 60 arrows of 1 damage, of which none may miss. It fled toward the middle of
## its region, where the two horizons differ in the height of the aim, and stands 25 m off, where
## the spread of a shot is hardly smaller than the animal.
func _strike_far_from_the_middle() -> void:
	await _take_in_hand("reed")
	_expect("back to the camp", _scene.core.teleport(_scene.core.player_body(), _camp), "ok")
	_scene._process(0)
	var camp: Vector3 = _scene.core.player_place(_scene.origin)
	var id := _nearest("browser")
	var place: Vector3 = _place(id)
	var from_camp := place - camp
	var middle := camp + Vector3(signf(from_camp.x), 0, signf(from_camp.z)) * 785.0
	var way := (middle - place) * Vector3(1, 0, 1)
	_go_to(id, -way.normalized() * 20)
	_watched = id
	await _picture("a grazer flees from the player, 20 m off")
	var last: Variant = null
	for i: int in 300:
		await _frames(1)
		if _place(id) == last:
			break
		last = _place(id)
	await _picture("the grazer has fled and stands")
	_watched = ""
	var there: Vector3 = last
	var here: Vector3 = _scene.core.player_place(_scene.origin)
	_expect("it stands about 25 m off", absf(there.distance_to(here) - 25.5) < 1, true)
	for i: int in 59:
		_aim_at(id)
		await _tap("attack")
	_expect("59 arrows do not kill it", _place(id) != null, true)
	_aim_at(id)
	await _tap("attack")
	_expect("the 60th does, so none missed", _place(id), null)


## The mark shows the middle of the window while aim is held, by the key and by the pad.
func _aim_with_the_mark() -> void:
	for pad: bool in [false, true]:
		_pad = pad
		_expect("no mark before aiming", _mark_shows(), false)
		_control("aim", true)
		await _frames(2)
		_scene._process(0)
		_expect("the mark while aim is held", _mark_shows(), true)
		if _mark_shows():
			var mark: Control = _scene.get_node("Features/Combat/Mark")
			_expect("in the middle of the window", mark.get_global_rect().get_center(), root.get_visible_rect().get_center())
		_control("aim", false)
		await _frames(2)
		_scene._process(0)
		_expect("and not after it", _mark_shows(), false)
	_pad = false


func _mark_shows() -> bool:
	var mark: Control = _scene.get_node_or_null("Features/Combat/Mark")
	return mark != null and mark.is_visible_in_tree()


## A3: while aiming, the throw key, the drop key and the one button of a pad throw what is in hand,
## each once, the way that the camera looks: one that is thrown higher, short of 45 degrees, lands
## farther off.
func _throw_while_aiming() -> void:
	_expect("back to the camp", _scene.core.teleport(_scene.core.player_body(), _camp), "ok")
	_scene._process(0)
	var far: Array[float] = []
	for throw: Array in [[false, "throw", "stone", 0.0, 0.2], [false, "drop", "reed", PI / 2, 0.7], [true, "drop", "bow", PI, 0.5]]:
		_pad = throw[0]
		var action: String = throw[1]
		var kind: String = throw[2]
		var heading: float = throw[3]
		var pitch: float = throw[4]
		await _take_in_hand(kind)
		var id := _carried_id(kind)
		var count := _carried().size()
		_scene.heading = heading
		_scene.pitch = pitch
		_control("aim", true)
		await _frames(2)
		await _tap(action)
		_control("aim", false)
		_expect(kind + " has left the player", _carried().has(kind), false)
		_expect("and nothing else has", _carried().size(), count - 1)
		_expect("with no refusal", _readout("Refused"), "")
		far.append(await _see_it_fly(id, heading))
	_pad = false
	_scene.pitch = 0.0
	# On level ground a throw goes as far as the sine of twice its pitch: 2.5 times at 0.7 as at 0.2.
	print("Thrown at 0.2, 0.7 and 0.5: %s m off" % str(far))
	_expect("the higher throw goes 2.5 times as far", absf(far[1] / far[0] - sin(1.4) / sin(0.4)) < 0.25, true)


## The node of a thrown item is where the core has it, in the air and on the ground. Gives how far
## off it came to lie.
func _see_it_fly(id: String, heading: float) -> float:
	var last: Variant = _place(id)
	var flew := 0
	for i: int in 300:
		await physics_frame
		_scene._process(0)
		var there: Variant = _place(id)
		var node: Node3D = _scene.nodes.get(id)
		if there == null or node == null:
			_expect("a thrown item and its node", [there != null, node != null], [true, true])
			return 0.0
		_expect("its node is where the core has it", node.position, there)
		if there == last:
			break
		flew += 1
		last = there
	_expect("it was seen in the air", flew > 10, true)
	var place: Vector3 = last
	var here: Vector3 = _scene.core.player_place(_scene.origin)
	var way := place - here
	_expect("it lies more than 3 m off", way.length() > 3, true)
	_expect("where the camera looked", absf(angle_difference(atan2(way.x, -way.z), heading)) < 0.02, true)
	_expect("and stays there", _place(id), last)
	return way.length()


## A4: without aim the drop key and button drop, as in milestone 1, and the throw key does nothing.
func _drop_without_aiming() -> void:
	await _take_in_hand("spear")
	await _tap("throw")
	_expect("the throw key alone does nothing", [_carried(), _readout("Refused")], [["spear"], ""])
	for pad: bool in [false, true]:
		_pad = pad
		var id := _carried_id("spear")
		await _tap("drop")
		_expect("the drop control drops", _carried(), [])
		var place: Vector3 = _place(id)
		var here: Vector3 = _scene.core.player_place(_scene.origin)
		_expect("at the feet of the player", place.distance_to(here) < 0.1, true)
		_pad = false
		_control("aim", true)
		await _frames(2)
		await _tap("throw")
		_control("aim", false)
		_expect("with nothing in hand there is nothing to throw", [_carried(), _readout("Refused")], [[], ""])
		await _tap("take")
		_expect("taken back", _carried(), ["spear"])


func _carried_id(kind: String) -> String:
	var items: Array[Dictionary] = _scene.core.carried()
	for item: Dictionary in items:
		if _kind(item) == kind:
			return item["id"]
	_expect("the player carries a " + kind, false, true)
	return ""


## The binding keeps 64 outcomes that nobody has taken, and drops the oldest. A hunter has 100 of
## health, so 99 arrows wound it and one kills it. No frame is drawn here: the steps are the
## session's own.
func _keep_a_bounded_number() -> void:
	var core := _scene.core
	var reed := _carried_id("reed")
	var id := _nearest("stalker")
	_go_to(id, Vector3(30, 0, 0))
	for i: int in 150:
		if _place(id) == null:
			break
		_aim_at(id)
		_expect("an arrow", core.attack(reed, _scene.origin, _scene.heading, _scene.pitch), "ok")
		_expect("a step", core.step(), "ok")
	var taken: Array[Dictionary] = core.take_outcomes()
	_expect("it keeps 64", taken.size(), 64)
	_expect("the newest of them, with the kill", taken.any(func(it: Dictionary) -> bool: return it["outcome"] == "killed" and it["id"] == id), true)
	_expect("what is taken is gone", core.take_outcomes(), [])


## A fight from its start to its end. A pack hunter 50 m off notices the player, follows, arrives and
## bites, also while the panel is open, and is then killed with the spear.
func _fight_a_hunter() -> void:
	var core := _scene.core
	await _take_in_hand("spear")
	_expect("back to the camp", core.teleport(core.player_body(), _camp), "ok")
	_scene._process(0)
	var id := _nearest("stalker")
	_go_to(id, Vector3(-50, 0, 0))
	_watched = id
	await _picture("a hunter 50 m off has noticed the player")
	await _frames(240)
	await _picture("it follows")
	await _wait_for_a_bite(id)
	await _picture("it has arrived and bitten")
	# Both of these are over long before it bites again.
	await _frames(40)
	await _picture("between two bites, in its own colour")
	await _fits("after a bite")
	await _tap("panel")
	await _wait_for_a_bite(id)
	await _fits("with the panel open")
	await _picture("a bite with the panel open")
	await _tap("panel")
	_control("aim", true)
	await _frames(2)
	await _picture("the player aims at it")
	_aim_at(id)
	await _tap("attack")
	_expect("the spear wounds it", _line(), "HIT      hexapod")
	await _picture("the spear has hit it")
	await _attack_until_dead(id)
	_expect("the line names the kill", _line(), "KILLED   hexapod")
	_expect("the animal has no node any more", _coloured(id), -1)
	_watched = ""
	await _picture("it is dead")
	_control("aim", false)


## Waits until the health falls, and checks what the client shows of it then.
func _wait_for_a_bite(id: String) -> void:
	var core := _scene.core
	var health: int = core.condition()["health"]
	for i: int in 1500:
		if core.condition()["health"] < health:
			break
		await _frames(1)
	_scene._process(0)
	_see_the_bite(health)
	_expect("whoever bit is white", _coloured(id) > 0, true)


## The panel has the core's health, which is less than `before`, and the line names the animal.
func _see_the_bite(before: int) -> void:
	var condition: Dictionary = _scene.core.condition()
	_expect("the health has fallen", condition["health"] < before, true)
	_expect("the panel has the core's number", _panel_line("HEALTH"), "%d of %d" % [condition["health"], condition["ceiling"]])
	_expect("the line names who bit", _line(), "HURT BY  hexapod")


## A2: a pack hunter hurts the standing player until the client says that they are dead.
func _die() -> void:
	var core := _scene.core
	_expect("back to the camp", core.teleport(core.player_body(), _camp), "ok")
	_scene._process(0)
	var id := _nearest("stalker")
	_go_to(id, Vector3(30, 0, 0))
	_watched = id
	var health: int = core.condition()["health"]
	var bites := 0
	for i: int in 6000:
		if core.condition()["dead"]:
			break
		await _frames(1)
		var now: int = core.condition()["health"]
		if now < health:
			_scene._process(0)
			_see_the_bite(health)
			health = now
			bites += 1
	_watched = ""
	_expect("the player was bitten more than once", bites > 1, true)
	_expect("and is dead", core.condition()["dead"], true)
	_scene._process(0)
	_expect("the client says so", _panel_line("DEAD") != "", true)
	_expect("with no health", _panel_line("HEALTH"), "0 of %d" % core.condition()["ceiling"])
	_control("aim", true)
	await _frames(2)
	_scene._process(0)
	_expect("and no mark while aim is held", _mark_shows(), false)
	_control("aim", false)
	await _picture("the player is dead")


## A new game clears the line. A resident has no name, and no body plan. The blow is pressed in the
## same frame as a wait, which would drop an attack that was sent before it. The hour of the wait
## leaves the resident in place.
func _hit_a_resident() -> void:
	_expect("there is a line", _line() != "", true)
	_scene.start(Core.new_game(ProjectSettings.globalize_path(DEMO), Main.SEED))
	_scene._process(0)
	_expect("a new game clears it", _line(), "")
	_go_to_a_settlement()
	var near: Array[Dictionary] = _scene.core.nearby(200.0, _scene.origin)
	var residents: Array[Dictionary] = []
	residents.assign(near.filter(func(entity: Dictionary) -> bool: return entity["kind"] == "resident"))
	_expect("there are residents", residents.is_empty(), false)
	var first: String = residents[0]["id"]
	_go_to(first, Vector3(1.2, 0, 0))
	_scene.set_process(false)
	# So long after the last bite that the blow has its flash.
	await _frames(Combat.APART)
	_aim_above(first, 0.9)
	var time: int = _scene.core.time()
	var place: Vector3 = _place(first)
	_control("wait", true)
	await _tap("attack")
	_control("wait", false)
	_expect("an hour has passed", _scene.core.time() - time >= 3600 * Core.SECOND, true)
	_expect("and left the resident in place", _place(first), place)
	_expect("a blow at a resident, after the wait", _line(), "HIT      resident")
	var white := residents.filter(func(entity: Dictionary) -> bool: return _is_white(entity))
	_expect("one resident is white", white.size(), 1)
	_scene.set_process(true)


## Goes to the generated settlement that is nearest to a place 120 km from the start of the demo. No
## resident is within 300 m of the start itself.
func _go_to_a_settlement() -> void:
	var start: Vector3 = _scene.core.player_place(_scene.origin)
	_go(start + Vector3(120_000, 0, 30_000))
	var near: Array[Dictionary] = _scene.core.nearby(10_000.0, _scene.origin)
	var here: Vector3 = _scene.core.player_place(_scene.origin)
	var best := Vector3.INF
	for entity: Dictionary in near:
		var place: Vector3 = entity["place"]
		if entity["kind"] == "site/settlement" and place.distance_to(here) < best.distance_to(here):
			best = place
	_expect("a settlement is near", best.is_finite(), true)
	if best.is_finite():
		_go(best + Vector3(20, 0, 0))


## A load, here by its key, clears the line, and the player lives.
func _load_and_clear() -> void:
	_expect("there is a line", _line() != "", true)
	await _tap("load")
	_expect("the load gives the game of the camp", _scene.core.condition()["dead"], false)
	_expect("and clears the line", _line(), "")
	_expect("with all that was carried", _carried().size(), 4)
	# The load has the same grazer again, and no colour comes with it.
	var id := _nearest("browser")
	await _take_in_hand("spear")
	_go_to(id, Vector3(1.2, 0, 0))
	_scene.set_process(false)
	_aim_at(id)
	await _tap("attack")
	_expect("the grazer is white", _coloured(id) > 0, true)
	await _tap("load")
	_scene._process(0)
	_expect("after a load it has its own colour", _coloured(id), 0)
	_scene.set_process(true)


## No flash begins sooner than `APART` live steps after the last one began, whomever it is on, and a
## flash ends with the first frame that is drawn `FLASH` of them later. The session draws the frames
## itself: physics frames pass without one, and `_process` draws one without them.
func _limit_the_flash() -> void:
	_expect("the limit is half a second of live steps", Combat.APART * 2, Engine.physics_ticks_per_second)
	var grazers := _animals("browser")
	_expect("there are three grazers", grazers.size() >= 3, true)
	var first: String = grazers[0]["id"]
	var second: String = grazers[1]["id"]
	var third: String = grazers[2]["id"]
	_scene.set_process(false)
	await _frames(Combat.APART)
	_blow(first)
	_expect("a flash begins", _coloured(first) > 0, true)
	for i: int in 3 * Combat.FLASH:
		_scene._process(0)
	_expect("drawn frames do not end it", _coloured(first) > 0, true)
	await _frames(Combat.FLASH - 2)
	# A second blow on the same one, while it is white, and one on another.
	_blow(first)
	_blow(second)
	_expect("a blow soon after starts no flash", [_coloured(first) > 0, _coloured(second)], [true, 0])
	await _draw_after(1)
	_expect("and the first is still white", _coloured(first) > 0, true)
	await _draw_after(1)
	_expect("for no longer than it would have been", [_coloured(first), _coloured(second)], [0, 0])
	_blow(first)
	_expect("nor on the same one once it is over", _coloured(first), 0)
	await _frames(Combat.APART - Combat.FLASH - 1)
	_blow(second)
	_expect("none begins a step too soon", _coloured(second), 0)
	await _draw_after(1)
	_expect("and none was kept for later", [_coloured(first), _coloured(second)], [0, 0])
	_blow(second)
	_expect("one begins as soon as it may", _coloured(second) > 0, true)
	# No frame is drawn before the next flash, which still ends this one.
	await _frames(Combat.APART)
	_blow(first)
	_expect("only one is white", [_coloured(first) > 0, _coloured(second)], [true, 0])
	# Two blows before a frame is drawn: the one that the line names has the flash.
	await _frames(Combat.APART)
	_strike_beside(first)
	_strike_beside(second)
	_scene._process(0)
	_expect("of two in a frame, one is white", [_coloured(first), _coloured(second) > 0], [0, true])
	# A kill has no node to colour, so the hit before it in the same frame has the flash.
	await _take_in_hand("bow")
	await _frames(Combat.APART)
	_strike_beside(second)
	_kill(first)
	_scene._process(0)
	_expect("the line names the kill", _line(), "KILLED   quadruped")
	_expect("and the one that was hit before it is white", _coloured(second) > 0, true)
	# And a kill alone uses up nothing. A frame is drawn first, so that no white is left over.
	await _draw_after(Combat.APART)
	_kill(third)
	_scene._process(0)
	_blow(second)
	_expect("a blow right after a kill has its flash", _coloured(second) > 0, true)
	# The count goes on with the panel open.
	await _tap("panel")
	await _draw_after(Combat.APART)
	_expect("the flash ends with the panel open", _coloured(second), 0)
	_blow(second)
	_expect("and one begins there", _coloured(second) > 0, true)
	await _tap("panel")
	# A load ends the white, and not the count.
	await _tap("load")
	_blow(second)
	_expect("none begins right after a load", _coloured(second), 0)
	await _frames(Combat.APART)
	_blow(second)
	_expect("and one later", _coloured(second) > 0, true)
	_scene.set_process(true)


## Lets so many physics frames pass and then draws one.
func _draw_after(steps: int) -> void:
	await _frames(steps)
	_scene._process(0)


## An unarmed blow from beside a grazer, which lands in a step of the session's own, and the drawn
## frame that takes what it did.
func _blow(id: String) -> void:
	_text().text = ""
	_strike_beside(id)
	_scene._process(0)
	_expect("the blow lands and is on the line", _line(), "HIT      quadruped")


## `_go_to` by way of the camp, from where `nearby` gives the grazers of `_limit_the_flash`, with no
## frame drawn. The teleport to it puts back one that has fled, so that `_go_to` reads where it
## roams.
func _go_beside(id: String) -> void:
	_expect("back to the camp", _scene.core.teleport(_scene.core.player_body(), _camp), "ok")
	_go_to(id, Vector3(1.2, 0, 0), false)


## An unarmed blow from beside a grazer. No frame is drawn.
func _strike_beside(id: String) -> void:
	_go_beside(id)
	_strike("", id)


## An attack on an animal, and the step that resolves it. No frame is drawn.
func _strike(weapon: String, id: String) -> void:
	_aim_at(id)
	_expect("an attack", _scene.core.attack(weapon, _scene.origin, _scene.heading, _scene.pitch), "ok")
	_expect("a step", _scene.core.step(), "ok")


## Arrows of the bow from beside a grazer until it is dead. No frame is drawn.
func _kill(id: String) -> void:
	_go_beside(id)
	for i: int in 20:
		if _place(id) == null:
			return
		_strike(_carried_id("bow"), id)
	_expect("the grazer dies", false, true)


## Two pack hunters that bite within half a second give one flash, and the line and the health tell
## both bites. Where the player stands was found by trying: north of the camp, between a herd of one
## region and a herd of the next.
func _two_bites_close_together() -> void:
	_scene.set_process(false)
	await _frames(Combat.APART)
	_scene.start(Core.new_game(ProjectSettings.globalize_path(SETTING), Main.SEED))
	_scene._process(0)
	_go(Vector3(0, 0, -450))
	var at: Vector3 = _scene.core.player_place(_scene.origin)
	_go(at + Vector3(-40, 2, 55))
	var hunters := _animals("stalker")
	var health: int = _scene.core.condition()["health"]
	var bites := 0
	var last := Engine.get_physics_frames()
	var since := 0
	var flashed: Array[Dictionary] = []
	for step: int in 1500:
		await _frames(1)
		if _scene.core.condition()["health"] == health:
			continue
		# So that the line has what this bite writes, and not the words of the last one.
		_text().text = ""
		_scene._process(0)
		_see_the_bite(health)
		health = _scene.core.condition()["health"]
		bites += 1
		since = Engine.get_physics_frames() - last
		if bites > 1 and since < Combat.APART:
			break
		last = Engine.get_physics_frames()
		flashed = hunters.filter(_is_white)
		_expect("whoever bit is white", flashed.size(), 1)
		if flashed.size() == 1:
			var biter: String = flashed[0]["id"]
			await _look_at(biter, "one of two hunters bites")
	_expect("two bites came within half a second", bites > 1 and since < Combat.APART, true)
	_expect("the second has no flash", hunters.filter(_is_white).size(), 0)
	# The other one that is in reach of the player bit the second time.
	var here: Vector3 = _scene.core.player_place(_scene.origin)
	for hunter: Dictionary in hunters:
		var id: String = hunter["id"]
		var place: Vector3 = hunter["place"] if _place(id) == null else _place(id)
		if flashed.size() == 1 and id != flashed[0]["id"] and here.distance_to(place) < 3.0:
			await _look_at(id, "the other hunter has bitten %d steps after: no flash" % since)
	await _draw_after(Combat.APART)
	_expect("also not later", hunters.filter(_is_white).size(), 0)
	print("Two bites %d steps apart" % since)
	_scene.set_process(true)


## Turns the view to a hunter and draws that, for whoever writes the frames.
func _look_at(id: String, what: String) -> void:
	_aim_at(id)
	_scene._process(0)
	await _picture(what)


## An animal of a generated species is called by its body plan, as one of a record is.
func _hit_a_generated_species() -> void:
	# So long after the last flash, of the game before this one, that the blow has its own.
	await _frames(Combat.APART)
	_scene.start(Core.new_game(ProjectSettings.globalize_path(GENERATED), Main.SEED))
	var species: Dictionary = _scene.core.species(_scene.core.player_body())
	var near: Array[Dictionary] = _scene.core.nearby(300.0, _scene.origin)
	var animals: Array[Dictionary] = []
	animals.assign(near.filter(func(entity: Dictionary) -> bool: return entity["kind"] == "animal"))
	_expect("there are generated animals", animals.is_empty(), false)
	# One blow is not to kill it, so the largest of them.
	var first := ""
	var size := 0.0
	for animal: Dictionary in animals:
		var kind: String = animal["species"]
		var of_kind: float = species[kind]["size"]
		if of_kind > size:
			first = animal["id"]
			size = of_kind
	_go_to(first, Vector3(size / 2 + 0.6, 0, 0))
	_scene.set_process(false)
	_aim_above(first, size / 2)
	await _tap("attack")
	var white := animals.filter(func(entity: Dictionary) -> bool: return _is_white(entity))
	_expect("one animal is white", white.size(), 1)
	if white.size() == 1:
		var name_of: String = white[0]["species"]
		var plan: String = species[name_of]["body_plan"]
		_expect("the line has its body plan", _line(), "HIT      " + plan)
		print("A generated species: %s" % _line())
	_scene.set_process(true)


## The line is in the window above the mark of the take-off, beside the condition panel, the overlay
## and, where it is open, the paged panel, with the longest words that it can have.
func _fits(when: String) -> void:
	var line: PanelContainer = _scene.get_node("Features/Combat/Line")
	var text: Label = line.get_child(0)
	var said := text.text
	text.text = "HURT BY  quadruped"
	await process_frame
	await process_frame
	var window := _window()
	var end := window.end - Vector2(Flight.FROM_THE_RIGHT, Combat.ABOVE)
	# A headless window is 64 by 64, so the places are worked out from the sizes.
	_expect(when + ": the line is in the lower right", line.get_global_rect().end, root.get_visible_rect().end - (window.end - end))
	var rect := Rect2(end - line.size, line.size)
	var mark: Control = _scene.get_node("Features/TakeOff/Mark")
	var take_off := Rect2(window.end - Vector2(Flight.FROM_THE_RIGHT, 24) - mark.get_combined_minimum_size(), mark.get_combined_minimum_size())
	var panel: Control = _scene.get_node("Features/Vitals/Panel")
	var condition := Rect2(window.end - Vector2(24, 24) - panel.size, panel.size)
	_expect(when + ": it is in the window", window.encloses(rect), true)
	_expect(when + ": it is above the mark of the take-off", rect.end.y <= take_off.position.y, true)
	_expect(when + ": it is beside the condition panel", rect.intersects(condition), false)
	_expect(when + ": it is beside the overlay", rect.intersects(_scene.overlay.get_global_rect()), false)
	var paged := _scene.panel
	if paged.visible:
		var upper := Rect2(window.size.x + paged.offset_left, paged.offset_top, paged.size.x, paged.size.y)
		_expect(when + ": it is beside the paged panel", rect.intersects(upper), false)
	for other: Array in [["Flight", "SPEED\nHEIGHT\nBODY\nASSIST"], ["Ride", "LINE\nTO\nLEFT"]]:
		var node_name: String = other[0]
		var full: PanelContainer = _scene.get_node("Features/%s/Panel" % node_name)
		var lines: Label = full.get_child(0)
		var had := lines.text
		lines.text = other[1]
		_expect(when + ": it is above the panel of a " + node_name.to_lower(), rect.end.y <= window.end.y - 24 - full.get_combined_minimum_size().y, true)
		lines.text = had
	text.text = said
	print("%s: line %s, mark of the take-off %s, condition panel %s, overlay %s" % [when, rect, take_off, condition, _scene.overlay.get_global_rect()])
	await physics_frame


## For whoever writes the frames: the number of the frame that shows this, and the view follows
## whom it is of.
func _picture(what: String) -> void:
	if _watched != "":
		_aim_at(_watched)
	for i: int in 2:
		await process_frame
	print("Frame %d: %s" % [Engine.get_frames_drawn() - 1, what])


## What is near of a species, each as `nearby` gives it.
func _animals(species: String) -> Array[Dictionary]:
	var near: Array[Dictionary] = _scene.core.nearby(300.0, _scene.origin)
	var found: Array[Dictionary] = []
	found.assign(near.filter(func(entity: Dictionary) -> bool: return entity.get("species") == species))
	return found


## The animal of a species that is nearest to the player.
func _nearest(species: String) -> String:
	var here: Vector3 = _scene.core.player_place(_scene.origin)
	var least := INF
	var nearest := ""
	for animal: Dictionary in _animals(species):
		var place: Vector3 = animal["place"]
		if place.distance_to(here) < least:
			least = place.distance_to(here)
			nearest = animal["id"]
	_expect("there is a " + species, nearest != "", true)
	return nearest


## Where the entity with this ID is, or `null` where `nearby` does not give it.
func _place(id: String) -> Variant:
	var near: Array[Dictionary] = _scene.core.nearby(300.0, _scene.origin)
	for entity: Dictionary in near:
		if entity["id"] == id:
			return entity["place"]
	return null


## Teleports the player to a place in the view. The core has no way from the view to the body, so
## the axes of the view are seen by three teleports of 100 m.
func _go(to: Vector3, draw: bool = true) -> void:
	var core := _scene.core
	var origin := _scene.origin
	var body := core.player_body()
	var axes: Array[Vector3] = []
	for k: int in 3:
		var along := origin.duplicate()
		along[k] += 100.0
		_expect("a teleport", core.teleport(body, along), "ok")
		var seen: Vector3 = core.player_place(origin)
		axes.append(seen / 100.0)
	var way := Basis(axes[0], axes[1], axes[2]).transposed() * to
	_expect("a teleport", core.teleport(body, PackedFloat64Array([origin[0] + way.x, origin[1] + way.y, origin[2] + way.z])), "ok")
	if draw:
		_scene._process(0)


## Teleports the player to so far from an animal. A teleport ends every wound and puts the animals
## back where they roam.
func _go_to(id: String, off: Vector3, draw: bool = true) -> void:
	var there: Vector3 = _place(id)
	_go(there + off, draw)


## Turns the view, which is the aim, to the middle of an animal of the fight setting.
func _aim_at(id: String) -> void:
	_aim_above(id, MIDDLE[id.get_slice("herd-", 1).get_slice("/", 0)])


## Turns the view to so far above the place of an entity.
func _aim_above(id: String, height: float) -> void:
	var there: Variant = _place(id)
	if there == null:
		return
	var place: Vector3 = there
	var here: Vector3 = _scene.core.player_place(_scene.origin)
	var way := place + Vector3(0, height, 0) - here - Main.EYES
	_scene.heading = atan2(way.x, -way.z)
	_scene.pitch = atan2(way.y, Vector2(way.x, way.z).length())


## Presses the key of an action, or its control on a pad, holds it for two steps and lets go of it
## for two.
func _tap(action: String) -> void:
	_control(action, true)
	await _frames(2)
	_control(action, false)
	await _frames(2)
	_scene._process(0)


func _control(action: String, pressed: bool) -> void:
	if _pad and TRIGGERS.has(action):
		var motion := InputEventJoypadMotion.new()
		motion.device = 1
		motion.axis = TRIGGERS[action]
		motion.axis_value = 1.0 if pressed else 0.0
		_send(motion)
		return
	var event: InputEvent
	if _pad:
		var button := InputEventJoypadButton.new()
		button.button_index = PAD[action]
		button.device = 1
		event = button
	else:
		var key := InputEventKey.new()
		key.physical_keycode = KEYS[action]
		key.keycode = KEYS[action]
		event = key
	event.set("pressed", pressed)
	_send(event)


func _frames(count: int) -> void:
	for i: int in count:
		if _watched != "":
			_aim_at(_watched)
		await physics_frame


func _text() -> Label:
	var text: Label = _scene.get_node("Features/Combat/Line").get_child(0)
	return text


## What the line of the last outcome says, or nothing where it does not show.
func _line() -> String:
	var line: PanelContainer = _scene.get_node_or_null("Features/Combat/Line")
	if line == null or not line.is_visible_in_tree():
		return ""
	var text: Label = line.get_child(0)
	return text.text
