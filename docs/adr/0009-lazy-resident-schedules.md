# Lazy resident schedules

`VISION.md` A6 wants a resident who, after a wait, is where their schedule puts them, without
the core stepping through the hours in between. So the place of a resident is a function of
what the `resident` generator gives and of the game time. It is worked out when a query, an
attack or the replay of a kill asks for it, and it is not stored, but where the player killed a
resident: the fact of the kill has that place
([ADR 0022](0022-life-wildlife-and-combat.md), C5).

The research team made decisions D1 to D5 under AGENTS.md rule 12 (#31), and the rulings S1 to
S9 on what they leave open on 2026-12-24, in a comment there. The points marked "implementer"
were left open there and settled while building it. #267 changed S3 on 2026-12-29: the speed
follows gravity. "Run" and "read" mean what they mean in
[ADR 0002](0002-rust-workspace-determinism-and-ci-installs.md), and "worked out" is arithmetic.

The words "resident", "schedule" and "local hour" are in [CONTEXT.md](../../CONTEXT.md). The code
is in `crates/core/src/schedule.rs`, and in `World::with_residents` in `lookup.rs`.

## Decisions

- **D1. A schedule is a pure function** of the home, the work building, the start and the length
  of the shift, which the generator gives, of the local hour at the site, and of the game time.
- **S1. The local hour follows the star.** `rotation_period` is a turn against the stars
  ([ADR 0007](0007-frames-and-celestial-motion.md), D2). A year of the demo's planet is about 196
  turns, so shifts tied to the rotation alone would be 12 hours off the daylight after half a
  year (worked out).
  - The star is the one body of the system that has no parent, whatever its `kind`: the origin of
    the system frame (ADR 0007, D1). The client takes its light from the first body of the kind
    `star` ([ADR 0016](0016-client-rendering-and-floating-origin.md), D5). In a pack where those
    are two bodies, noon and daylight can disagree.
  - The way to the star is minus `sky::position` of the body, along the axes that
    `sky::orientation` gives. The longitude of the star is the `atan2` of its second and first
    coordinate there, and that of the site the `atan2` of those of its direction.
  - `hour = 12 + (longitude of the site - longitude of the star) * 12 / pi`, brought into 0 to
    24. So 12 is when the star is highest there.
  - An hour lasts `rotation_period / 24` seconds, which is only used for the walk of S2. That
    leaves out the way round the star: 0.5% of an hour on the demo's planet, and 3% on its moon
    (worked out).
  - **Where there is no such hour,** the hour is that of the standard day from the start of the
    game, the same on the whole body, and lasts 3,600 s. That is so for a body without a
    rotation, in a system with more than one body without a parent, for a body that has a parent
    and no orbit, or that goes round such a body, and for the body that is itself the origin.
    A pack can leave the optional fields out and still have residents.
- **D2. The schedule gives a place for every time:** at home, at work, or on the straight line
  between the two. Nothing about a resident is stored, and no fact is made (AGENTS.md, rule 8:
  computed state), until the player kills one: then they are gone, and the save holds their home,
  work and shift ([ADR 0022](0022-life-wildlife-and-combat.md), C7).
- **S2. The shift has the way in it.** A resident leaves home when the shift starts and is home
  again when it ends. `away` is the lesser of `hour - start` and `end - hour`, in seconds.
  - If `away` is 0 or less, they are at the centre of the home building, exactly.
  - Else they have walked `away * speed` metres from the centre of the home towards that of the
    work building, on the plane of the site. If that is the whole way or more, they are at the
    centre of the work building, exactly.
  - So a day that is too short for the way needs no case of its own: they turn back halfway.
- **S3. The speed is that of the player** on the body, from the same function, `walk_speed` in
  `crates/core/src/live.rs` ([ADR 0008](0008-live-level-and-gravity.md), D5). A second of motion
  is 24 game seconds (ADR 0008, D1). The longest way in a settlement is about 100 m: 10 game
  minutes at 4 m/s, and about 27 at the least speed (worked out). The test of a low-gravity
  body is `a_slow_resident_is_at_the_same_place_after_one_wait_and_after_many` in
  `crates/core/tests/core_api.rs`.
- **D3. The cost of asking does not depend on how much time has passed.** S8:
  `Core::schedule_evaluations()` gives how many times the place of a resident was worked out in
  this game since it was made or loaded. It is in no save, no state hash and no fact. A wait adds
  nothing to it. A live step adds to it only where it has an attack to resolve, which asks what
  is near the player, as `nearby` does (ADR 0022, C3), and `Core::replay` where it checks the
  kill of a resident (C8 there).
- **D4. Residents near the player are in `nearby`.** S4: a resident is an entity, of the kind
  `EntityKind::Resident`. `Core::entity`, `Core::nearby` and `Core::contents` give them at the
  time of `Core::time`, which has the live steps in it, but for those that the player killed
  (D2).
  - The parent is the home or the work building, and the site when they are on the way.
  - The position is on the ground, as that of every entity but a promoted item and, while it
    is flown, the ship ([ADR 0005](0005-core-api-facts-and-state.md), What a query gives).
- **S5. Only generated settlements have residents.** Nothing generated is in an authored site
  ([ADR 0004](0004-content-pack-format.md), D6). A settlement without a house, or without a
  workshop or a store, has none either: the generator gives none.
- **S6. Nothing is in a resident.** The code that looks for what an item or the player is in does
  not see them. If a save names one as the parent of an item, the item is in the site after the
  load ([ADR 0006](0006-save-format.md), W7).
- **S7. The residents are made from the buildings that the query has made of their site.** The `site`
  generator does not run again for them: `a_query_makes_the_buildings_of_a_site_once` in
  `crates/core/tests/core_api.rs`. What a query runs for promoted items is in
  [ADR 0006](0006-save-format.md), W7.
- **D5. No command targets a resident** in milestone 1. S9: a take of one gives `NoSuchItem`, as
  that of a building does.
- **Implementer: a query evaluates only the schedules that can matter.** `entity` evaluates that
  of the resident with the ID, `contents` of a building those of who lives or works there,
  `contents` of a site those of all its residents, and `nearby` those of all residents of each
  settlement that it reads. None of them evaluates that of a killed resident (ADR 0022, C7).
- **Implementer: a resident whose home or work building is not in the site is left out.** The
  standard generator gives no such resident, but another generator could. No query gives an error
  for that: what has no parent in the world is not in the world
  ([ADR 0005](0005-core-api-facts-and-state.md), D12), and an error would refuse every `nearby`
  around the settlement. So too a resident whose ID is not directly in the site, or whose shift
  does not start in the day and end on it: a kill copies their state into the save, and a load
  refuses such a state (ADR 0022, C8;
  `a_resident_with_what_no_resident_can_have_is_left_out`).

## Considered options

- **Shifts tied to the rotation alone (rejected).** See S1.
- **Residents who leave home before the shift starts (rejected).** They would not be "at home
  outside the shift" (#31, open question 1), and a walk could go past midnight.
- **A public query for a resident at any game time (rejected).** Milestone 1 uses none
  (AGENTS.md, rule 1).
- **Residents who are moved in steps (rejected).** `VISION.md` rules it out in A6, and a wait
  would take time in proportion to its length.

## Consequences

- **Buildings do not stop a walk,** as they do not stop the player (ADR 0008, D4), and several
  residents can be at one place: all who are at home in a house are at its centre.
- On a body that turns about as slowly as it goes round its star, an hour by the star is much
  longer than `rotation_period / 24`, so residents walk at another speed there.
- When a game starts, a resident whose shift has begun is at work already. They did not walk
  there.
- After a load into a changed world, the residents are where the generators and packs that are
  there now, and the time of the save, put them; a killed one stays dead (ADR 0022, C7). The
  generators did not change for the schedules, and the save format only by the fact and the line
  of a resident that the player killed ([ADR 0006](0006-save-format.md), D7).
- The walk is a line between two places in the site, so it reaches no farther than `SITE_REACH`
  (read), and `nearby` misses nobody.
- **Another `rotation_period` or orbit of the demo's planet can turn the acceptance test of A6 red
  though the schedules are right.** The test waits 615,600 s. Near a whole number of the planet's
  solar days everybody is where they were, and the test finds no settlement to look at. With a
  period of 88,000 s or 102,000 s it is red, with 95,000 s and today's 97,000 s green (run by a
  reviewer of PR #175). Whoever changes these numbers runs A6, and takes other ones if it is red.
  The test itself changes only by the owner's decision (AGENTS.md, rule 10).
- **Time of a query,** in a release build on the development host, with other work running on it
  (run: the median of 2,001 calls, for seeds 7 and 8, at one settlement each):

  | Query | Before #31 | 12 residents | 1,000 residents |
  | --- | --- | --- | --- |
  | `nearby(50.0)` in the settlement | 0.09 to 0.13 ms | 0.11 to 0.16 ms | 1.8 to 2.0 ms |
  | `entity` of a building there | 0.05 to 0.06 ms | 0.07 to 0.08 ms | 1.4 to 1.5 ms |
  | `entity` of a resident there | none | 0.07 to 0.08 ms | 1.4 to 1.5 ms |

  1,000 is the most that a pack can ask for. Most of that time goes into the generator, which
  makes all residents of a site for each query. `nearby(40_000.0)` at the same places went from
  45 to 47 ms to 53 to 57 ms with 12 residents (run, 21 calls).
- The way to the star is worked out again for each settlement that a query reads, and each time
  the core reads every `body` record of the setting, or on a generated body the bodies of its
  system (read). So `nearby` gets slower with the number of
  bodies. A setting with thousands of them could need the way kept for one query.

## Not verified

- Residents on x86_64 beyond those of the core's test targets `determinism` and `acceptance`, which
  the gate runs there under qemu (`scripts/gate.sh`). The code uses only what ADR 0002, D6, allows
  (the gate checks the bans), but the tests of residents in `crates/core/tests/core_api.rs`, among
  others, run on aarch64 only.
- How residents look to a player (A15).
