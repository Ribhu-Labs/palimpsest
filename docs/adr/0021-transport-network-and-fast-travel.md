# Transport network and fast travel

`VISION.md` has one transport network that carries everyone, with lines, stations, vehicles,
timetables, fares and capacity, and fast travel over it. What it calls a station is a stop here
(D3). Later Issues of the network and of fast travel add their decisions to this record.

The research team made these decisions under AGENTS.md rule 12 in #277. The points marked
"implementer" were left open there and settled while building it. The words "line", "stop",
"vehicle" and "departure" are in [CONTEXT.md](../../CONTEXT.md). The code is in
`crates/core/src/transport.rs`. A test named here without a file is in
`crates/core/tests/transport.rs`.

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
  - another place than directly under a system or a body
    (`a_line_is_directly_under_a_system_or_a_body`).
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
