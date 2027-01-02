# Transport network and fast travel

`VISION.md` has one transport network that carries everyone, with lines, stations, vehicles,
timetables, fares and capacity, and fast travel over it. What it calls a station is a stop here
(D3). Later Issues of the network and of fast travel add their decisions to this record.

The research team made these decisions under AGENTS.md rule 12, D1 to D11 in #277, D12 to
D16 in #284, D17 to D20 in #289, D21 to D25 in #295, D26 to D30 in #285, D31 to D38 in
#293, D39 to D41 in #300 and D42 to D45 in #301. The points marked "implementer" were left open there and settled while building it.
#422 changed what D35 says of `Sleep`.
The words "line", "stop", "vehicle", "departure", "trip", "purse", "ticket" and "ride" are in
[CONTEXT.md](../../CONTEXT.md). The code is in `crates/core/src/transport.rs`, that of D12 to
D16 in `crates/core/src/trip.rs`, that of D39 to D41 in `command.rs`, and the generators of D17 and D21 in `port.rs` and `line.rs`
of `crates/core/src/generators/`. The rule of D42 is in `transport.rs`, and `market.rs` runs it in the macro
tick. A test named here without a file is in
`crates/core/tests/transport.rs` for D1 to D11, D17 to D23 and D26 to D38, and in
`crates/core/tests/trip.rs` for D12 to D16, D24, D25 and D39 to D41.

## Decisions

- **D1. The network is generated or authored and never stored.** Timetables, vehicles and seats
  are formulas of game time, as a resident's schedule is ([ADR 0009](0009-lazy-resident-schedules.md)).
  No query of them makes a fact, and a wait stores nothing of them but which lines are suspended
  (D42): `after_a_wait_every_vehicle_is_where_its_timetable_puts_it_and_nothing_was_stepped` in
  `crates/core/tests/acceptance/b11_timetable.rs`. The generator `line` makes the ground lines
  of D21.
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

  A generated line has more to keep to (#295): it has a slot name of its own, used by no other
  generator under a body. It is in the `gen` layer, so at the slot of a port or of a generated
  species it would have the very same ID, not only the same path. The generator `line` gives the
  line to `port-<k>` the slot `line-<k>` (D21;
  `each_port_is_joined_to_the_lowest_port_that_the_body_has`), which is no name of a region. The
  loader refuses a `species` record at `line-2` to `line-31`, the slots that a generated line can
  have (`a_species_with_the_path_of_a_generated_line_is_reported`).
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
  `a_vehicle_goes_along_the_great_circle`; between generated ports on a body of a pack,
  `a_vehicle_of_a_generated_line_of_an_authored_body_is_on_the_ground`).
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
  - Implementer: the line is its parent, and `Core::entity` and `Core::contents` give it too
    (between generated ports on a body of a pack,
    `a_vehicle_of_a_generated_line_of_an_authored_body_is_near_a_player_at_its_stop`).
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
    (`a_player_who_is_there_already_has_no_leg_to_go`). A plan has no wider "at the stop":
    it walks also from where a ticket is sold (D28).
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
  - Implementer: the lines of a plan that have seats name at most 128 stops, each as often as a
    line names it (`MOST_STOPS` in `crates/core/src/trip.rs`;
    `a_network_of_more_stops_than_the_most_is_refused`). They are those of the packs in the
    system and the generated ones of D24, but for the suspended ones (D43). This bounds the stops, the lines and the rides from a
    stop together.
  - Implementer: the search keeps at most 10,000 ways
    (`a_search_that_would_keep_more_ways_than_the_most_is_refused`). The bound on stops is not
    enough: with a quick dear line and a slow free one from each stop of a chain, the ways that
    no other beats double at every stop.
  - Rejected: one best way for each stop, which is cheap to search but gives a wrong fare
    (D15).
  - Neither bound counts the other sites of a body
    (`a_body_with_many_sites_gives_the_same_plan`). A plan looks up the stops of the lines and
    the site that it goes to (`World::site_with_id`), takes the height of the ground at each of
    them (D28), passes over all records of the setting
    once, to find the lines of the packs, and works out the ports of the bodies of D24.

- **D17. A body has a short list of ports, the settlements that generated lines join, and a
  generator `port` chooses them** (`Core::ports`). The network cannot be every settlement:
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
  - A generated body can have ports too (`a_generated_body_has_ports`). A harsh one has fewer
    settlements ([ADR 0019](0019-generated-systems.md), D21), so a slot of it misses more often,
    and one where nobody could live has no port.
  - On a body of a pack, at the demo's chances (`settlement` 0.1 in each of the 4 site slots of a
    region), all 32 miss about once in 700,000. The slot then has no port
    (`a_slot_whose_candidates_have_no_settlement_has_no_port`), and a place with no stop has no
    transport, which `VISION.md` allows.
  - A port keeps the number of its slot, so a body can have ports and no `port-1` (D21).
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
  - The default is small because of D16: the lines of D21 name 6 stops with 4 ports, which all
    count toward its bound.

- **D21. A generator `line`, version 1, joins each port of a body to the one with the lowest
  slot number that the body has,** which need not be `port-1` (D17)
  (`each_port_is_joined_to_the_lowest_port_that_the_body_has` and
  `a_body_without_port_1_joins_its_ports_to_the_lowest_one`). A body with one port or none has
  no line (`a_body_with_one_port_or_none_has_no_line`). So a line follows from its own two ports,
  one of them the lowest (`a_line_does_not_depend_on_any_other_port_than_its_own_and_the_lowest`).
  - It takes the ports, each with its direction and its number of buildings, as parameters, as
    `resident` takes the buildings of `site` ([ADR 0003](0003-path-ids-generators-and-world-scale.md),
    D8), and does not run `site` or `port` itself, for the reason given there.
  - Implementer: the line to `port-<k>` has the slot `line-<k>`, under the body, which keeps the
    rule of D2.
  - Rejected: joining each port to each other one, which names far more stops (D16).
- **D22. Implementer: the kind of a line follows from the distance along the ground and, on a
  short line, from the buildings of its two ports; between larger settlements the generator aims
  at departures that are no farther apart; its seats grow with the buildings and its fare with
  the distance.** The numbers are the constants of `generators/line.rs`, and
  `the_kind_times_vehicles_seats_and_fare_of_a_line_follow_from_the_sizes_and_the_distance` holds
  them. A generated line has a bound on its vehicles below that of D10, so that a query that
  looks at each ends soon. Wealth and owner come in milestone 3, with a new version (D9).
  - The aim (`DAY_MINUTES` over the buildings of the two ports, not under `LEAST_HEADWAY`) is
    the longest time between departures that the generator chooses the number of vehicles for. A
    line has whole vehicles, one or more, and its departures follow from the round trip and their
    number (D5). So they can be much closer than the aim, and are not always closer between
    larger settlements, as where the buildings make a bus into a slower tram. They are farther
    apart than the aim only where the bound on vehicles bites.
  - The seats and the fare are `params.seats` and `params.fare` of the `generator_params` record
    `line` (`the_packs_set_the_seats_and_the_fare_of_generated_lines` in
    `crates/core/tests/packs.rs`). Their meaning and defaults are on `LineParams`.
  - The editors' preview shows the lines that a game of a seed has on a body
    (`a_preview_shows_what_the_core_makes_of_the_values_of_the_setting` in
    `crates/editors/tests/http.rs`).
  - A setting lists the kinds that `line` makes among those of its entities
    ([ADR 0018](0018-assets-of-milestone-2.md), D7), for every setting
    (`every_kind_of_a_generated_line_is_a_kind_of_the_setting`).
- **D23. Generated lines are computed from the layers below and never stored, and every query of
  a line and the trip plan take them as they take those of packs** (D1;
  `every_query_of_a_line_gives_a_generated_one` and
  `a_generated_body_has_lines_between_its_ports`). A `line` record of a pack at the path of a
  generated line replaces it, as a whole, and the others stay
  (`an_authored_line_replaces_the_generated_one_at_its_path` in `crates/core/tests/packs.rs`).
  - Implementer (#410): a `Core` keeps the generated lines of one body, the one whose lines were
    made last, and makes those of a body again only after those of another were made
    (`the_lines_of_a_body_are_made_once_until_those_of_another_are_asked_for` and
    `the_lines_of_two_bodies_asked_for_in_turn_are_those_that_a_fresh_core_gives`). Where a
    generator fails for a body, nothing is kept of it, the kept lines stay, and the next query of
    that body tries again (`a_body_whose_lines_fail_is_not_kept`). Before, each query of a
    generated line made them, and the client makes many for one body. They follow from the
    setting, the generators and the seed of the core and from the body, through its environment
    too ([ADR 0019](0019-generated-systems.md), D21), and a core changes none of the first three
    (read). So nothing makes the kept lines stale, and no save has them. The PR of #410 has the
    measured times.
  - One body is enough while what the client asks is about the body that the player is on: a
    generated line stays on its body (D24), and no line of the demo joins two (read). Who asks for
    two bodies in turn makes the lines again each time, as each query did before. `Core::trip` does
    that for a goal on another body of the system, and for any goal where a line of a pack that has
    seats and runs joins two of its bodies, as its plan takes the generated lines of each (D24; read,
    `trip.rs`).
    Ferries (#305) would join the bodies of a system: the Issue that builds them looks at this
    number again.
  - Rejected: making only the lines near the player. Every line of a body joins the port of the
    lowest slot (D21), so at that port it saves nothing.
  - The stops are not kept: a query that needs one looks it up again, which costs little beside
    what making the lines did.
- **D24. Implementer: a plan has the generated lines of the bodies that it can ride on:** the
  one where the player is, the one that the trip goes to, and those that a line with seats of a
  pack, which is not suspended (D43), joins to another body. A generated line stays on its body, so no line of another body can
  take the player anywhere. Tests:
  `generated_lines_count_on_each_body_that_a_line_can_take_the_player_to`,
  `generated_lines_of_another_system_count_for_nothing` and
  `generated_lines_count_toward_the_most_stops`.
  - They count toward the bound of D16. Without a line of a pack at most two bodies count, which
    stays under it at the most ports of D20. Where lines of packs join many settled bodies the
    plan is refused, with the reason
    (`a_system_of_many_settled_bodies_in_a_row_is_refused_with_the_reason`).
  - Rejected: every body of the system, which costs more and reaches the bound at bodies that
    the trip cannot use.
- **D25. Implementer: D15 holds for generated lines, also where the order of the IDs is not that
  of the slot numbers**
  (`of_two_generated_lines_that_are_as_good_the_one_whose_id_comes_first_is_ridden`).

- **D26. The player has money, in the smallest unit, and a purse.** It is what the `player`
  record says (`money`, none if left out) until a fact changes it
  (`the_player_has_the_money_of_their_record`). From then on the save has it, in a line `purse`
  with the ticket that the player holds, if any
  ([ADR 0006](0006-save-format.md), D5). The line is planned whole: a ride takes the ticket
  out of it (D33), and a sale is to change the balance, with no other field.
  - Implementer: a fare of nothing writes the line too, as it gives a ticket
    (`a_ticket_for_nothing_is_saved` in `crates/core/tests/saves.rs`). The balance is a 64-bit
    number, so that sales can take it past what one record gives.
  - Implementer: the money at the start is that of the setting's `player` record, also for a
    save whose player has another ID, as a game has one player
    (`a_changed_world_changes_no_money_that_the_save_has` there).
- **D27. `Command::BuyTicket { line, to }` sells a ticket for one ride on a line to one of its
  stops, at the fare that the core gives for the line then, and one ticket is held at a time.**
  The fact `bought` holds the line, the stop, the price and the balance after it, so that a load
  asks no record for them (`a_ticket_takes_the_fare_and_is_held`,
  `a_trade_conserves_money`). Generated lines sell tickets as those of packs do
  (`a_ticket_for_a_generated_line_of_an_authored_body_costs_its_fare` and
  `a_ticket_for_a_generated_line_of_a_generated_body_costs_its_fare`).
  - The demo's player starts with much money (`the_demo_player_can_buy_a_ticket_where_they_start`),
    as milestone 2 has no trading to earn it by. That comes with milestone 3.
- **D28. A ticket is sold to a player at a stop of the line: within `STOP_REACH` of the centre of
  its site,** the distance at which an anomaly is used
  (`a_ticket_is_sold_within_5_m_of_the_centre_of_a_stop_and_not_farther`). `Board` takes the
  same distance (D31). The trip planner walks from where a ticket is sold, as before (D13): the
  demo's player starts within this distance of the first stop, and the first plan of the demo
  still walks there and misses the departure at time 0.
  - But it plans no ride that a sale would refuse for this distance (#300): none to a stop whose
    centre on the ground is within `STOP_REACH` of that of the stop where the ride would be
    boarded. Where the walk speed is low such a ride would arrive before the walk
    (`a_trip_plans_no_ride_to_a_stop_within_reach_of_where_it_is_boarded`).
- **D29. A refused purchase changes nothing.** It is refused if the player holds a ticket of a
  line that runs (D44), the line is suspended (D43), the
  game has no such line, the stop is none of the line's, the player is at no stop of it, or has
  less than the fare (`what_cannot_be_bought_is_refused_and_changes_nothing`,
  `a_ticket_is_sold_to_whoever_has_the_fare`). Implementer, as a ticket would be of no use:
  - aboard the ship, which is in the air (`no_ticket_is_sold_aboard_the_ship`);
  - to a stop that the player is at, also where they are at two stops of the line at once
    (`of_two_stops_within_reach_neither_is_a_destination`);
  - for a line without seats (D14).
- **D30. Implementer: a ticket to a stop on another body is sold**
  (`a_ticket_to_a_stop_on_another_body_is_sold`). A ride stays on a body (D34), so such a
  ticket is of no use until a ride goes between bodies (#305), and no other can be bought while
  it is held and its line runs (D44).

- **D31. `Command::Board` works at any time at a stop of the ticket's line, while it runs.** It
  lets time pass, as a wait does, to the first departure from now on, now included, that goes
  towards the ticket's destination with a free seat, and boards exactly then, where no tick of the
  wait suspends the line (D43)
  (`board_lets_time_pass_to_the_departure_and_boards_there`,
  `board_makes_no_wait_where_the_departure_is_now`). A vehicle that is full or goes the other way
  is let go (`a_full_departure_is_let_go_and_the_next_one_with_a_free_seat_taken`,
  `a_ride_takes_the_vehicle_that_goes_towards_its_destination`). Waiting to that departure first
  and boarding then gives the same facts
  (`waiting_to_the_departure_and_boarding_is_as_boarding_alone`). No vehicle of a line that runs
  stays at a stop to be boarded, and the timetable is that of D5.
  - A window in which a vehicle could be boarded would be a few seconds of play, which nobody
    who waits with the key would hit.
  - Rejected: a stay at each stop, which changes the timetable that the acceptance test of B11
    holds; and boarding early with the fact at once, which binds the player to a ride that has
    not begun.
  - What would change it: vehicles that visibly stand at their stops, which the owner would have
    to want, as it changes that test. `Board` works with it.
- **D32. One function chooses the departure for `Board` and for the trip plan** (`first_free` in
  `transport.rs`; `a_trip_takes_the_departure_that_board_would`). Implementer: where a line
  names a stop twice and two of its departures lead to the destination, `Board` takes the earlier
  one (`of_two_departures_to_the_destination_the_earlier_one_is_taken`).
- **D33. The fact `boarded`, made at the departure, holds the line, the vehicle, the
  destination, the time of arrival and the place of arrival,** and uses up the ticket. The fact
  `arrived` is the player's too and holds nothing: the place is in `boarded`. A save has these
  facts and no line of the ride, and the state hash has the ride only while there is one, as with
  an open consult ([ADR 0006](0006-save-format.md), D5).
- **D34. What `Board` refuses, and each refusal changes nothing**
  (`what_cannot_be_boarded_is_refused_and_changes_nothing`, and for a dead player
  `a_death_on_the_way_makes_no_arrival`): a dead player; one who rides
  already or is aboard the ship; no ticket; no stop of the line within `STOP_REACH`; the
  destination within it; no departure with a free seat at most `MOST_WAIT` away
  (`a_departure_is_taken_within_the_longest_wait_and_not_later`); a suspended line (D43); a ride with a leg between two
  bodies (`a_leg_between_two_bodies_is_not_ridden`); and, where the packs have changed since the
  ticket was bought, a line or stop that is gone, or a line without seats
  (`each_call_has_an_answer_on_a_ride_in_a_changed_world` in `crates/core/tests/saves.rs`). A
  player who dies in the wait boards nothing (`a_death_in_the_wait_boards_nothing`).
  - `Core::boarding` gives the departure and the arrival that `Board` would give now, or why it
    refuses, without looking ahead to a tick of the wait that suspends the line (D43), and
    `Core::ride` the ride with the place of the vehicle, which is the player's.
- **D35. What the player cannot do on a ride is refused with `Riding`**
  (`what_a_rider_cannot_do_is_refused_and_changes_nothing`):

  | Command | On a ride | Why |
  | --- | --- | --- |
  | `Teleport`, `UseAnomaly` | refused | it would leave the vehicle and the ride behind |
  | `Take`, `Drop`, a throw | refused | there is no state for a thing on a moving vehicle |
  | an attack ([ADR 0022](0022-life-wildlife-and-combat.md), C1) | refused | as for a throw: a player on a ride makes no kill (C5 there) |
  | `ConsultNarrator`, `BuyTicket` | refused | the player is on their way, and deals with no market or stop |
  | `TakeOff`, `Refit` | refused | the ship is not on the vehicle (`a_load_refuses_a_refit_on_a_ride` holds that of `Refit`) |
  | `Board` | refused | they ride already |
  | `Travel` | refused | its walks end in a `Teleport` and its rides start with a `BuyTicket` (D39) |
  | `JumpTo`, `Land` | `NotAboard` | they are for the player aboard, and a ride is on foot |
  | `Wait` | works | it is how the ride is skipped |
  | `Sleep` | ends before the arrival, refused where that leaves too little time (below) | `VISION.md` has the player sleep in their seat |
  | `Use` | works | the item is with the player |

  Walking, hopping and the flight input move nobody on a ride, and `Core::pump` gives an open
  consult its answer as anywhere (`a_consult_gets_its_answer_on_a_ride`). An item that was thrown
  before the boarding flies on and lands
  (`a_rider_uses_what_they_carry_and_what_they_threw_before_comes_down`). A command that a later Issue adds says here what a ride does to it.

  A sleep on a ride (#422) is a wait and its `slept`, as anywhere, with no fact or field of its
  own.
  - It is as long as asked, but ends one time unit before the arrival at the latest, so the player
    wakes in their seat and the next wait or live step makes the arrival
    (`a_sleep_on_a_ride_that_ends_before_the_arrival_is_as_long_as_asked`,
    `a_sleep_on_a_ride_ends_just_before_the_arrival`).
  - One that asks for less than the shortest sleep
    ([ADR 0022](0022-life-wildlife-and-combat.md), D9) is `SleepTooShort`, as on foot. One that
    the arrival leaves less than that for is `Riding`
    (`a_sleep_on_a_ride_needs_the_shortest_sleep_before_the_arrival`).
  - The harm, and a death, are those of any wait on a ride (D36; ADR 0022, E3 and E5):
    `a_death_in_a_sleep_on_a_ride_writes_no_sleep` and
    `a_sleep_on_a_ride_writes_a_changed_harm_first`.
  - A load and a replay take `slept` on a ride as on foot, behind its wait
    (`a_load_refuses_a_ride_that_cannot_be` and `a_replay_refuses_a_ride_that_cannot_be` in
    `crates/core/tests/saves.rs`). Once the clock has reached the arrival a load refuses it, as
    every fact but `arrived` (`a_load_refuses_a_ride_that_cannot_be`).
  - Rejected: the arrival ending the sleep at its own time unit, as `slept` and `arrived` would
    share a time and a load and a replay would need an exception; and sleeping on at the stop,
    which is not in the seat.
- **D36. A ride moves nobody in the log.** A live step on it only passes time, so its commit is a
  wait and no move. Where the player is follows from the timetable and the game time (D1,
  `a_live_step_on_a_ride_only_passes_time_and_moves_the_player_with_the_vehicle`), and is never
  stored: the stored place stays that of the boarding until the arrival. Where the world no
  longer has the line or the vehicle, the player stays there until they arrive.
  - The harm on a ride is that of the body, less what carried items keep off. What stands on the
    way protects nobody (`a_rider_takes_the_harm_of_the_body_also_in_a_building`), else stepping
    and waiting would differ. A player who dies on the way does not arrive
    (`a_death_on_the_way_makes_no_arrival`).
- **D37. The arrival splits the time that passes over it:** a wait, the ticks, `arrived`, a wait
  (`a_wait_over_the_arrival_is_split_there`). A live step can pass the arrival by up to 23 time
  units, as it can pass a macro tick ([ADR 0010](0010-macro-tick-and-market.md)), and makes the
  same facts (`a_live_step_that_passes_the_arrival_makes_it`). So `arrived` is at the time of the
  timetable. A tick of that time comes before it
  (`the_ticks_of_an_hour_come_before_the_arrival_at_it`), and so does the fallback of a consult
  with that deadline (`an_open_consult_ends_at_its_deadline_on_a_ride`).
  - Implementer: what harms the player changes at the arrival, also for a step that passes it
    (`a_rider_who_arrives_just_in_time_lives_and_the_wait_goes_on`,
    `a_ride_harms_the_same_whether_the_player_waits_or_steps`).
- **D38. A trip that is asked for on a ride is planned as on foot from where the vehicle is.**
  Implementer (`a_trip_asked_on_a_ride_is_planned_from_the_vehicle`): the Issue that needs
  another answer decides it.

- **D39. `Command::Travel { to }`, the sim-first flavour of fast travel, is a composition** of
  the commands that a player gives for the trip that `Core::trip` plans (D12). It adds no fact
  of its own and no kind of save line, so replay and load need nothing new.
  - For a walk of the plan: a wait of its time, then a teleport to the centre of the site. A walk
    of no time, to a site at the same place, is the teleport alone
    (`a_walk_of_no_time_is_no_wait`).
  - For a ride: `BuyTicket`, `Board` and a wait to the arrival.
  - Each is a command as the player's own, with the `endured` that it writes
    ([ADR 0022](0022-life-wildlife-and-combat.md), E3). So, but for a walk that starts in a
    building (D41), `Travel` and the trip by hand say the same and leave the same game:
    `travel_leaves_the_game_of_the_trip_by_hand`,
    `travel_rides_a_generated_line_to_a_generated_site_as_by_hand`, and B13 in
    `crates/core/tests/acceptance/b13_one_universe.rs`. The macro ticks of its time run as in
    any wait (`the_macro_ticks_that_a_trip_covers_run_in_order`).
  - Which flavour the player picked is the client's configuration, not state of the game: both
    leave the same facts, so no save needs the choice and nothing in the core reads it. A
    client is to offer `Travel` only where the player picked sim-first.
  - Implementer: `Board` takes the earliest departure (D32), the plan the earliest arrival
    (D15), and these can differ where a line names a stop twice, or has two stops within
    `STOP_REACH` of one place. Where `Board` would leave before the plan's departure,
    `Travel` waits to that one and boards then
    (`travel_waits_to_the_departure_of_the_plan_where_board_would_take_an_earlier_one`).
    Elsewhere `Board` waits by itself (D31).
- **D40. A trip that `Travel` refuses changes nothing:** every refusal comes before the first of
  its commands.
  - A dead player, one on a ride, and one aboard the ship, until the ship is in trips (#313)
    (`a_trip_is_refused_aboard_on_a_ride_and_to_the_dead`).
  - What the plan refuses, as `CommandError::Trip`
    (`a_trip_that_the_plan_refuses_is_refused_with_its_reason`), and a plan without a leg, as
    `AtDestination` (`a_trip_to_where_the_player_is_is_refused`).
  - A held ticket is used for the first ride, and its fare is not paid again, if it is for that
    line and stop (`a_held_ticket_for_the_first_ride_is_used_and_not_paid_again`). Any other
    ticket of a line that runs (D44) is `TicketHeld` for a trip that rides
    (`a_held_ticket_for_another_ride_refuses_a_trip_that_rides`). A trip that only walks keeps
    it (`a_trip_that_only_walks_keeps_the_ticket`).
  - The fares of all rides together are more than the player has: `NotEnoughMoney`, with the
    line at which the money runs out, also where the player would die before that ride
    (`a_trip_that_costs_more_than_the_player_has_is_refused_before_it_starts`).
  - What `BuyTicket` or `Board` would refuse a ride of the plan for. `Core::foresee` asks their
    code for the place and the time at which the plan has the player there. Only the ticket in
    the way and the money are counted there, as they hang on the rides before. Today a ride of a
    plan can be refused with:
    - `BetweenBodies`: the plan can ride over a stop on another body, which `Board` does not
      until #305, also where `Board` has a later ride that stays on the body
      (`a_trip_whose_ride_board_refuses_is_refused_before_it_starts`,
      `a_trip_whose_ride_board_would_make_later_than_planned_is_refused`).
    - `NotAtStop`: a plan sets out from below a player in the air (D13), and no ticket is sold
      up there (`a_trip_that_starts_with_a_ride_is_refused_above_the_stop_as_the_ticket_is`).
  - The check reads the world as it is before the trip. What a macro tick changes on the way does
    not refuse the trip: D45 says what `Travel` does then.
- **D41. On the way.**
  - A death ends the trip there, and the command answers `Ok` with the events so far, as `Board`
    does for one in its wait (D34). A walk is a wait and then a teleport, so a player who dies in
    it is where they set out (`a_trip_ends_where_the_player_dies`).
  - A walk has the harm of the body, less what carried items keep off, as a ride has (D36): a
    building at its start does not protect, or a wait there would protect for the whole way. The
    facts are those of a player who steps out of the building, waits and is then there. The wait
    for a vehicle is a wait where the player stands, and a building protects there as it does for
    `Board` (`a_building_does_not_protect_the_walk_of_a_trip`).

- **D42. A line that a market supplies is suspended while the market has no stock (#301).** The
  `line` record can name the market in `supplied_by`; a line without the field always runs. Only a
  tick suspends a line (`run_ticks` in `crates/core/src/market.rs`), so one whose market starts
  with no stock runs until the first. The
  loader refuses a value that is no market of the setting
  (`a_line_that_no_market_of_the_setting_supplies_is_reported` in `crates/core/tests/packs.rs`).
  - The rule `transport` runs in each macro tick after the rule `market`
    ([ADR 0010](0010-macro-tick-and-market.md), D2). Its fact `lines` names the lines that it
    suspended or let run again (B15 in `crates/core/tests/acceptance/b15_shortage.rs`), and a tick
    that changes none writes none
    (`a_line_whose_market_no_tick_changes_runs_by_the_stock_that_it_starts_with` in
    `crates/core/tests/transport.rs`). The suspended lines are state: the save has them
    ([ADR 0006](0006-save-format.md)) and the state hash covers them.
  - Implementer: a suspended line whose record no longer names a market runs again at the next
    tick, and one that no pack has keeps its state, as a market does (ADR 0010, P10)
    (`a_line_that_no_market_supplies_any_more_runs_again_at_the_next_tick` in
    `crates/core/tests/saves.rs`).
  - A generated line has no record and so no market that supplies it.
  - Implementer: that a line is suspended is no part of the lines that a core keeps (D23), so each
    query asks the state for it
    (`a_line_stops_and_runs_again_beside_the_generated_lines_that_a_core_keeps` in
    `crates/core/tests/transport.rs`).
- **D43. A suspended line takes nobody.** It has no departure and no trip plan rides it, and
  `BuyTicket`, `Core::boarding` and `Board` refuse it as `LineSuspended`. `Core::line` and
  `Core::lines_at` still give it. Where a tick of the wait of `Board` suspends the line, the
  player stays on foot with the ticket
  (`board_leaves_the_player_on_foot_where_a_tick_of_its_wait_suspends_the_line` in
  `crates/core/tests/trip.rs`), and a rider arrives
  (`a_rider_arrives_where_their_line_is_suspended_on_the_way` there).
  - Implementer: a vehicle on its way finishes its run, from one end of the line to the other, and
    starts none from the suspension on. It stays at that end, and stays an entity
    (`a_vehicle_of_a_suspended_line_finishes_its_run_and_stays_at_that_end` in
    `crates/core/tests/transport.rs`).
  - Left to later Issues: the risk of a ride, a ride that ends early and a place between stops
    (#309), and the legs of a ship (#313).
- **D44. A held ticket of a suspended line stops no other purchase.** The new ticket takes its
  place, and the fare of the old one is not paid back
  (`a_ticket_of_a_suspended_line_stops_no_other_and_is_not_paid_back` in
  `crates/core/tests/trip.rs`). Else a player who holds a ticket of a line that stays suspended
  could ride no other line.
- **D45. A trip whose line is suspended on the way ends where it would board that line.** `Travel`
  answers `Ok` with the events so far, and makes no new plan from there. A ride under way goes on
  to its arrival (D43). The tests are in `crates/core/tests/trip.rs`:
  `travel_ends_where_it_would_board_a_line_that_was_suspended_on_the_way`,
  `travel_ends_where_a_tick_of_the_wait_of_board_suspends_the_line` and
  `travel_ends_where_a_tick_of_its_wait_to_a_departure_suspends_the_line`.
  - Implementer: it ends in the same way where the player holds a ticket of a suspended line that
    runs again on the way, as that ticket is then in the way of the ride
    (`travel_ends_where_the_line_of_a_held_ticket_runs_again_on_the_way`).

## The demo

The ports of the demo have generated lines too. `packs/demo/records/transport.toml`
has one line, between Gantry Nine, where the player starts,
and The Margin (`the_demo_has_one_line_from_gantry_nine_to_the_margin` in
`crates/core/tests/packs.rs`). So a vehicle is at the start:
`the_authored_site_has_what_the_packs_put_there` in `crates/core/tests/core_api.rs`.
The market of Gantry Nine supplies that line (D42;
`the_market_of_gantry_nine_supplies_the_line_of_the_demo` in `crates/core/tests/packs.rs`). So the
line stops once that market is dry ([ADR 0010](0010-macro-tick-and-market.md)), and runs again
when news of the narrator, or its fallback, lets the market make more than it uses.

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

## What the acceptance test of B14 relies on

`crates/core/tests/acceptance/b14_generated_network.rs` changes only by the owner's decision
once it is on `main`. It has a setting of its own: a planet with regions, and no line,
settlement or ship of a pack. It relies on:

- `Core::ports`, `Core::departures`, `Core::line`, `Core::trip`, `Core::entity` of a site, whose
  position is its centre, the teleport command, `Core::save` and `Core::facts`;
- the layer `gen` for the ID of a generated line;
- each port being a stop of a generated line that goes to another port. It asserts no kind,
  number, slot or shape of the lines;
- with its seed and the defaults of the generators, two ports or more, the first and the last
  of them far enough apart that a ride arrives before a walk, so that the plan between them
  rides a generated line. A ship that the autopilot flies (#313) is not in its setting.

## What the acceptance test of B12 relies on

`crates/core/tests/acceptance/b12_ride.rs` changes only by the owner's decision once it is on
`main`. Its setting is that of the sample save with a ride
(`crates/core/tests/fixtures/saves/v1-ride/`), whose files do not change
([ADR 0006](0006-save-format.md), D15): a moon that harms nobody, a line of three stops, and no
market and no ship. It relies on:

- the fields of a line, site, body and player record;
- `Core::line`, `Core::departures`, `Core::entity` of a site, `Core::money`, `Core::ticket`,
  `Core::ride`, `Core::player`, `Core::time`, `Core::step`, `Core::save`, `Core::load`,
  `Core::replay` and `Core::state_hash`;
- the commands `Teleport`, `BuyTicket`, `Wait` and `Board`, with `STOP_REACH`;
- an arrival at the departure plus `minutes` for each leg, which live steps reach exactly, and a
  player who is within `STOP_REACH` of the centre of the destination then;
- a line with the fields it has today running to its timetable: a later Issue that lets a line
  stop, or a ride end early, does so for a line that asks for it.

It takes a departure with a free seat from `Core::departures`, waits to it and boards exactly
then, and asserts nothing about boarding before or after a departure.

## What the acceptance test of B13 relies on

`crates/core/tests/acceptance/b13_one_universe.rs` changes only by the owner's decision once it
is on `main`. It has a setting of its own, `crates/core/tests/fixtures/travel/`: one body that
harms nobody, two lines of packs, a market and no ship, and the `region` parameter `settlement`
at 0, so that no body has a port or a generated line. It relies on:

- the fields of a line, site, body, player, market, item kind and `generator_params` record;
- `Core::trip`, whose plan from the first site to the goal is a walk, a ride, a walk and a ride,
  with the `line`, `to`, `departure` and `arrival` of each leg and the fare of the trip;
- the commands `Travel`, `Teleport`, `Wait`, `BuyTicket` and `Board`, where `Board` alone takes
  the departure of the plan, and `Core::ride`;
- `Core::entity` of a site, whose position is its centre, `Core::time`, `Core::player`,
  `Core::money`, `Core::ticket`, `Core::market`, `Core::facts`, with the line in the fact
  `boarded`, and `Core::state_hash`;
- a line with the fields it has today running to its timetable: a later Issue that lets a line
  stop, or a ride end early, does so for a line that asks for it.

It asserts nothing about a trip from aboard, about risk, or about a ride that ends early.

## What the acceptance test of B15 relies on

`crates/core/tests/acceptance/b15_shortage.rs` changes only by the owner's decision once it is on
`main`. Its setting is that of the sample save with lines
(`crates/core/tests/fixtures/saves/v1-lines/`), whose files do not change
([ADR 0006](0006-save-format.md), D15): a moon that harms nobody, a line that a market supplies, a
slower way round it, no ship, and no settlement. It relies on:

- the market formulas ([ADR 0010](0010-macro-tick-and-market.md), P7), a tick at every whole hour
  (D1 there), and one shift of the narrator for a market in a standard day
  ([ADR 0011](0011-narrator-interface.md), D3);
- the fields of a line, site, body, player, market, narrator prompt and `generator_params` record,
  with `supplied_by` (D42);
- `Core::departures`, `Core::trip`, `Core::entity` of a site, whose position is its centre,
  `Core::market`, `Core::money`, `Core::ticket`, `Core::ride`, `Core::player`, `Core::time`,
  `Core::macro_ticks`, `Core::facts`, `Core::set_provider` and `Core::pump`, with `STOP_REACH`;
- the commands `Teleport`, `Wait`, `BuyTicket`, `Board` and `ConsultNarrator`, and a recorded
  provider ([ADR 0011](0011-narrator-interface.md)) whose news of the market changes its use;
- the fact `lines` with the cause `rule: transport`, and `CommandError::LineSuspended`.

It asserts nothing about where the vehicles of a suspended line are, nor about who is on one.
