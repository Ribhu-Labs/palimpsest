# Life, wildlife and combat

`VISION.md` has life systems that are driven by the environment of the body they are on. A body
had none. So a `body` record can now give one. Later Issues of life, wildlife and combat add their
decisions here.

The research team made these decisions under AGENTS.md rule 12 in #271, and left the units and
ranges of `radiation` and `toxicity` to the implementer. The points marked "implementer" were
settled while building it.

## The environment of a body

- **D1. A `body` record has an optional table `environment`** with `pressure`, `oxygen`,
  `temperature`, `radiation` and `toxicity`. It merges as every table of a record does
  ([ADR 0004](0004-content-pack-format.md), D5):
  `a_game_gives_the_environment_of_a_body_as_the_packs_merge_it` in `crates/core/tests/packs.rs`.
  - Implementer: after the merge a body has all five or none. A value that no pack set would have
    to be made up. `a_setting_needs_every_required_field_and_no_other` in
    `crates/core/tests/packs.rs`.
- **D2. A body without the table is harmless,** so a world without the fields behaves as it did.
- **D3. The demo's planet and moon, Tannerow and Pellerby, get none.** The acceptance test of A3
  visits both and fails on any fact but a move and a wait (`of_visits` in
  `crates/core/tests/acceptance/a3_bounded_saves.rs`), so a hazard there would need the owner.
  Hazards are for other bodies.
- **D4. One public type, `Environment` in `crates/core/src/environment.rs`,** is what
  `Core::environment` gives, and what the generator of systems is to output for a generated body.
  So the fields are agreed before that generator has a version 1. The type is not a field of
  `generators::Body`, which the generators `terrain` and `region` take as an input, and the hashes
  in golden data cover inputs ([ADR 0003](0003-path-ids-generators-and-world-scale.md), D9 and
  D10).
  - Implementer: it is a plain struct, as what the generators output is, so that one can make it.
- **D5. Units and ranges.**

  | Field | Meaning and unit | Range |
  | --- | --- | --- |
  | `pressure` | at the surface, in Pa | 0 to 1.0e9 |
  | `oxygen` | the share of the gas at the surface that is oxygen, by volume | 0 to 1 |
  | `temperature` | the mean at the surface, in K | 0 to 1.0e5 |
  | `radiation` | the dose rate at the surface, in Sv/h | 0 to 1.0e3 |
  | `toxicity` | no unit: 0 is not toxic, 1 the most | 0 to 1 |

  - The meaning and unit of `pressure`, `oxygen` and `temperature` are those of #271. Implementer:
    the rest of the table.
  - Implementer: the upper ends of `pressure`, `temperature` and `radiation` are far above what a
    place where somebody stands needs, and a higher limit later refuses no pack that loads today.
  - Implementer: `radiation` is a dose rate, not a grade from 0 to 1, so that what protects
    against it can be given in the same unit. `toxicity` is a grade, because no substances exist
    that a concentration could be of. What each value does to a player is in E1.
  - The ranges are in `crates/core/src/record.rs`, and `every_field_takes_its_values_and_refuses_others`
    in `crates/core/tests/packs.rs` tries their ends.

No fact, save or generator version changes with this. There is no field for a biome: research
left that to the generator of species (#271, Open questions).

## The condition of the player

Research made D6 to D10 in #278 under AGENTS.md rule 12. Unless said, the tests named here are in
`crates/core/tests/life.rs`.

- **D6. Hunger, thirst and fatigue are pure functions of the game time** since the last fact of
  eating, drinking or sleeping. `Core::condition` gives them with health and its ceiling, as whole
  numbers. Nothing is stored per hour, and the condition is computed and never stored:
  `lazy_equals_stepped`, `split_waits`, `what_a_sleep_mends_is_not_stored`.
- **D7. Needs weaken and never kill.** They lower the ceiling of health down to a floor. An
  acceptance test of A2 waits 30 days and never eats
  (`crates/core/tests/acceptance/a2_persistence.rs`). That the game plays on after that:
  `after_thirty_days_without_food_or_water_every_command_of_milestone_1_works`.
  - Implementer: health does not come back with the ceiling. Medicine and sleep mend it
    (`a_use_sets_only_what_it_gives`, `medicine_and_sleep_mend_health_up_to_the_ceiling`).
- **D8. A use is a command and a fact of the player.** The item that was used up is a new kind of
  entity line, `used`, under its ID, so no kind of line that there was gains a field and the save
  stays format 1:
  `a_used_item_is_gone_and_the_use_is_a_fact_of_the_player`.
  - Implementer: the fact has what the item gave, so that a change of a pack changes no old fact
    (`a_load_takes_what_a_use_gave_from_its_fact`).
  - Implementer: the state hash covers the used items, as it covers those that are not used up
    (`the_state_hash_covers_the_used_items`).
- **D9. The game clock still moves only by a wait:** sleeping is a wait with a fact of its own
  beside it (`a_sleep_is_a_wait_with_a_fact_of_its_own`, `a_sleep_runs_what_is_due_as_a_wait_does`).
  - Implementer: that fact comes behind the wait and what the wait reached, and its time is when the
    player wakes. A load and a replay refuse it without such a wait
    (`a_log_with_a_sleep_without_its_wait_does_not_load_or_replay`,
    `a_log_whose_sleep_is_shorter_than_6_hours_does_not_load`). Waits right before a sleep are one
    fact with its wait ([ADR 0005](0005-core-api-facts-and-state.md), D13), so the log shows no more
    than that the sleep and those waits together were not shorter than the shortest sleep
    (`a_sleep_is_a_wait_with_a_fact_of_its_own`).
  - Implementer: a sleep has a shortest length, or a sleep of no time would rest the player
    (`a_sleep_is_six_hours_or_more_and_no_longer_than_a_wait`).
- **D10. What an item does is fields of its `item_kind` record:** `feeds`, `waters` and `heals`.
  The demo's ration pack feeds, its water flask waters and its patch kit heals, and no kind is added
  to it, so generated sites hold what they held: `the_items_of_the_demo_give_what_their_names_say`
  in `crates/core/tests/packs.rs`.

Implementer: the first numbers. Health and each need go from 0 to 100. How they feel is the owner's
to judge. The tests named under D7, D9 and D10 and
`the_needs_grow_with_the_time_and_lower_the_ceiling_of_health` hold them, and the code is in
`crates/core/src/life.rs`.

| What | Value |
| --- | --- |
| hunger is full after | 3 standard days |
| thirst is full after | 2 standard days |
| fatigue is full after | 1 standard day |
| the ceiling of health | 100, less a quarter of the three needs together, so 25 at least |
| one sleep mends | 25 points of health |
| the shortest sleep | 6 standard hours |
| the demo's patch kit mends | 40 points of health |

Exposure to an environment and death came with #286: [below](#exposure-protection-and-death).

## Exposure, protection and death

`VISION.md` has health that depends on the environment (criterion B18 of milestone 2). The log
forgets where the player has been ([ADR 0005](0005-core-api-facts-and-state.md), D13), so exposure
cannot be worked out afterwards. The research team decided E1 to E3 and E5 to E7 in #286 under
AGENTS.md rule 12, and the owner decided E8 to E10 on 2026-12-30. E4 and the points marked
"implementer" were settled while building it. Unless said, the tests named here are in `crates/core/tests/life.rs`.

- **E1. Four things harm:** a lack of oxygen, temperature, radiation and toxins, each past a
  threshold. A body without an environment harms nobody
  (`each_harm_starts_past_its_threshold_and_not_at_it`,
  `a_visit_to_a_body_that_harms_nobody_writes_no_fact`).
  - Implementer: the values. What a harm takes is whole points of health per standard hour,
    rounded up, so that anything past a threshold takes one point at least. The four add up.

    | Harm | Takes nothing | Takes, per standard hour, past that |
    | --- | --- | --- |
    | oxygen | `pressure` times `oxygen` is 10,000 Pa or more | 120 points times the share of 10,000 Pa that is missing |
    | temperature | from 230 to 320 K | 1 point for each kelvin beyond |
    | radiation | 1.0e-5 Sv/h or less | 1 point for each further 1.0e-5 Sv/h |
    | toxins | `toxicity` of 0.5 or less | 200 points times what is above 0.5 |

  - Implementer: oxygen is taken as its partial pressure, so a vacuum needs no threshold of
    `pressure`. The temperature is the mean of the body, not that of the biome (W2): a harm
    changes only where the body or what protects changes.
- **E2. What protects:** a carried item whose item kind `protects` against a harm, against that
  harm alone; being in a building; and being aboard the ship. The last two stop all four, but on
  a ride a building does not ([ADR 0021](0021-transport-network-and-fast-travel.md), D36), nor on
  a walk of `Travel` (there, D41). Nothing is worn by command (`an_item_protects_against_what_its_kind_names_and_nothing_else`,
  `a_building_protects_over_and_under_its_footprint`,
  `beside_the_ship_and_during_a_take_off_the_ship_does_not_protect`).
  - Implementer: "in a building" is what a drop there is
    ([ADR 0006](0006-save-format.md), D1): over or under its footprint, at any height.
  - Implementer: an item in the air is not with the player (T3) and does not protect
    (`a_suit_protects_only_while_it_is_with_the_player`).
  - Implementer: where the lookup cannot tell which building a place is in, as on a body with
    regions so small that a site reaches more of them than a query reads, the player is in none
    (`where_the_lookup_cannot_tell_the_player_is_in_no_building`).
  - Implementer: the lookup is asked last, only where the carried items leave a harm, and it then
    costs each live step on foot. In a release build on the development host a step took 37
    microseconds unprotected on a generated moon, against 7.6 before #286, and 4.4 against 1.0 on
    an authored one; with a suit that keeps every harm off, 7.8 and 1.1 (run, 100,000 steps
    each). No answer of the lookup is kept from one step to the next.
- **E3. One fact of the player, `endured`,** holds what is left of their health and what each of
  the four takes, as whole numbers. It is written when what harms them changes, as they come into
  or out of a harm or its protection, and when an animal hurts them (N6). Between two such facts
  what harms them does not change and no animal hurts them, so the condition is a closed form of
  the game time (`the_condition_equals_that_of_a_reference_that_steps`,
  `many_waits_harm_as_much_as_one`).
  - Implementer: hunger, thirst and fatigue are not in it, which departs from the words of #286,
    "holds the whole condition". A `used` says whether it fed and watered, and a `slept` ends the
    fatigue at its time. Neither is a move, a wait or an `endured`, so the collapse at the tail
    takes neither out, and waits that it joins keep the clock
    (`a_load_and_a_replay_give_the_needs_over_joined_waits`).
  - A new one takes the place of the one at the tail of the log, as a move does of a move
    ([ADR 0005](0005-core-api-facts-and-state.md), D13), so however often the player crosses in and
    out, the tail holds one (`however_often_the_player_crosses_the_tail_holds_one_endured`).
  - A replay and a load take its values from the log and check their range, as of an outcome of the
    narrator: health from none (N6) to what the needs leave, and each harm up to what the ranges of
    an environment can give (`a_replay_takes_the_harm_from_the_log`,
    `a_load_and_a_replay_refuse_a_harm_that_no_world_has`).
  - A hurt from the live level is a fact of the player too (N6): rule 8 bars a rule or an NPC from
    changing an individual, and the player is one.
  - Implementer: health is counted in 216,000ths of a point, the number of time units of an hour,
    so that no harm is rounded and no crossing forgives any.
  - Implementer: the core writes it at the start of a game, behind a command and a live step, and
    before the time of a wait passes, where a throw or a changed pack has changed the harm since
    the last one (`a_new_game_on_a_harmful_body_starts_in_the_harm`,
    `a_live_step_that_changes_the_harm_writes_it`, `a_wait_writes_a_changed_harm_first`). A refused
    command writes none.
  - Implementer: a load writes none. A save from before #286 has none, so the harm of where its
    player is starts with the first wait, live step or command
    (`a_save_without_an_endured_starts_in_the_harm_at_the_first_step_or_wait`).
- **E4. Harm takes from the health that the player has,** which is never above the ceiling of D6.
  So a player whom the needs hold down has less time in a harm
  (`harm_takes_from_health_that_the_needs_hold_down`,
  `a_slow_harm_takes_from_what_the_needs_left`), and what a use or a sleep would mend above
  the ceiling takes no harm in its place (`health_mended_above_the_ceiling_is_not_kept_from_the_harm`).
  Needs alone still never kill (D7).
  - Rejected: health as the lower of the ceiling and of what the harm alone left. A hungry player
    would walk into a harm and see nothing happen until the harm had taken what the needs had
    already taken.
- **E5. Death needs no fact:** the player is dead when their health is 0, and when that is follows
  from the facts. A wait is cut at that moment. After it every command, live step, throw and
  attack is refused with `Dead`, and only a load goes back (`a_wait_is_cut_where_the_player_dies`,
  `a_dead_player_can_only_load`, and for the attack
  `an_attack_is_refused_to_the_dead_the_riding_and_whoever_is_aboard`). Rejected: a respawn,
  which `VISION.md` does not mention.
  - A sleep that death cuts writes no `slept`, and a take-off that it cuts no `took_off`
    (`a_sleep_and_a_take_off_that_death_cuts_write_no_more`).
  - A live step in which the player dies makes a commit
    (`the_step_in_which_the_player_dies_is_in_the_log`).
  - Implementer: a load and a replay refuse what a dead player cannot have done: a take, a drop, a
    consult, a use, a sleep, a take-off, a jump, a landing, the purchase of a ticket, a boarding,
    an arrival and a kill
    (`a_load_and_a_replay_refuse_what_a_dead_player_does`, and for a jump
    `a_load_refuses_a_jump_that_cannot_be` in `crates/core/tests/saves.rs`; for a purchase
    `a_load_refuses_a_purchase_that_cannot_be` and
    `a_replay_refuses_the_purchase_of_a_dead_player` there; for a boarding and an arrival
    `a_load_refuses_a_ride_that_cannot_be` there; for a kill
    `a_load_and_a_replay_refuse_a_kill_by_the_dead_the_aboard_and_the_riding` there). A move,
    a wait and an `endured` they
    take as they are: before the last `endured` the log need not have the harm that there was
    (`a_load_takes_the_waits_before_the_last_endured_as_they_are`).
  - Implementer: a thrown item that lands in the step of the death lands. One that is still in the
    air stays there, as no step follows, and the save has it carried (`a_throw_at_the_moment_of_death`).
    A consult that is open at the death can still get its outcome from a `Core::pump`, which
    changes macro state only.
- **E6. `Core::condition` also says what each harm takes now,** in points of health per standard
  hour, 0 for none, and whether the player is dead.
  - Implementer: not the readings at the player's place. `Core::environment` has those, and a
    protected player would have numbers that nothing gives.
- **E7. A kind that protects is in no generated site,** so the generator `site` picks from the
  same kinds as before and keeps its version (`a_kind_that_protects_is_in_no_generated_site` in
  `crates/core/tests/packs.rs`). The demo has one, the pressure suit, which a record puts into the
  crane shed of Gantry Nine.
- **E8. Beside a landed ship the player is not protected** (the owner): aboard means flying
  ([ADR 0020](0020-ships-flight-and-the-drive.md), D11). A suit or a building protects there.
- **E9. During the 30 minutes of a take-off the player is not protected; during a landing they
  are** (the owner). That follows the facts: `took_off` is written after the wait, so during it
  the player stands where they were, and the ship does not protect them. A nearly dead player can
  die while taking off. Implementer: a suit or a building protects during a take-off as before it.
- **E10. The demo's moon stays harmless in the data** (the owner), though it would be airless. To
  change it needs a change of the A3 test (D3).

**What the acceptance test of B18 relies on,**
`crates/core/tests/acceptance/b18_life_systems.rs`, is the setting in
`crates/core/tests/fixtures/saves/v1-endured/`, the thresholds and rates of E1, the camp of that
setting, whose lamp lies outside its hut and whose coil and suit lie in it, a second moon whose
environment harms otherwise, and a ship that takes off from the camp. The setting has no generated
site: its chances for `region` are 0. No animal lives on either moon, by W3: the first is too cold in
every biome and the second has no air (`no_animal_lives_on_a_moon_of_the_exposure_tests`).

## A throw

`VISION.md` says each body's gravity changes thrown objects (criterion B24 of milestone 2). The
research team decided in #281, under AGENTS.md rule 12: a throw is transient input, like a jump;
the live steps move the item by the rule that moves a falling player
([ADR 0008](0008-live-level-and-gravity.md), D3); a new fact of the player, `threw`, is written
when the item lands, because a load refuses a drop that is not where the log has the player; in a
save made while the item is in the air it is still carried; and it starts at 10 m/s, which on flat
ground at 45 degrees is about 16 m on the demo's planet and 67 m on its moon (arithmetic by
research). The points marked "implementer" were settled while building it. Unless said, the tests
named here are in `crates/core/tests/core_api.rs`.

- **T1. The input is `Core::throw(item, heading, pitch)`.** Implementer: the heading is that of a
  walk, and the pitch is from the player's horizon. The item starts at the player's position,
  and nothing of the player's own motion is added to it (`a_throw_starts_where_the_player_is`,
  `nothing_of_the_players_own_motion_is_added_to_a_throw`).
  The core has no height of a hand, so on level ground a throw has to go upwards to go far.
- **T2. It flies by the rule of a fall** and keeps its speed over the ground, along one great
  circle, with the gravity and the ground of the body that it was thrown on, whatever the player
  does meanwhile. A step that is refused for the player moves neither
  (`a_refused_step_leaves_the_item_where_it_is`). While a wait passes the item hangs where it is:
  only a live step moves it, and a wait takes none, as for a player in a fall (ADR 0008).
  `a_thrown_item_flies_by_the_rule_of_a_fall_from_anywhere`,
  `what_the_player_does_in_mid_flight_does_not_move_the_item`, which has the wait. There is no air
  drag and no damage (#281).
  - Implementer, rejected: a velocity in three coordinates, pulled to the centre. The gravity is
    the same at every height (ADR 0008, D3), and so an item could go round a small body and not
    come down (worked out).
- **T3. In the air it is not with the player.** Implementer: `Core::player` does not have it
  among what is carried, and `entity`, `nearby` and `contents` give it in the region under it
  (`an_item_in_the_air_is_seen_in_the_region_under_it_and_not_with_the_player`). The stored
  state still has it as carried, so a take, a drop, a use, another throw of it and an attack
  with it (C1) are refused with `InTheAir`
  (`an_item_in_the_air_cannot_be_taken_dropped_used_or_thrown`, and for the attack
  `an_attack_needs_a_carried_weapon_and_a_finite_aim`). Refusing the drop, the use and the
  second throw was approved with the plan of #281. Catching it is not in this.
  - How it flies is in no save. After a load it is in the player's hand
    (`a_save_made_while_an_item_is_in_the_air_has_it_carried` in `crates/core/tests/saves.rs`).
- **T4. It lands in what a drop there would be in**
  (`a_thrown_item_is_in_what_a_drop_at_its_place_is_in`), and the step in which it lands is a
  commit. Implementer: the order in the log is the wait, the move, what was due in that step,
  and then the throws, by the IDs of their items. A replay and a load know a step that reached
  an hour or a deadline by the macro fact right behind its move, and this order leaves that as it
  was. `a_landing_is_a_fact_of_the_player_behind_the_steps`,
  `items_that_land_in_one_step_are_written_in_the_order_of_their_ids`,
  `a_landing_in_the_step_of_a_tick_or_a_deadline_replays_and_loads`.
  - Implementer: a throw is refused where a drop at its start could not tell what is there
    (`a_throw_is_refused_where_a_drop_is` in `saves.rs`), and where the item could not take its
    first step (`a_throw_from_no_place_for_a_flight_is_refused`): else the steps would be refused.
    Nothing further along the way is checked at the throw, and a later step or a landing place
    that failed would have the steps refused until a load (worked out).
- **T5. A replay and a load take the place from the fact** (ADR 0006, D13). Implementer: a replay
  also checks what the item is said to lie in against the world, as it does for a drop
  (`a_log_with_a_throw_that_did_not_happen_is_not_replayed`).
- **T6. What the acceptance test of B24 relies on,**
  `crates/core/tests/acceptance/b24_thrown_objects.rs`: an item within 100 m of the start of the
  demo with seed 7; gravities of the demo's planet and moon that make the moon's range more than
  twice the planet's; no event in the steps of its two throws but the landing; and no ground that
  either item hits on its way up, since it works the range out from the gravity and from how much
  higher or lower the item came down again. It is red otherwise, so whoever changes the `gm`,
  `radius` or terrain of one of the two bodies, or the start of the demo, runs it.

Not verified: how a throw feels to a player, and flights on x86_64 beyond those of the core's test
targets `determinism` and `acceptance`, which the gate runs there (`scripts/gate.sh`). A body whose
gravity is next to nothing keeps an item in the air until the game is loaded again (worked out).

## Wildlife

`VISION.md` has species that are generated for each body from its biomes. The research team decided
in #294, under AGENTS.md rule 12: one generator, `species`, with a body as its parent, gives the
biomes and the species of the body; a biome is a band of latitude and height, worked out from the
environment; a body without an environment has no biome and so no wildlife; slots are
`species-<k>`, each with its own child seed; and a `species` record at the same path replaces the
generated species. Rejected there: a generator of biomes of its own, and a biome in `region`, which
would give `region` a version 2. The points marked "implementer" were settled while building it.
Unless said, the tests named here are in `crates/core/tests/wildlife.rs`.

- **W1. `Core::species` and `Core::biome` are the queries** (`crates/core/src/wildlife.rs`). What
  they give is computed from the seed and the setting. No fact, save format or other generator's
  version changes with it.
  - Implementer: a body without regions has no wildlife either, as it has no ground to have a height
    (`a_body_without_an_environment_or_without_ground_has_no_wildlife`).
  - Implementer (#379): a generated body has wildlife as one of a pack does, from the
    environment that `system` gives it ([ADR 0019](0019-generated-systems.md), D13;
    `a_generated_body_has_species_and_a_biome_on_land` in `crates/core/tests/core_api.rs`). A
    `species` record needs the record of its body (W6), so no pack adds or replaces a species
    there.
- **W2. Implementer: six biomes, the same bands on every body.** By latitude, the sine of which is
  taken from the body's own third axis: equatorial below a sine of 0.5 (30 degrees), temperate below
  0.875 (about 61 degrees), polar from there. By height above the radius of the body: highland from
  1000 m, lowland below. A lower edge is in its band
  (`a_band_has_its_lower_edge_and_not_its_upper_one`,
  `every_direction_and_height_is_in_one_band`, `a_game_gives_the_biome_at_the_height_of_the_ground`).
  - The temperature of a biome is the mean of the environment with a fixed number of kelvin added,
    from +10 in the equatorial lowland to -35 in the polar highland, and never below 0 K
    (`a_biome_has_the_temperature_of_its_band`, `a_biome_of_any_environment_has_a_temperature_in_kelvin`).
  - Every body with wildlife has all six, also where its ground never reaches 1000 m, so that a
    pack can name any of them without knowing the terrain.
- **W3. Implementer: a generated species lives only where the pressure is 1000 Pa or more and the
  temperature of the biome is from 230 to 320 K.** Where no biome is so, the body has biomes and no
  generated species (`species_live_only_where_there_is_air_and_the_temperature_allows`,
  `species_live_in_several_biomes_each_once_and_in_order`). Oxygen, radiation and toxicity do not
  decide it: what lives there is fitted to them. A species of a pack can live in any biome, as its
  author says.
- **W4. Slots.** Implementer: a body has 6, or what `params.species` of the `generator_params`
  record `species` says, and 32 at most
  (`a_count_of_species_slots_that_the_generator_refuses_does_not_load` in
  `crates/core/tests/packs.rs`). The count does not move what a slot draws
  (`a_slot_does_not_depend_on_how_many_there_are`, `a_slot_draws_from_its_own_child_seed`). Where
  something can live, the environment changes where a species lives and nothing else of it
  (`the_environment_decides_only_where_a_species_lives`).
  - Implementer: a species has a first biome, drawn among those in which something can live, and
    each other such biome can be one more. Of the biomes in which something can live after a change
    of the environment, the only one that a species can leave is its first, and only as its first
    moves to a biome in which nothing could live before. So where no biome becomes livable, it
    leaves none of them
    (`a_species_leaves_a_livable_biome_only_as_its_first_moves_to_a_new_one`).
- **W5. Implementer: what a species is.** It has no name: #294 lists its fields, and none is one.

  | Field | Meaning and unit | What a record takes |
  | --- | --- | --- |
  | `body_plan` | how it is built | `biped`, `quadruped`, `hexapod`, `winged` |
  | `size` | the length of an animal, in m | 0.01 to 100 |
  | `diet` | what it eats | `plants`, `meat`, `both` |
  | `behaviour` | how it lives | `grazer`, `herd`, `pack-hunter`, `flier` |
  | `speed` | the fastest it moves, in m/s | 0 to 100 |
  | `density` | animals per km^2 where it lives | 0 to 1.0e4 |
  | `biomes` | where it lives | one or more of the six |
  | `proportions` | girth, limbs and head, each as a share of the size | three, each 0.01 to 10 |
  | `colour` | as 0xRRGGBB | 0 to 0xFFFFFF |

  - The ends of the ranges of the sizes, speeds, densities and proportions lie beyond what the
    generator gives. A size and a
    proportion are above 0, so that what the client shows by them has an extent. The ranges are in
    `crates/core/src/record.rs`
    (`every_field_takes_its_values_and_refuses_others` in `packs.rs`), and what each behaviour gets
    from the generator is in `crates/core/src/generators/species.rs`
    (`a_species_is_what_its_behaviour_says`). The generated species of 20 seeds, written as records,
    load and are the same (`a_generated_species_written_as_a_record_loads_and_is_the_same`).
- **W6. A `species` record is directly under a body with an environment and regions,** and has every
  field after the merge. The tests named here are in `crates/core/tests/packs.rs`.
  - A record at the path of a generated species replaces it whole, and one at another path adds a
    species (`an_authored_species_replaces_the_generated_one_at_its_path`). A later pack changes
    single fields of an earlier pack's record (`a_later_pack_changes_one_field_of_a_species`).
    Implementer: no record changes single fields of a generated species, since what a pack does not
    give would have to come from a seed, which the loader does not have.
  - Implementer: the loader refuses a species under a body without an environment or regions, which
    `Core::species` would never give. It also refuses an empty list of biomes, a name that is no
    biome, the ID of a line, which can also be directly under a body, and the path of a region of
    its body (#377; `a_species_is_under_a_body_that_can_have_wildlife`), and the path that a
    generated line can have (#295; `a_species_with_the_path_of_a_generated_line_is_reported`).
    What else is directly under a body is in
    [ADR 0021](0021-transport-network-and-fast-travel.md), D2.

The research team decided for #304 what follows in W7 to W9, but for the points marked
"Implementer".

- **W7. A region has a herd of each species that has animals there.** The count is the density
  times the region's area in the species' biomes, times a slow wave of the seasons: a function of
  the seed, the IDs and the game time. A herd that was hunted has no more than C6 says. A count that
  is zero stays zero (`a_count_that_is_zero_stays_zero`,
  `a_count_is_the_same_after_one_wait_or_many_short_ones`). `Core::herds` and `Core::population`
  give it. Nothing of a herd or an animal is stored and no fact is written, but for the herds that
  were hunted (C6): a count is computed when it is asked for, and no macro tick steps it
  (`looking_at_the_animals_of_100_regions_writes_no_fact`). No generator makes them, so no generator
  version covers them.
  - Implementer: the biome and the area of a region are read at the middle of each of 8 by 8
    tiles, with the height of the ground there
    (`a_count_is_the_density_times_the_area_times_the_season`,
    `a_region_cut_by_the_edge_of_a_biome_counts_only_the_part_in_it`,
    `a_species_of_the_highlands_lives_where_the_ground_is_high`).
  - Implementer: the mean count is rounded down or up by a number from the herd's seed, so that a
    species with less than one animal to a region lives in some regions. Over 360 standard days
    the wave goes a quarter above the mean and a quarter below it, from a start that the species
    draws, and it takes no herd to zero (`a_sparse_species_lives_in_some_regions`,
    `two_species_have_their_seasons_at_their_own_times`). A herd has 2^56 animals at most, so on
    a body of regions far wider than any of the demo or the generator it is thinner than its
    density says (`a_herd_of_any_size_is_looked_at_near_the_player_alone`).
- **W8. A herd is `<region>/herd-<species slot>`, and an animal of it `<herd>/<k>` with `k` below
  the count** (`each_number_below_the_count_is_an_animal`), and in a hunted herd one of the lowest
  numbers that were not killed (C6). Nothing is generated under a species,
  so the open point of #377 on an authored record at `species-<k>` does not arise here.
  - Implementer: a herd is no entity and no content of its region. `Core::entity` gives any
    animal of it, however far from the player.
  - Implementer: a `site` record at the path of a herd takes its place, as ADR 0003, D2, has it
    (`an_authored_site_at_the_path_of_a_herd_replaces_it`). A species whose slot is too long for
    `herd-` before it has no herd (`a_species_with_a_slot_too_long_for_a_herd_has_none`).
- **W9. `Core::nearby` gives animals only near the player,** within
  `wildlife::ANIMAL_DISTANCE`, 300 m, and never more than `wildlife::MOST_ANIMALS`, 64
  (`the_bounds_are_as_decided`). Each that does not act (N1) is at its roaming place, which is a
  closed form of the time, and each has a direction (#303).
  - Implementer: the bound does not depend on the radius that is asked for, so that the answer
    for a narrow radius is that for a wide one, cut. Of all animals of the body the 64 nearest
    under the player are taken, by their directions from its centre, and then cut by distance and
    radius (`nearby_gives_the_animals_near_the_player`,
    `nearby_gives_no_more_than_the_bound_and_none_beyond_the_distance`). Where 300 m cover more
    regions than a query reads, there is none (`animals_never_make_a_query_too_wide`).
  - Implementer: the animals near a place are found from the place, and no herd is walked
    through. A tile is split into cells that hold few animals each, animal `k` is at home in the
    cell `k` modulo their number, and the numbers of the cells are dealt over the tile by a
    multiplication that can be undone. The search opens the squares of cells that can hold a
    nearer animal (`crates/core/src/wildlife.rs`). No animal moves house when the count changes
    (`an_animal_keeps_its_home_when_the_count_changes`).
  - Implementer: a roaming animal goes round a circle of 20 m at most about its home, in 1 to 2
    minutes, at no more than a quarter of its species' `speed` over the sphere of its body; the
    heights of the ground come on top. So none of them moves faster than 2.1 m/s over that sphere,
    whatever its `speed` is, and one with a `speed` of 0 stands
    (`an_animal_roams_slower_than_its_species_can_move`,
    `an_animal_does_not_jump_between_two_steps`).
  - Implementer: a roaming one stands on the ground of its body. The biomes of its species decide the
    count and the tiles that its home can be in; it keeps to its circle also where that leads
    out of them (`an_animal_lives_in_the_tiles_of_its_species_biomes`).

Left out: destruction of habitat, which `VISION.md` has among what changes populations. Research
found nothing in milestone 2 that destroys habitat, as building is milestone 3 (#294, Open
questions). Hunting is in the next section, and what animals do near the player in the one after.
The demo's packs give no body an environment, so no body of its records has wildlife
(`a_body_without_an_environment_or_without_ground_has_no_wildlife`,
`the_demo_has_no_herd_on_its_planet_or_moon`).

## Attack and hunting

The research team decided for #310 the outline of what follows, which the Issue lists. The plan that
the owner approved on 2026-12-31 made it exact, with, among others, the living numbers and the
formula (C6), the fields of `killed` (C5), no version for `wildlife.rs` (C6) and the limits of C3
and C7. Between the audit rounds the manager decided, and recorded on #310, that the `dead` line
holds the resident's state, as `VISION.md` has it (C7), and that a herd is macro state and is not
promoted (C6). The manager's record on #310 of 2027-01-01, before the fifth audit round, adds that
no version covers `schedule.rs` or the walking speed either, that a later Issue has only to say in
its PR that it has this effect, and that the replay's comparison of the place stays although it goes
beyond one sentence of the plan (C6). #314 ended that comparison for animals. What is marked "Implementer" was settled while building.

- **C1. An attack of the player is input, as a jump is, and no fact.** `Core::attack(item,
  heading, pitch)` takes a carried weapon or no item, which is an attack without one, and aims
  as a throw does. The next live step resolves it, or drops it if that step is refused. There is one
  attack a step at most, a later call takes the place of the one before, and nothing else limits
  how often the player attacks.
  - It is refused with `Dead`, `InTheAir`, `Riding`, `Aboard`, `NotCarried`, `NoAim`, with
    `NoWeapon` for an item that is no weapon, with `Lacks` or `NoSuchBody` as a step on foot is,
    and with `NoSuchPlace` where the place of the player has no horizon to aim along, as on a
    body that a generator gives no usable radius.
    `an_attack_needs_a_carried_weapon_and_a_finite_aim`,
    `an_attack_is_refused_to_the_dead_the_riding_and_whoever_is_aboard`,
    `an_attack_is_refused_where_no_step_on_foot_is_taken` and
    `an_attack_is_refused_where_there_is_no_horizon` in `crates/core/tests/combat.rs`.
  - Implementer: an attack that no step has resolved ends with the commands that end a wound (C4).
    A weapon that the player no longer carries at the step hits nothing.
    `an_attack_without_a_step_ends_with_a_command_that_moves_or_passes_time` and
    `a_weapon_that_is_not_carried_at_the_step_hits_nothing` there, and
    `a_command_that_moves_the_player_or_passes_time_drops_the_attack_to_come` in
    `crates/core/tests/saves.rs`.
- **C2. A weapon is an item whose `item_kind` has a `damage`.** The other two fields are `reach`,
  in metres, above 0 and 300 at most, and `ranged`. Implementer: `damage` is 1 or more, a weapon
  without `reach` has 2 m, and one without `ranged` is used close up. An attack without a weapon
  is close up, with 10 of damage and 2 m of reach. There is no ammunition. No generated site holds
  a weapon, as none holds what protects (E7), so `site` keeps its version.
  `a_weapon_is_in_no_generated_site` in `crates/core/tests/packs.rs`.
- **C3. What can be hit: the animals and the residents that `Core::nearby` gives.** So no animal is
  hit beyond 300 m or beyond the 64 nearest (W9).
  - Implementer: the attack starts at the player's eye, 1.7 m above their position, where the
    client's camera is. A target is a ball that stands on its position: that of an animal is as
    wide as its species' `size`, that of a resident 1.8 m. How far a target is means from the eye
    to the surface of its ball. A resident has 100 of health, an animal 50 for each metre of its
    size, rounded up.
  - Implementer: the step that resolves an attack takes the eye where the player is before the
    step, and each target where it is at the step's end.
  - Close up, the attack hits the nearest target in reach, wherever the player aims.
  - At range, it is aimed at the nearest target in reach whose ball comes into a cone about the aim,
    whose radius grows by 0.02 m for each metre along it (implementer). Where in the cone the shot
    goes is drawn from a child seed of the target's ID and the game time, on the pinned generator.
    It hits if it passes through the ball, and else nothing is hit. A shot from inside a ball goes
    through it, wherever the aim is.
  - Of targets that are as near, the one whose ID comes first. So nothing depends on an order of
    calls.
  - Buildings stop no shot and no blow, as they stop no walk. The owner approved this limit
    (#310).
    Nothing but a target stops a shot or a blow: not the ground and not a ship either (#310).
  - `close_up_a_weapon_hits_the_nearest_target_wherever_the_aim_is`,
    `a_blow_does_not_reach_farther_than_its_weapon`, `a_ranged_weapon_hits_what_it_is_aimed_at`,
    `an_animal_has_its_health_rounded_up`, `an_animal_has_the_health_of_its_own_species`,
    `a_large_animal_is_hit_from_beside_it_though_its_position_is_out_of_reach` and
    `a_blow_is_struck_from_where_the_player_is_before_the_step` in `crates/core/tests/combat.rs`,
    and the unit tests of `crates/core/src/combat.rs`.
- **C4. A fight lives in the live level.** What a target has lost is not stored, not in a save and
  not a fact. It is whole again once the player has left, after a command that passes time or moves
  the player (`Wait`, `Sleep`, `Teleport`, `UseAnomaly`, `TakeOff`, `JumpTo`, `Land`, `Board`,
  `Travel`), and
  in a loaded game. A save and a commit end no wound, and a command that is refused ends neither a
  wound nor an attack to come. Implementer: the player has left once they are more than 300 m from
  where they last hit it. `a_command_that_moves_the_player_or_passes_time_ends_the_wounds`,
  `a_target_is_whole_again_once_the_player_has_walked_away`,
  `a_save_a_drop_and_a_take_end_no_wound`, `a_refused_command_ends_no_fight` and
  `a_wound_stays_while_the_player_is_within_300_m_of_where_they_hit_from` in
  `crates/core/tests/combat.rs`, `a_save_in_the_middle_of_a_fight_loads_with_every_target_whole`,
  `a_command_that_moves_the_player_or_passes_time_drops_the_attack_to_come` and
  `a_use_a_consult_a_ticket_and_a_refit_end_no_wound` in `crates/core/tests/saves.rs`, and
  `a_wound_is_left_behind_by_the_distance_from_the_last_hit` in `crates/core/src/combat.rs`. It is
  live state, outside the stored state, as the vertical speed is
  ([ADR 0008](0008-live-level-and-gravity.md), D8).
- **C5. An outcome is the fact `killed`, which is the player's.** It holds `target`, `weapon` (the
  ID of the carried item, absent without one), `ranged`, `position` (where the target was) and, of
  an animal only, `left`, the count that its herd has left at the time of the fact. The step that
  kills writes it, behind what was due and behind the items that landed. A step in which a harm
  kills the player kills nothing, while one in which a bite does can (N4). A player who is aboard
  or riding makes none. A step says `Hit` or
  `Killed`. There is no loot and no meat.
  `a_kill_is_a_fact_of_the_player_with_the_place_and_the_count_left`,
  `a_kill_counts_what_the_herd_has_at_the_end_of_its_step`,
  `a_kill_comes_behind_what_was_due_and_behind_what_landed` and
  `the_step_in_which_the_player_dies_kills_nothing` in `crates/core/tests/combat.rs`.
- **C6. The living animals of a herd are the lowest `count` numbers that have not been killed.**
  The killed numbers follow from the `killed` facts and are rebuilt by a load.
  - An animal has no identity of its own beyond its number (#310), and a kill of one promotes
    neither it nor its herd ([ADR 0006](0006-save-format.md), D3). A herd is a population, which
    `VISION.md`, "Who changes what", lists as macro state, and its line is stored macro state, as
    that of a changed market is.
  - A herd that was hunted has the save line `herd` under its ID, with the `count` that the last
    kill left and its `time`. From then on the count is the smaller of the count of W7 and
    `count + floor(time since the kill × mean / 360 standard days)`, where `mean` is the whole
    number that W7 makes the count from, 2^56 at most. A herd at zero stays at zero.
    Implementer: the period.
    `the_living_animals_of_a_herd_are_the_lowest_numbers_that_were_not_killed`,
    `a_hunted_herd_grows_by_its_mean_count_in_360_days_up_to_the_count_of_the_season` and
    `a_herd_that_was_hunted_to_zero_stays_there` in `crates/core/tests/combat.rs`, and
    `a_hunted_herd_regrows_by_a_mean_of_2_to_the_56_at_most` in `crates/core/tests/saves.rs`.
  - The count of W7 and `mean` follow from the generators and packs of the world that the game is
    in, so a change of one can change how many a hunted herd has.
  - A `killed` holds the place where the target died and, for an animal, the count left. A replay
    works the count left out again, and the place of a resident, and compares them (C8), as note 8
    of the plan says that a replay also checks the target against the world. The place of an animal
    is not compared: one that acts dies elsewhere than where it roams, and acting is in no fact
    (N1).
  - No version covers `wildlife.rs`, `schedule.rs` or the walking speed, because a load reports a
    changed version and does not run the old one. So a later change of any of the three can make a
    replay refuse a log from before it. A later Issue has to do no more about it than say in its PR
    that it has this effect.
  - A load asks less. It compares no place, and holds the count of a herd to the bounds of C8 alone.
    The upper bounds come from `wildlife.rs`, so a later change that makes them smaller can make a
    load refuse an old save.
- **C7. A killed resident is gone, and promoted.** The kill is a touch, so their full state goes
  into the save ([ADR 0006](0006-save-format.md), D3; `VISION.md`, "Touch, promotion and
  history"): the line `dead` under their ID has their `home`, `work`, `shift_start` and
  `shift_length` as the kill found them. No query gives them and their schedule is not
  evaluated. There is no corpse, nobody takes their place, and killing them has no consequence
  until law and factions come, in milestone 3. The owner approved both limits (#310).
  `a_killed_resident_is_in_no_answer_and_has_no_schedule` in `crates/core/tests/combat.rs`,
  `a_kill_writes_the_whole_state_of_the_resident_it_kills` and
  `the_state_hash_covers_the_state_of_a_dead_resident` in `crates/core/tests/saves.rs`.
  - Implementer: no change of a generator or a pack changes the line, and the ID stays dead. So
    where the `resident` generator or a pack has changed since the kill, whoever that ID then stands
    for is dead, though their home, work and shift can be others than the line has. Where it stands
    for nobody, the line stays, and whoever a later change puts there is dead. A replay takes the
    state from the world, so in such a world it can give another line, or refuse the kill
    (C8). `no_generator_and_no_pack_changes_what_the_save_holds_of_a_dead_resident`,
    `a_dead_id_stays_dead_with_another_resident_generator`,
    `a_dead_id_that_stands_for_nobody_stays_in_the_save_and_stays_dead` and
    `a_replay_in_a_changed_world_can_write_another_state_of_a_dead_resident` there.
- **C8. What a load refuses, from the log alone** ([ADR 0006](0006-save-format.md), D13): a second
  `killed` of one target; a kill in a herd at zero; a kill at the time of the one before it in the
  herd whose `left` is not one less; a `left` above what any herd holds or grows back; a weapon that
  is not carried, or `ranged` without one; `left` for what is no animal of a herd, or none for one
  that is; a kill of a target at the centre of a body; a kill by a player who is dead, aboard or
  riding; a `herd` or `dead` line that the facts do not lead to, and a kill of a resident without
  their `dead` line; and a `dead` line with a state that no resident can have, which is a home or a
  work that is not directly in the resident's own generated site, or a shift that does not start in
  the day and end on it. A replay checks what is said of a `killed`, and against the world: that the
  target is there and alive at that time, a resident at that place, that `left` is one less than the
  herd has, and that the weapon is one and `ranged` as it says. It does not check that the weapon reaches the
  target, that the player is on the target's body, or that the damage would kill, as how the fight
  went is not in the log. A load asks the world nothing about a `killed`, and compares no place
  (C6). So it takes a `killed` without `left` of an ID that does not have the form of an animal's,
  and the `dead` line of it, as those of a resident, and it takes the line's state as it is, without
  knowing whether the world's resident had it; a replay refuses a `killed` whose ID is no
  resident's, and takes the state from the world. The tests of `mod kill` in
  `crates/core/tests/saves.rs`. A replay works the place of a resident and the count left out
  again, so a later change can make it refuse an older log (C6).
- **C9. Herds, killed numbers and the dead, with their state, are in the state hash only when
  there are any.** `the_state_hash_covers_what_was_killed` in `crates/core/tests/combat.rs`,
  `the_state_hash_covers_the_state_of_a_dead_resident` in `crates/core/tests/saves.rs`, and the
  recorded hashes of `crates/core/tests/determinism.rs`, of games without a kill.
- **C10. There is no injury.** What the environment (E1) and the animals (N6) take from the player
  is health.

## Animals near the player

The research team decided for #314, under AGENTS.md rule 12, what the Issue lists: an animal acts
only as live state near the player; a grazer flees, a herd moves together, a pack hunter closes and
attacks in reach, and a flier keeps a height and otherwise does as its diet says; whether an attack
hits is drawn from a child seed of the animal's ID and the game time; a hurt is the fact
`endured`; and residents do not fight in milestone 2, as hostile people need factions. The notes of
the plan of iteration 39, on #314, made it exact. What is marked "Implementer" was settled while
building.

- **N1. Acting is live state alone,** kept where the wounds are (C4). It ends with the commands
  that C4 names and with a load, and for one animal when a step begins with it farther than 300 m
  from the player.
  It is in no save, no fact and no hash, and no herd changes by it. An animal that no rule
  has moved stays on its roaming place (W9), which does not change. Nothing acts while the player
  is aboard or on a ride. At most `wildlife::MOST_ANIMALS` act: the animals of `Core::nearby` are
  the nearest, of those that act where they are and of the others where they roam, and one that a
  step no longer finds among them acts no more and is on its roaming place again. The same live
  place is the one that `Core::nearby` and `Core::entity` give and that an attack of the player aims at.
  `acting_ends_with_what_ends_a_wound`,
  `a_hunter_follows_who_it_has_noticed_until_it_is_300_m_behind`,
  `only_the_animals_that_nearby_gives_act`, `where_nearby_gives_no_animal_none_attacks`,
  `an_animal_that_64_others_are_nearer_than_acts_no_more`,
  `an_animal_that_the_season_takes_away_acts_no_more` and `nothing_acts_aboard_or_riding` in
  `crates/core/tests/wildlife.rs`, and
  `a_save_in_the_middle_of_a_fight_has_the_hits_and_no_acting_animal` in
  `crates/core/tests/saves.rs`.
- **N2. The numbers (implementer).** `size` and `speed` are those of the species. A distance is a
  straight line from the player to the ground under the animal.

  | What | Value |
  | --- | --- |
  | an animal that flees does so within | 5 s of its `speed`: 5 × `speed` m |
  | the animals of a herd that move with one that flees are those within | twice that |
  | a hunter notices the player within | 10 s of its `speed`: 10 × `speed` m |
  | a hunter comes as near as | half its `size` and 0.5 m |
  | an animal attacks within | half its `size` and 1 m |
  | it attacks once in | 2 s of motion, 120 live steps, at a moment drawn from its ID |
  | an attack hits | one time in 2 |
  | a hit takes | 10 × `size` points of health, rounded up |
  | a flier that acts keeps | 2 m above the ground |

- **N3. What each behaviour does.** A pack hunter and a flier that eats meat hunt: once one has
  noticed the player it follows, and stands when it is near enough. One that is as near over the
  ground as it comes and still out of reach, as below a player high above it, goes on until it is
  under them. A grazer and any other flier
  flee: away from the player while they are within its distance, and once they are farther, one
  that has fled stands where it is. A
  herd flees together: once one of it is within that distance, those of N2 go the same way, away
  from the player as seen from the middle of them. A flier rises toward its height as it goes,
  and spends its speed on that first. An animal moves at most at its `speed` in the time of
  motion, as the player does ([ADR 0008](0008-live-level-and-gravity.md)), over the sphere of its body; the heights of the
  ground come on top. A roaming animal goes by game time, which runs 24 times as fast, and so can
  look faster than one that acts. An animal with a `speed` of 0 does not move; a hunter of it
  attacks whoever comes within its reach.
  `a_step_moves_each_animal_as_its_species_says`,
  `an_animal_that_acts_keeps_to_the_ground_of_its_body`,
  `a_hunter_that_has_arrived_comes_no_nearer`,
  `a_hunter_goes_under_a_player_who_is_out_of_its_reach_above`,
  `an_animal_under_the_player_faces_as_it_did`,
  `a_grazer_that_has_fled_far_enough_stands_where_it_is`,
  `what_hunts_hurts_and_what_flees_does_not` and `a_generated_species_acts_as_it_says` in
  `crates/core/tests/wildlife.rs`.
- **N4. The order of a step:** the animals move, by where the player was when the step began; the
  attack of the player is resolved (C1); then the hunters that are alive and in reach attack, but not a
  player whom a harm has killed in that step. So the fact `killed` of a step comes before its
  `endured`. A step that is refused changes nothing, animals included. `a_kill_comes_before_the_bites_of_its_step`,
  `an_attack_is_at_where_the_step_brings_an_animal`,
  `a_hunter_bites_from_where_the_step_has_brought_it`, `the_step_of_a_death_by_harm_has_no_bite`,
  `a_step_past_the_end_of_time_moves_no_animal` and `a_refused_step_moves_no_animal` in `crates/core/tests/wildlife.rs`.
- **N5. An attack of an animal** is due by its ID and the game time alone, and whether it hits is
  drawn from a child seed of both. No cool-down is kept, and nothing is stored of it. The player
  is hurt where they are, whatever they carry: what protects keeps off harms (E2), not bites.
  `a_bite_has_its_reach_its_interval_its_chance_and_its_damage` and
  `animals_attack_at_moments_of_their_own` there.
- **N6. A hurt is the player's fact** `endured` (E3), whose `health` is what the hit left. The
  cause of a live outcome is the player's play ([ADR 0008](0008-live-level-and-gravity.md), D9).
  The step that hurts the player makes a commit and says `Hurt` with the animal, once for each
  that hit. So a death by a bite is the death of E5, and its `endured` has a `health` of 0, which a
  load and a replay take since #314. `each_animal_that_hits_in_a_step_is_said_once` there,
  `an_endured_with_no_health_left_loads_and_replays_and_leaves_the_player_dead` in
  `crates/core/tests/life.rs`, and `the_log_of_a_fight_does_not_depend_on_where_the_commits_fell`
  in `crates/core/tests/core_api.rs`.
- **N7. Limits.** Walls, the ground and ships stop no animal, as they stop no shot (C3, #437). An
  animal does not turn from another: two can stand in one place. Animals hunt no animals. A kill
  of one hunter leaves the others of its pack as they are, one fewer
  (`a_killed_hunter_attacks_no_more_and_its_pack_goes_on` in `crates/core/tests/wildlife.rs`).
  There is no injury beyond the health that a hit takes (C10).

**What the acceptance test of B19 relies on,** beside the public API: the setting
`crates/core/tests/fixtures/saves/v1-kill/setting.toml`, whose packs never change a byte
([ADR 0006](0006-save-format.md), D15), with its game of seed 7, its species, its two weapons,
which kill anything there with one hit, and its settlements with residents; the forms of the IDs of
animals and residents; and the period and formula of C6.

**What the acceptance test of B20 relies on,** beside the public API: the setting
`crates/core/tests/fixtures/fight/setting.toml` with its game of seed 7, its species and its two
weapons.
