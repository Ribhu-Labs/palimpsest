# Ships: flight, and the drive

`VISION.md` has ships that fly under the player's control with flight assistance, in the gravity
of the body near them, and leaves the numbers of the flight model to the research team. So the
core has one function that takes a ship one step further: `step` in `crates/core/src/flight.rs`,
with its tests in `crates/core/tests/flight.rs`. The later Issues on ships add to this ADR.

The research team made these decisions under AGENTS.md rule 12 in #269, and settled five questions
of the implementer in a comment there on 2026-12-26. "Arithmetic" below is the research team's, on
the records of the demo named with it, and no run.

## Decisions

- **D1. The frame.** A ship is flown in the frame of its body, as walking is, and that frame is
  treated as one that does not turn: no Coriolis and no centrifugal term. The game clock runs 24
  times as fast as motion ([ADR 0008](0008-live-level-and-gravity.md), D1). Arithmetic, on the
  `radius`, the `gm` and the `rotation_period` of Tannerow in `packs/demo/records/places.toml`:
  - In a frame that does not turn, its ground at the equator would pass at 6.06 km/s. That is six
    times the top speed of D5, and more than the 4.99 km/s of a circular orbit at its surface.
  - A frame that really turned would push outward with 9.43 m/s^2 at the equator, against a gravity
    of 6.38 m/s^2, and lift everything off the ground there.

  A stored position is in the frame of the body too ([ADR 0007](0007-frames-and-celestial-motion.md),
  D1).
- **D2. The step** is semi-implicit Euler, as that of a fall (ADR 0008, D3). Its length is an
  argument, so that flight has no constant of its own beside that of the live level; the test
  `a_step_uses_the_length_that_it_is_given` holds that. Gravity is
  `gm / r^2` at the height where the step starts. The function reads no `Core`, makes no fact and
  stores nothing. What it asks of its arguments is in its doc comment; the caller is to refuse
  a step that has something else, or that leads to a number that is not finite.
- **D3. The attitude** is a unit quaternion, multiplied by hand and made 1 long again in each step,
  with `+ - * /` and `sqrt` alone. There is no angular inertia. A step turns the ship by
  twice the arctangent of half the angle that the turn rate gives, not by that angle itself: at the
  full rate and 1/60 s it is 2.3e-5 of the angle short (arithmetic). That is accepted, and no call of `libm` mends it.
  A step turns the ship first and then thrusts along the axes that the turn leaves, and with
  assistance the velocity that is missing is measured along them too. The step already moves the ship
  by its new velocity and not by its old one (D2); with the new attitude in the same place, the
  attitude that a step ends with is the one that it thrust along. The research team decided this under
  AGENTS.md rule 12 in #341, and the test `a_step_turns_the_ship_and_then_thrusts` holds it. That
  the weight of the ship is carried along those axes too is held by
  `assistance_carries_the_weight_along_the_axes_after_the_turn` (#291).
- **D4. The input** is `thrust` and `turn`, three numbers each along and about the ship's axes
  right, forward and up, and assistance on or off. `turn` follows the right-hand rule, and what each
  sign does is in the doc comment of `Input` and in the test `a_ship_turns_by_the_right_hand_rule`.
  A triple longer than 1 counts as one of length 1, as for walking (ADR 0008, D2), and one that has a
  number that is not finite as none. The binding and the client are to use this form and no other.
- **D5. Assistance and thrust.** With assistance the ship wants the acceleration
  `(target velocity - velocity) / dt - gravity`, where the target is `thrust` times the top speed.
  Without it the ship has its thrust and gravity, and no top speed. Both are limited on each axis of
  the ship on its own: `thrust / mass` forwards, and half of that backwards, right, left, up and
  down.
- **D6. What a ship can carry.** With assistance and no input a ship comes to rest and holds its
  place where gravity is within what each axis can give. One that cannot carry its weight ends on
  the floor, with assistance too. The tests of A1 and A7 hold for every attitude and leave a gap
  between their conditions, where the answer depends on the attitude and no test says anything.
- **D7. A floor and a ceiling** bound where a ship is flown by hand. The floor is 2 percent of the
  radius above the ground, or above the radius where a body has no terrain. The ceiling is the larger
  of 10 radii and the arrival radius. The speed through either is taken away, and no other. The step
  is given the ground under the place where it starts: if the ground rises within a step, the next one
  corrects that.
- **D8. The arrival radius** is where gravity is 5 m/s^2, but not below 1.1 radii. It is a public
  function, because the ceiling is not its only use. A ship arrives at it, or at the floor of D7
  there where that is higher: the ground of a small body with rough ground can be above 1.1 radii,
  and a place under the floor is one where the flight step never leaves a ship. Only the ground
  where the ship arrives counts, not the highest that the body could have, and pack validation
  refuses no such body. The research team decided this on the owner's behalf in #385; the test
  `a_take_off_from_ground_above_the_arrival_radius_ends_at_the_floor` in
  `crates/core/tests/core_api.rs` holds it.
- **D9. First values:** a hull of 8 t, a typical ship of 20 t, a main thrust of 600 kN, a turn rate of
  1 rad/s and a top speed of 1,000 m/s. The masses and the thrust are in no constant of the core:
  they are the ship's.
- **D10. The bounds of the property tests and of the orbits.** Each is a named constant in
  `crates/core/tests/flight.rs`, with what it scales with and why. The number is there alone. Its form
  is worked out. Its size is at least twice and at most 16 times the largest value seen in this code,
  over at least 100,000 cases with each of three seeds, one of them the gate's. The one exception is
  `ORBIT`: the research team set that number itself, a little under twice the largest value.

  | Constant | Scales with |
  | --- | --- |
  | `REST` | the speed that the weakest thrust gives in a step |
  | `HOLD` | the distance from the centre |
  | `PULL` | the speed and its change in a step |
  | `SHELL` | the floor or the ceiling |
  | `THROUGH` | the speed before the bound |
  | `ORBIT`, `FAR_SIDE` | the way that the ship goes in a step |
  | `UNIT` | nothing: the length is 1 |
  | `TURN` | the cube of the angle of a step |
  | `PUSH` | the speed that the weakest thrust gives in a step |

## Take-off and landing

Decided in #283. What the body of the Issue and its comments decide is the research team's; D16
also says what the Issue does not name, settled while it was built.

- **D11. Where the ship is.** Aboard means flying: a take-off puts the player aboard and a landing
  sets them down, and no other command boards or leaves it. Its place is a
  site and a position on that body, or flown, and then it is where the player is. The position is in
  the body's turning frame, like the player's (D1), so neither `Position`, the fact of a move nor the
  commit of live steps changes, and a save stays of format 1. Speed and attitude are never saved, as
  the Issue decides: after a load the ship is at rest.
- **D12. The `ship` line is planned whole:** place, modules, fuel and hull, because a field more
  would be another save format ([ADR 0006](0006-save-format.md), D7). The hull is zero and nothing
  changes it yet. The first take-off or refit (D32) promotes the ship; until then it is what the
  packs give, at its site, with full tanks. A module kind that no pack has now weighs and pushes
  nothing
  (`a_promoted_ship_is_kept_in_a_changed_world` in `crates/core/tests/saves.rs`). The hull weighs
  nothing where no pack has the ship's record now
  (`a_ship_whose_record_is_gone_has_a_hull_that_weighs_nothing` there).
- **D13. The places.** `TakeOff` needs the player within 15 m of the ship and puts it straight up
  where D8 has a ship arrive. Implementer: where that height or the ground under the ship is more
  than any number, on a body whose radius is near the largest `f64`, it is refused with
  `NoSuchPlace`, as a teleport there would be (`a_take_off_to_no_place_changes_nothing` and
  `a_take_off_without_ground_under_the_ship_changes_nothing` in `crates/core/tests/core_api.rs`).
  `Land` takes any site of the body that the ship is at and puts ship and player on the ground 50 m
  from its centre, along the second axis of its plane: along that one the lots of a generated site
  end 34 m out, along the first 46 m (`building_slots` in `crates/core/src/generators.rs`). The
  loader does not check that an authored site is clear there; those of the demo are checked by a
  test. The fact stores the place and the fuel, as that of a drop stores its place; the fuel at a
  settlement is a full tank (D38). Landing is at sites only.
- **D14. Time.** Each takes 30 game minutes: a wait, with the macro ticks and the fallback that it
  reaches, then the fact. The clock still moves only by a wait.
- **D15. Lifting.** Both are refused where the ship could not push upwards with 1.5 times the gravity
  at the surface, `thrust / 2 / mass` (D5), so nobody lands where they could not leave. A refit
  (D32) or a changed pack can still make a landed ship too heavy.
- **D16. Aboard,** `Take`, `Drop`, `UseAnomaly` and `ConsultNarrator` are refused, as the Issue
  decides (a place high above a market counts as at it), and so are a throw, an attack
  ([ADR 0022](0022-life-wildlife-and-combat.md), C1), `TakeOff`,
  `BuyTicket` ([ADR 0021](0021-transport-network-and-fast-travel.md), D29) and `Board` (there,
  D34), and `Refit` (D32), and until the ship is in trips (#313) `Travel` (there, D40). A live
  step flies the ship (D19 and D22). `Teleport`
  moves ship and player; `Wait`, `Sleep` and `Use` are as on foot. An item thrown before the
  take-off flies on and lands as [ADR 0022](0022-life-wildlife-and-combat.md), T2, says, and until
  then what T3 refuses of it is refused as that. The tests in `crates/core/tests/core_api.rs` are
  `what_is_refused_aboard_changes_nothing`, `what_the_player_may_do_aboard` and
  `an_item_thrown_before_a_take_off_lands_while_aboard`.
- **D17. A changed world.** The load report has no line for a landed ship whose site the world no
  longer has (`a_landed_ship_whose_site_is_gone_is_in_its_region` in `crates/core/tests/saves.rs`).
  What a load refuses is in ADR 0006, D13. Implementer: where a changed pack gives the
  ID that the saved player has to a ship that has neither flown nor been refitted, the game has no
  ship, so that it writes no save with two such lines (`a_ship_with_the_id_of_the_saved_player_is_none` in
  `crates/core/tests/saves.rs`).
- **D18. What the acceptance test of B6 relies on**
  (`crates/core/tests/acceptance/b6_take_off_and_landing.rs`): the setting
  `crates/core/tests/fixtures/saves/v1-ship` with seed 7, that a teleport aboard takes the ship along
  (D16), the 30 minutes (D14), that each of 100 live steps aboard gives no event and passes 24 time
  units, and that a landing puts ship and player at one place on the ground 45 to 60 m from the
  centre of the site (D13), where the save then loads with no difference reported and has the ship
  as an entity in that site. It does not ask where the steps aboard leave the ship, but `Land` has to
  take the yard from there.

## Flight in live steps

Decided in #291. What the body of the Issue and its comments decide is the research team's; what is
marked "implementer" was settled while it was built.

- **D19. The step aboard** is the step of D2 with the length of a live step (`SECONDS` in
  `crates/core/src/live.rs`), the input of D4, the mass and the thrust of the ship, the `radius` and
  the `gm` of its body, and the ground straight under the place where it starts (D7). The player's
  place is the ship's, so a commit writes the same two facts as on foot, and the log does not depend
  on where the commits fell. Reaching the floor or the ceiling takes away the speed through it and
  does nothing else in milestone 2: no damage, and no event. The tests in
  `crates/core/tests/core_api.rs` are `a_live_step_aboard_is_the_flight_step`,
  `the_log_of_a_flight_does_not_depend_on_where_the_commits_fell` and
  `a_ship_at_the_floor_or_the_ceiling_loses_its_speed_through_it`.
  - Implementer: a step that is refused keeps the ship where it is, with its speed. It is refused
    where the ground cannot be told, and with `NoSuchPlace` where it leads to no place or to a
    speed that is no number (`a_flight_step_without_ground_or_to_no_place_changes_nothing` and
    `a_flight_step_that_an_item_refuses_leaves_the_ship` there, and
    `a_flight_step_to_no_velocity_changes_nothing` in `crates/core/src/command.rs`).
  - A step that flies the ship makes the terrain of the body, as one on foot does. In a release
    build on the development host it took 2.0 to 2.1 microseconds on the demo's planet and 7.4 to
    7.7 on a generated moon, against 1.7 to 1.8 and 7.5 to 7.9 on foot (run, 100,000 steps each).
    Since #286 a step on foot of an unprotected player on a body that harms costs more
    ([ADR 0022](0022-life-wildlife-and-combat.md), E2).
- **D20. What is live.** `Core::set_flight_input` takes the input of D4. It is transient, as that of
  walking is (ADR 0008, D2). The velocity, the attitude and the input, the assistance with it, are
  in no save: after a load the ship is at rest and level, with no thrust, no turn and assistance on
  (`a_save_made_in_flight_loads_with_the_ship_there_and_at_rest` in `crates/core/tests/saves.rs`).
  - Implementer: a teleport and a take-off leave it at rest and level too, and the input stays until
    the next call, also across a teleport, a take-off and a landing. A jump is as a take-off in
    both (D26).
  - Implementer: level is with the top of the ship straight up, by the shortest turn from the axes of
    the body, or below the plane of their first two axes by half a turn about the first one and then
    the shortest (`level` in `crates/core/src/flight.rs`). So where the nose points follows from the
    place alone, and not from north.
  - `a_teleport_and_a_take_off_leave_the_ship_level_and_at_rest` in `crates/core/tests/core_api.rs`
    holds that the ship is then at rest and level, also straight up and straight down, and that the
    input is still there after a teleport.
- **D21. Queries.** `Core::flight` gives the velocity, the attitude, the height above the ground,
  the body and whether assistance is on, and nothing on foot. Implementer: it has no height where
  the game has no such body, or where `f64` has no number for the height; a body without terrain
  has its radius as ground (D27). `Core::gravity` gives
  `gm / r^2` at the ship's height while aboard (`there_is_no_flight_on_foot` and
  `the_gravity_aboard_is_that_at_the_height_of_the_ship` there).
- **D22. A ship that cannot fly holds still.** Implementer: the Issue does not say what a step does
  with a ship that a changed pack or generator leaves over a body that is gone, or has no
  `gm`, or without thrust. A body that has lost its regions is not such a case: a ship flies there
  (D27). A ship without mass has no thrust either, since each module that a
  pack has weighs something. The step is not refused: the ship stays and the clock moves, as before
  the ship was flown (`a_ship_that_cannot_fly_after_a_pack_change_holds_still` and the two
  `each_call_has_an_answer_..` tests of W6 in `crates/core/tests/saves.rs`).
- **D23. What the acceptance test of B7 relies on**
  (`crates/core/tests/acceptance/b7_flight.rs`): the setting
  `crates/core/tests/fixtures/saves/v1-ship` with seed 7; its ship, which holds its place with
  assistance on `auth:/rim/lode/pebble` and `pebble-2` and reaches more than 10 m/s in 2 s of the
  test's thrust; the `gm` that the pack gives the two moons, of which the gravity at the ship's place
  is `gm / r^2`; a take-off from where the ship stands and teleports aboard; a step of 1/60 s (ADR
  0008, D1) that changes the velocity first and moves the ship by the new one (D2); a ship that does
  not turn without a turn input; and that no step in flight there is refused.

## The jump

Decided in #292. What the body of the Issue and its comments decide is the research team's; what is
marked "implementer" was settled while it was built. The code is in `crates/core/src/jump.rs`.

- **D24. One drive** takes a ship to another body, inside a system and between systems:
  `Command::JumpTo { body }`. `Core::jump()` is the player's hop. At true scale the demo's planet to
  its moon would be about 33 hours of play at 1 km/s, and planet to planet years (arithmetic by
  research).
- **D25. Time, fuel and order.** A jump inside a system takes `jump::IN_SYSTEM` and no fuel, and
  needs no jump drive; one to another system is D36. It is a wait, with the macro ticks and the
  fallback that it reaches, then the fact `jumped { to, fuel }`. `fuel` is what the ship has left, as
  in the fact of a landing. A jump is allowed aboard alone,
  and aboard is flying (D11). The tests
  `a_jump_is_a_wait_of_two_hours_and_a_fact_of_the_player_and_the_plan_says_so_before`
  and `a_jump_that_cannot_be_is_refused_and_changes_nothing` are in `crates/core/tests/core_api.rs`.
  - Implementer: what a load refuses of a `jumped` is in ADR 0006, D13.
  - Implementer: the command has no rule for a death in a jump, as `TakeOff` has one. Nothing
    harms a player aboard ([ADR 0022](0022-life-wildlife-and-combat.md), E2), and a debug
    assertion in the command holds that the wait kills nobody. A change that lets something harm a
    player aboard decides the rule.
  - Implementer: no consult is open when a jump starts, since a consult is refused aboard (D16) and
    the take-off before a jump takes longer than the time for an answer. What becomes of a consult
    is in `a_consult_before_a_flight_has_its_outcome_before_the_jump_and_none_starts_aboard`
    (`crates/core/tests/narrator.rs`), and of one that the state has open in a jump in
    `a_consult_that_falls_due_in_a_jump_has_its_outcome_before_the_jump`
    (`crates/core/src/command.rs`).
- **D26. Where the ship arrives.** At rest and level and, inside a system, on the line from the
  centre of the target to that of the body that it left, both as they are when it arrives, at the
  height of D8 there, which is worked out by the function that the take-off uses
  (`a_ship_arrives_on_the_line_to_the_body_that_it_left` and
  `a_jump_to_ground_above_the_arrival_radius_ends_at_the_floor` in `crates/core/tests/core_api.rs`).
  The direction of the ship then is that of a level one
  ([ADR 0018](0018-assets-of-milestone-2.md), D10;
  `a_ship_that_has_jumped_faces_as_a_level_ship_does_there` there).
  - Implementer: where that line cannot be told, as without an orbit or a rotation, or in a system
    with two bodies without a parent, the ship is over the same place of the target as it was over
    the body that it left
    (`a_ship_arrives_over_the_same_place_where_the_bodies_have_no_line`, there).
  - A jump to a place that is no number is refused with `NoSuchPlace`, as a take-off is (D13).
- **D27. A body without regions takes a ship, not a player on foot.** Aboard, the check of a place,
  the live step, `Core::gravity`, `Core::flight`, `Core::sky` and the load report accept it, and its
  radius is its ground (D7). The sky there is along east, north and up at the player's own place.
  The function `sky::sky` knows no ship, and has no sky there. The tests are
  `a_ship_arrives_at_a_star_and_flies_there`, `a_ship_jumps_to_a_generated_star_and_flies_there`,
  `the_sky_at_a_star_is_along_the_axes_at_the_ships_place` and
  `a_teleport_to_a_star_takes_the_ship_and_not_a_player_on_foot` in `crates/core/tests/core_api.rs`,
  and the two `each_call_has_an_answer_..` tests of W6 in `crates/core/tests/saves.rs`.
- **D28. The plan.** `Core::jump_plan` gives the time and the fuel that a jump takes, or why there
  can be none (D39), and changes nothing. It does not ask that the player is aboard, so that a trip
  can be planned from the ground. It measures from the system of the ship, which after a teleport
  need not be the player's
  (`a_plan_measures_from_the_system_of_the_ship_also_when_the_player_is_elsewhere` in
  `crates/core/tests/core_api.rs`).
- **D29. What the acceptance test of B8 relies on**
  (`crates/core/tests/acceptance/b8_jump.rs`): the setting
  `crates/core/tests/fixtures/saves/v1-jump` with seed 7; its bodies `pebble`, `pebble-2`, `crag`
  and `ember`, a star, all in one system; a market there whose stock changes in each tick of the
  game time that the test covers; a take-off from where the ship stands; the 2 hours (D25); that a
  jump ends aboard, at the target; and that live steps after it are not refused. It does not ask
  where on the target the ship is.

## Refit

Decided in #299, by the research team in its comments there.

- **D30. Bays** are a row from front to back, filled from the front without a gap, and `bay` counts
  from 0. A module kind put in a filled bay replaces the module there, and one put in the first
  empty bay, if the ship has one, is added; an empty name takes the module out, and those behind it
  move forward. Every other bay is refused, and so is the kind that the bay has already. The bays
  are those of the ship's record, so a ship whose record no pack has now has no empty bay.
- **D31. Joints.** Of two modules that sit one behind the other, the front one needs the joint
  `back` and the rear one `front`. A refit checks only the pairs that it makes, and neither a load
  nor the start of a game checks any. A kind that no pack has now joins nothing; it can be taken
  out, and brings no money.
- **D32. A refit** is for a living player on foot, not on a ride, within 15 m of the landed ship,
  whose site the world has as a settlement, authored or generated. The player pays the price of the
  new module and gets that of the old one, which counts towards what they can pay; a refit that
  would leave more money than a `u64` holds is refused. No market is needed and no game time
  passes. The tanks of the new modules are full. It is never refused for the weight (D15): a
  take-off and a landing use one check, so a ship gets too heavy only at a settlement, and a module
  brings there what it costs. The fact is `refitted`, with the site, the place of the ship, the
  whole list of modules, the fuel, what was paid and returned, and the money after it.
- **D33. What the modules give.** The masses add to that of the hull, the thrusts and the tank
  capacities add up, and the jump range is the longest of the modules, or none. Each module is 3 m
  for each cell of its size, in a row along the ship's forward axis, front first, with the middle of
  the row at the place of the ship, so that the longest ship reaches the least from there. A ship
  without modules has the hull's mass, no thrust, no fuel and no jump range, and takes off nowhere.
- **D34. The query** `Core::refit_plan` gives what a refit of this bay and module would give, or why
  it is refused, and changes nothing. The command uses the same function. With the jump range after
  the change it gives the reach: the smaller of that range and the light years that a full tank gives
  (`the_plan_of_a_refit_gives_the_reach_of_the_drive_after_it` in `crates/core/tests/core_api.rs`).
- **D35. What the acceptance test of B10 relies on**
  (`crates/core/tests/acceptance/b10_modular_ships.rs`): the setting
  `crates/core/tests/fixtures/saves/v1-refit` with seed 7; a teleport to the ship; D30 to D32; that
  the stronger engine joins as the engine does; and that the first live step after a take-off without the
  flight computer changes the velocity by the thrust over the mass times the length of the step,
  besides what gravity does (D19). It asks no number of the fuel.

The rules of D30 to D32 are held against a model of them by
`a_refit_does_what_the_query_says_and_the_rule_allows` in `crates/core/tests/ship.rs`, with the
tests of each refusal there; the demo's ships are kept clear of its buildings by
`the_demo_has_one_ship_at_gantry_nine_clear_of_its_buildings` in `crates/core/tests/packs.rs`.

## Between systems

Decided for #308 by the research team, in its comments there and in those of the Issue; what is
marked "implementer" was settled while it was built. The code is in `crates/core/src/jump.rs` and
`crates/core/src/ship.rs`.

- **D36. Range, time and fuel.** The range of a ship is the jump range of its modules (D33), and the
  loader takes none over 100 light years. A distance is that of `Core::systems_near`, but from the
  system of the ship, and only a system of the same realm has one. A jump takes 12 game hours and 6
  more for each light year, and one unit of fuel for each light year, both rounded up, the time to a
  whole time unit (implementer). The longest takes less than the longest wait
  (`a_jump_between_systems_takes_12_hours_and_6_more_and_a_unit_for_each_light_year` and
  `the_longest_jump_takes_less_than_the_longest_wait` in `crates/core/tests/core_api.rs`; the same on
  both architectures by `a_ship_jumps_between_systems_to_the_recorded_places` in
  `crates/core/tests/determinism.rs`).
- **D37. Where it arrives (implementer).** The places of the bodies of two systems are not in one
  frame, so there is no line from one to the other as in D26. The ship arrives over the same place of
  the goal as it was over the body that it left, at the height of D8
  (`a_jump_between_systems_arrives_over_the_same_place_of_the_goal`, in `core_api.rs`).
- **D38. The tank refills by itself,** from empty to full in 10 standard days, so nobody is stranded
  without a price of fuel. The fuel now is a closed form of the fuel in the last fact that holds it
  (`jumped`, `set_down` or `refitted`) and the game time since: nothing is stored or stepped, and a
  save has no new field. A ship with none of these facts fills from the start of the game. A landing
  at a settlement fills the tank, and its fact holds that.
  - Implementer: a tank that a changed pack made smaller than what it holds keeps that and does not
    fill; a larger one fills.
  - Implementer: the tank does not fill during a jump, also not one inside a system. The fuel has to
    be there when the jump starts, and the filling starts anew where it ends. What was filled of a
    unit is lost with each fact that holds the fuel.
  - The tests are `an_empty_tank_gets_each_unit_at_its_time_and_is_full_after_10_days`,
    `a_jump_takes_its_fuel_from_a_filling_tank_and_the_tank_does_not_fill_in_it`,
    `the_fuel_follows_from_the_last_jump_and_the_time_since`,
    `a_tank_that_a_pack_made_smaller_keeps_its_fuel_and_a_larger_one_fills`,
    `a_tank_near_the_end_of_time_is_full_and_gives_no_time_that_the_clock_cannot_count_to` and
    `a_landing_at_a_settlement_fills_the_tank_and_one_elsewhere_does_not`, in `core_api.rs`.
- **D39. Why not.** `jump_plan` and `JumpTo` give one answer for each reason: `NoJumpDrive`,
  `Map(NotOnMap)` where the system of the ship is not on the map, `OffTheMap` where that of the goal
  is not, `OutOfRange` with the distance and the range, and `TooLittleFuel` with what is needed, what
  is there and when the tank has it, which is never where it cannot hold so much
  (`a_jump_between_systems_that_cannot_be_says_why_and_changes_nothing` in `core_api.rs`).
  `Core::jump_goals` gives the systems within the reach (D34) of that of the ship that have a body
  to jump to. Where it has none to give it says why, with `NothingInReach` where no system is in
  reach, and never with an empty list
  (`the_systems_in_reach_of_the_drive_are_given_from_the_system_of_the_ship_or_why_there_is_none`
  in `core_api.rs`).
  - Implementer: a system of a pack has a body to jump to where one of its bodies has a `gm`.
- **D40. The first jump is possible.** With its range and its full tank the starting ship of a
  setting reaches another system, for every seed, or the loader refuses the setting. It looks at a
  setting whose ship has a jump drive and stands in a realm with `system_grid`, and refuses a reach
  below the bound on the distance of neighbouring systems
  ([ADR 0019](0019-generated-systems.md), D5), a starting system that is not on the map, and a start
  from which no system with a body to jump to is within reach for every seed: one of a pack at its
  `position`, a cell that no pack replaces at the farthest place that the generator can give it. The
  tests are those of `crates/core/tests/packs.rs` under "The first jump".
  - Implementer: like the positions of D18 of ADR 0019, this is looked at only when nothing else is
    wrong with the packs, and only cells within `FIRST_JUMP_CELLS` of the start are looked at
    (`crates/core/src/setting.rs`).
  - It does not hold after the start: a refit to a shorter range, changed packs and a teleport to a
    system that is not on the map can leave a ship with nothing in reach, and D39 says so.
- **D41. What the acceptance test of B9 relies on**
  (`crates/core/tests/acceptance/b9_jump_range.rs`): the setting
  `crates/core/tests/fixtures/saves/v1-far` with seed 7, which is the packs of `v1-generated` and one
  that puts Lode on the map and gives the ship a drive with a range of 20 light years; D36; D38 for
  the 10 days; that a generated system has a body with the slot `star`; a teleport to the ship and a
  take-off; and that at that seed one generated system is more than 19 and at most 20 light years
  from Lode. It asks nothing of where
  on the goal the ship is, and nothing of a sleep.

## Considered options

- **A second clock while flying (rejected).** Motion and game time would then go at another rate in a
  ship than on foot.
- **An attractor that moves in the system frame (rejected)**, for the first number of D1.
- **A limit on the length of the whole acceleration (rejected).** A ship at full thrust forwards would
  lose lift and sink.
- **Thrust along the axes that the step starts with (rejected)**, for the order in D3. A turn would
  then change the thrust one step after the input that asked for it, and nothing is gained for that.
- **A second constant for the length of a step (rejected).** The two could drift apart.
- **The ship's place in the frame of its system, or a field `aboard` on the player's line
  (rejected),** for D11: either is a new save format.
- **Commands to board and to leave (rejected):** nothing has a place inside a ship yet.
- **A refit refused for the weight (rejected)** by the research team, for D32: the settlement where
  a ship gets too heavy takes the change back.
- **A landing anywhere on a body (rejected)** by the Issue: at sites only.
- **Time compression, or a fast cruise inside a system (rejected),** for D24: the first changes the
  fixed step.
- **Arriving towards the star (rejected),** for D26: a jump to the star has no such side.
- **Fuel that is bought (rejected for now),** for D38: a player without money could then be stranded,
  and money is milestone 3's.
- **A tank that fills during a jump (rejected)** for D38: a ship could then start a jump without the
  fuel for it.
- **A check of the reach against the bound on neighbours alone (rejected)** by the research team for
  D40: it refuses the fixture of #290, and accepts a start outside the lattice.
- **Bounds from paper alone, or from a measurement alone (rejected).** Paper does not see what the code
  does, and a measurement does not say what a bound should grow with.

## Not verified

- Flight on x86_64 beyond that of the tests that the gate runs there, under qemu, the scripted
  flight of `crates/core/tests/determinism.rs` (`a_scripted_flight_ends_in_the_recorded_state`)
  among them. The property tests of the flight step run on aarch64 alone, in a debug build.
- Where a jump puts a ship, on x86_64 beyond `a_ship_jumps_to_the_recorded_places` in
  `crates/core/tests/determinism.rs`.
- How the numbers feel: the owner judges that when the ship can be flown.
- That the ceiling of a body stays clear of its moons, for bodies that a pack makes.
