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
    that a concentration could be of. What it does to a player is for the Issue that makes it act.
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

Exposure to an environment and death are not in this: they come with a later Issue.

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
  state still has it as carried, so a take, a drop, a use and another throw of it are refused
  with `InTheAir` (`an_item_in_the_air_cannot_be_taken_dropped_used_or_thrown`). Refusing the
  drop, the use and the second throw was approved with the plan of #281. Catching it is not in this.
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
    biome, and the ID of a line, which can also be directly under a body
    (`a_species_is_under_a_body_that_can_have_wildlife`).

Left out: destruction of habitat, which `VISION.md` has among what changes populations. Research
found nothing in milestone 2 that destroys habitat, as building is milestone 3 (#294, Open
questions). Populations and single animals come with later Issues. The demo's planet and moon have no
environment (D3), so the demo has no wildlife.
