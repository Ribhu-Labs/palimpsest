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
- **D3. The demo's planet and moon, Tannerow and Pellerby, get none.** The acceptance test of A3 visits both and fails on
  any fact but a move and a wait (`of_visits` in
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
