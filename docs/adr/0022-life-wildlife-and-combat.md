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
