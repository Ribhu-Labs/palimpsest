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

Not verified: how a throw feels to a player, and flights on x86_64 beyond those that
`crates/core/tests/determinism.rs` records. A body whose gravity is next to nothing keeps an item
in the air until the game is loaded again (worked out).
