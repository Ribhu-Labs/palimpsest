# Transport network and fast travel

`VISION.md` has one transport network that carries everyone, with lines, stations, vehicles,
timetables, fares and capacity, and fast travel over it. What it calls a station is a stop here
(D3). Later Issues of the network and of fast travel add their decisions to this record.

The research team made these decisions under AGENTS.md rule 12, D1 to D11 in #277, D12 to
D16 in #284 and D17 to D20 in #289. The points marked "implementer" were left open there and
settled while building it.
The words "line", "stop", "vehicle", "departure" and "trip" are in
[CONTEXT.md](../../CONTEXT.md). The code is in `crates/core/src/transport.rs`, that of D12 to
D16 in `crates/core/src/trip.rs`, and the generator of D17 in
`crates/core/src/generators/port.rs`. A test named here without a file is in
`crates/core/tests/transport.rs` for D1 to D11 and D17 to D20, and in `crates/core/tests/trip.rs`
for D12 to D16.

## Decisions

- **D1. The network is generated or authored and never stored.** Timetables, vehicles and seats
  are formulas of game time, as a resident's schedule is ([ADR 0009](0009-lazy-resident-schedules.md)).
  No query of them makes a fact, and a wait stores nothing of them:
  `after_a_wait_every_vehicle_is_where_its_timetable_puts_it_and_nothing_was_stepped` in
  `crates/core/tests/acceptance/b11_timetable.rs`. No generator makes a line yet.
- **D2. A `line` record is directly under a system or a body.** `crates/core/src/record.rs` has
  its fields. The loader refuses the following, after the merge unless said otherwise. The tests
  are in `crates/core/tests/packs.rs`:
  - fewer than two stops (`a_line_with_fewer_than_two_stops_is_reported`);
  - a stop that is no site of the setting (`a_stop_that_is_no_site_is_reported`);
  - no vehicle (`a_line_without_a_vehicle_is_reported`; implementer: the field takes no number
    below 1, so a pack is refused before the merge);
  - an ID that a body has (`a_line_with_the_id_of_a_body_is_reported`);
  - the path of a region of its body (#377; `a_line_with_the_path_of_a_region_is_reported`);
  - the ID of a `species` record, at that record
    ([ADR 0022](0022-life-wildlife-and-combat.md), W6;
    `a_species_is_under_a_body_that_can_have_wildlife`);
  - another place than directly under a system or a body
    (`a_line_is_directly_under_a_system_or_a_body`).

  So no line, authored or generated, has the path of a body, of a region of its body or of a
  `species` record. The loader holds this for the lines of packs. A port slot (`port-<k>`, D17)
  and a generated species (`species-<k>`, ADR 0022, W4) are directly under a body too. The
  loader refuses neither path for a line of a pack
  (`a_line_with_the_path_of_a_region_is_reported`), and no query of the core looks a port slot or
  a species up by its ID (read).

  A generated line has more to keep to, a rule for #295: it has a slot name of its own, used by
  no other generator under a body. It is in the `gen` layer, so at the slot of a port or of a
  generated species it would have the very same ID, not only the same path. No generator makes
  a line yet (D1), so nothing holds this rule, or the one above, for a generated line.
- **D3. The word is stop.** A station is a kind of body in `CONTEXT.md`.
- **D4. A line stays inside one system.** Between systems travel is by jump drive (`VISION.md`).
  - Implementer: a stop is under what its line is under, so that the stops of a line under a
    body are on that body: `a_stop_outside_what_the_line_is_under_is_reported` and
    `a_stop_in_another_system_is_reported` in `crates/core/tests/packs.rs`.
- **D5. The time between departures is the round trip divided by the vehicles,** so the fields
  cannot contradict each other. Departure `n` is `offset + n * headway` in whole time units.
  - Implementer: a vehicle goes from the first stop through to the last and back, and `minutes`
    is that of every leg. The headway is rounded up to whole time units, and a vehicle waits at
    the first stop for what that adds.
  - Implementer: departure `n` of the first stop is at `n` headways from the epoch, also for
    `n` below 0, and vehicle `n` modulo the number of vehicles makes it. So vehicle 0 leaves
    the first stop at the epoch. `offset` is how long a vehicle takes from there.
  - `a_vehicle_is_where_stepping_puts_it` and `what_leaves_a_stop_is_what_stepping_sees`
    compare the formulas with vehicles that are stepped. The rounding and the wait:
    `the_headway_is_rounded_up_and_a_vehicle_waits_at_the_first_stop`.
- **D6. A stop is at the centre of its site, and on the ground a vehicle is on the great circle
  between two stops** (`a_stop_is_at_the_centre_of_its_site` and
  `a_vehicle_goes_along_the_great_circle`).
  - Implementer: on a leg between two bodies a vehicle has no place on a ground, and is no
    entity. No flight is worked out yet: `between_two_bodies_a_vehicle_is_on_no_ground`.
  - Implementer: between two stops on opposite sides of a body the way is one of the shortest
    ones: `between_two_opposite_stops_a_vehicle_stays_on_the_ground` and
    `between_any_two_stops_a_vehicle_goes_a_shortest_way_on_the_ground`.
- **D7. The seats that are taken are a draw from a child seed of the line and the departure,**
  so that `capacity` means something without simulated passengers.
  - Implementer: a departure here is one vehicle leaving one stop, so the number can change at
    every stop. It is from none to all seats:
    `the_seats_taken_are_a_draw_for_the_line_and_the_departure`.
- **D8. A vehicle near the player is an entity in `Core::nearby`, with a slot under its line.**
  The slot comes from the number of the vehicle (AGENTS.md, rule 5):
  `a_vehicle_near_the_player_is_an_entity_under_its_line`.
  - Implementer: the line is its parent, and `Core::entity` and `Core::contents` give it too.
- **D9. In milestone 2 a generated network follows from the size of a settlement alone.** Wealth
  and owner do not exist before milestone 3. Residents do not commute over the network in
  milestone 2: that is part of the lives of NPCs, and the acceptance test of A6 would have to
  change.
- **D10. Implementer: bounds on what one query does.** A line has at most 1,000 vehicles
  (`a_line_with_more_than_1000_vehicles_is_reported` in `crates/core/tests/packs.rs`), and
  `Core::departures` gives at most 1,000 departures
  (`one_query_gives_at_most_1000_departures`).
- **D11. Implementer: the departures at a stop are in the order of their times, then of their
  lines, then of the stops that they go to**
  (`the_departures_of_all_lines_at_a_stop_are_one_list` and
  `two_that_leave_at_one_time_are_in_the_order_of_where_they_go`).
- **D12. Both flavours of fast travel get their route, time and cost from one plan,
  `Core::trip`** (`VISION.md`). It is a query: it moves nobody and stores nothing
  (`asking_for_a_trip_writes_no_fact_and_changes_no_state`).
  - It plans from where and when the player is, over the lines of their system, in walks and
    rides. The leg by ship comes with the Issue that brings the ship into trips.
  - It shows the fare, the fuel and the risk, never what happens on the way. A walk and a ride
    burn no fuel and have no risk. Implementer: the risk is in parts per thousand.
  - Implementer: a trip goes to a site, authored or generated
    (`what_is_no_site_of_the_world_is_refused` and
    `a_generated_site_is_one_to_go_to_until_a_pack_replaces_it`), on a generated body too (#379;
    `a_trip_between_two_sites_of_a_generated_body_is_a_walk` in `crates/core/tests/core_api.rs`).
- **D13. A walk is at the speed of the body** ([ADR 0008](0008-live-level-and-gravity.md), D5),
  and takes as long as the live level takes to step it, to within 2%
  (`a_walk_takes_as_long_as_stepping_it_does`). Implementer:
  - It is along the great circle on the reference sphere, so the height of the ground is left
    out: a plan needs no terrain along the way.
  - How high the player is does not matter, as it does not for the region that they are in
    (`a_player_in_the_air_sets_out_from_the_place_below`).
  - A time is rounded up to whole units. A way of at most 1 mm is none, for rounding alone
    (`a_player_who_is_there_already_has_no_leg_to_go`). No wider "at the stop" is made here:
    how near a player is to buy and to board is for the Issues of the ticket and of the ride.
- **D14. Implementer: a ride is on one vehicle to one side, for one fare,** however many stops
  it passes (`a_ride_is_one_leg_from_where_it_is_boarded_to_where_it_is_left`).
  - It is boarded at the first departure with a free seat. A departure with every seat taken
    is let go (`a_full_departure_is_let_go`): else the capacity of a line would mean nothing to
    a trip. The seats at the stops that the player rides past do not matter, as they are
    in the vehicle already.
  - A line without seats takes nobody (`a_line_without_seats_is_not_ridden`).
  - The search for a free seat ends at the latest arrival that a trip can have (D16; the
    `take_while` in `Core::trip`). No test reaches that end: a departure of a line with seats is
    full with a chance of at most one half (`seats_taken` in `transport.rs`).
- **D15. Of two trips the one that arrives earlier wins, then the one with the lower fare, then
  the one with fewer legs, then the one whose IDs come first.** Implementer: the IDs are, leg
  by leg, that of the line, a walk first, and then that of the site the leg goes to.
  - The search does not keep one best way for each stop. It drops a way only if another one to
    the same stop is no later, no dearer and of no more legs, and is cheaper, shorter or no later
    by its IDs (`Way::beats`). A way that is later at a stop but cheaper can take the same
    vehicle on, and then it is the better one
    (`a_later_way_to_a_stop_that_is_cheaper_wins_on_the_same_vehicle`, and its two neighbours
    for legs and IDs).
  - `the_plan_is_the_best_of_all_routes` compares it with a search that tries every route, and
    `equally_good_routes_give_one_answer_whatever_the_order_of_the_records` holds the order.
  - The same plan on both architectures: `trips_are_planned_as_recorded` in
    `crates/core/tests/determinism.rs`.
- **D16. Bounds on one plan.** A plan that breaks one is refused.
  - A trip arrives at most `MOST_WAIT`, 30 standard days, after it is asked for
    (`a_ride_that_arrives_after_the_longest_wait_is_refused`).
  - Implementer: the lines of the system that have seats name at most 128 stops, each as often
    as a line names it (`a_network_of_more_stops_than_the_most_is_refused`). This bounds the
    stops, the lines and the rides from a stop together.
  - Implementer: the search keeps at most 10,000 ways
    (`a_search_that_would_keep_more_ways_than_the_most_is_refused`). The bound on stops is not
    enough: with a quick dear line and a slow free one from each stop of a chain, the ways that
    no other beats double at every stop.
  - Rejected: one best way for each stop, which is cheap to search but gives a wrong fare
    (D15).
  - Neither bound counts the other sites of a body
    (`a_body_with_many_sites_gives_the_same_plan`). A plan looks up the stops of the lines and
    the site that it goes to (`Core::site_at`), and passes over all records of the setting once,
    to find the lines.

- **D17. A body has a short list of ports, the settlements where generated lines are to stop,
  and a generator `port` chooses them** (`Core::ports`). The network cannot be every settlement:
  at its chances the demo's planet has about 10 million, and one query reads at most 1,000
  regions. `port` makes no market and no settlement. For each slot `port-<k>` of a body it draws
  32 candidate regions from the slot's own child seed
  (`the_candidates_of_a_port_slot_come_from_its_own_child_seed`), and the core takes the first of
  them that has a settlement, authored or generated
  (`a_port_is_in_the_first_candidate_region_of_its_slot_that_has_a_settlement`).
  - The generator's output is the candidates alone. So a change of what is in a region, by the
    generator `region` or by a pack, is no new version of `port`.
  - Implementer: the editors' preview shows the candidates of each slot and says that it shows no
    ports (`a_preview_shows_what_the_core_makes_of_the_values_of_the_setting` in
    `crates/editors/tests/http.rs`).
  - A generated body has ports too (`a_generated_body_has_ports`).
  - At the demo's chances all 32 miss about once in 700,000. The slot then has no port
    (`a_slot_whose_candidates_have_no_settlement_has_no_port`), and a place with no stop has no
    transport, which `VISION.md` allows.
  - A port keeps the number of its slot, so a body can have ports and no `port-1`. What is to
    join ports to `port-1` has to say what it does then.
- **D18. Implementer: of two slots that come to one settlement the lower keeps it, and the higher
  has no port.** So no site is given twice, and no line between two ports has one stop twice
  (`of_two_slots_with_one_settlement_the_lower_keeps_it_and_the_higher_has_no_port`).
  - Rejected: the higher slot going on to its next candidate. Which site a slot takes would then
    depend on the slots before it.
  - The cost: on a body with few regions a slot can have no port although another region has a
    settlement that no port has.
- **D19. Implementer: of several settlements in a region a port takes the one whose ID comes
  first,** as the sites of a region are in the order of their paths, whoever made them
  (`of_several_settlements_in_a_region_a_port_takes_the_first_by_slot`).
- **D20. Implementer: a body has 4 port slots, or what `params.ports` of the `generator_params`
  record `port` says, and at most 31**
  (`a_count_of_port_slots_that_the_generator_refuses_does_not_load` in
  `crates/core/tests/packs.rs`).
  - 31 times 32 is 992 regions, the most slots whose candidates stay within what one query reads.
  - The default is small because of D16: lines with seats that join each port of a body to one
    of them name 6 stops with 4 ports, of the 128 that they may name in a whole system.

## The demo

`packs/demo/records/transport.toml` has one line, between Gantry Nine, where the player starts,
and The Margin (`the_demo_has_one_line_from_gantry_nine_to_the_margin` in
`crates/core/tests/packs.rs`). So a vehicle is at the start:
`the_authored_site_has_what_the_packs_put_there` in `crates/core/tests/core_api.rs`.

## What the acceptance test of B11 relies on

`crates/core/tests/acceptance/b11_timetable.rs` changes only by the owner's decision once it is
on `main`. It has a setting of its own, so the demo's line can change. It relies on:

- the fields of a line, site, body and player record;
- `Core::vehicle`, `Core::entity` (of a vehicle, and of a site, whose position is its centre),
  `Core::time`, `Core::setting`, `Core::facts`, `Core::state_hash`,
  `Core::schedule_evaluations`, the wait command and its bound `MOST_WAIT`;
- the terrain generator, for the height of the ground;
- D5 with its implementer's points, and D6: the great circle, and no place and no entity
  between two bodies;
- the ID of a vehicle: that of its line in the generated layer, with the slot
  `vehicle-<number>`, from 0.
