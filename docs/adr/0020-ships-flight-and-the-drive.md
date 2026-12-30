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
  AGENTS.md rule 12 in #341, and the test `a_step_turns_the_ship_and_then_thrusts` holds it.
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
  and a place under the floor is one where the flight step never leaves a ship. Only the ground where
  the ship arrives counts, not the highest that the body could have, and pack validation refuses no
  such body. The research team decided this on the owner's behalf in #385; the test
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
  changes it yet. The first take-off promotes the ship; until then it is what the packs give, at its
  site, with full tanks. A module kind that no pack has now weighs and pushes nothing
  (`a_promoted_ship_is_kept_in_a_changed_world` in `crates/core/tests/saves.rs`). The hull weighs
  nothing where no pack has the ship's record now
  (`a_ship_whose_record_is_gone_has_a_hull_that_weighs_nothing` there).
- **D13. The places.** `TakeOff` needs the player within 15 m of the ship and puts it straight up
  where D8 has a ship arrive. Implementer: where that height or the ground under the ship is more
  than any number, on a body whose radius is near the largest `f64`, it is refused with
  `NoSuchPlace`, as a teleport there would be (`a_take_off_to_no_place_changes_nothing` and
  `a_take_off_without_ground_under_the_ship_changes_nothing` in `crates/core/tests/core_api.rs`). `Land` takes any
  site of the body that the ship is at and puts ship and player on the ground 50 m from its centre,
  along the second axis of its plane: along that one the lots of a generated site end 34 m out,
  along the first 46 m (`building_slots` in `crates/core/src/generators.rs`). The loader does not
  check that an authored site is clear there; those of the demo are checked by a test. The fact
  stores the place and the fuel, as that of a drop stores its place. Landing is at sites only.
- **D14. Time.** Each takes 30 game minutes: a wait, with the macro ticks and the fallback that it
  reaches, then the fact. The clock still moves only by a wait.
- **D15. Lifting.** Both are refused where the ship could not push upwards with 1.5 times the gravity
  at the surface, `thrust / 2 / mass` (D5), so nobody lands where they could not leave. A changed
  pack can still make a landed ship too heavy.
- **D16. Aboard,** `Take`, `Drop`, `UseAnomaly` and `ConsultNarrator` are refused, as the Issue
  decides (a place high above a market counts as at it), and so are a throw and `TakeOff`. A live
  step holds the ship still and moves the clock, whatever the input, until the ship is flown in live steps. `Teleport`
  moves ship and player; `Wait`, `Sleep` and `Use` are as on foot. An item thrown before the
  take-off flies on and lands as [ADR 0022](0022-life-wildlife-and-combat.md), T2, says, and until
  then what T3 refuses of it is refused as that. The tests in `crates/core/tests/core_api.rs` are
  `what_is_refused_aboard_changes_nothing`, `what_the_player_may_do_aboard` and
  `an_item_thrown_before_a_take_off_lands_while_aboard`.
- **D17. A changed world.** The load report has no line for a landed ship whose site the world no
  longer has (`a_landed_ship_whose_site_is_gone_is_in_its_region` in `crates/core/tests/saves.rs`).
  What a load refuses is in ADR 0006, D13. Implementer: where a changed pack gives the
  ID that the saved player has to a ship that has not flown, the game has no ship, so that it
  writes no save with two such lines (`a_ship_with_the_id_of_the_saved_player_is_none` in
  `crates/core/tests/saves.rs`).
- **D18. What the acceptance test of B6 relies on**
  (`crates/core/tests/acceptance/b6_take_off_and_landing.rs`): the setting
  `crates/core/tests/fixtures/saves/v1-ship` with seed 7, that a teleport aboard takes the ship along
  (D16), the 30 minutes (D14), that each of 100 live steps aboard gives no event and passes 24 time
  units, and that a landing puts ship and player at one place on the ground 45 to 60 m from the
  centre of the site (D13), where the save then loads with no difference reported and has the ship
  as an entity in that site. It does not ask where the steps aboard leave the ship, but `Land` has to
  take the yard from there.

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
- **A landing anywhere on a body (rejected)** by the Issue: at sites only.
- **Bounds from paper alone, or from a measurement alone (rejected).** Paper does not see what the code
  does, and a measurement does not say what a bound should grow with.

## Not verified

- Steps on x86_64. They use only what [ADR 0002](0002-rust-workspace-determinism-and-ci-installs.md),
  D6, allows (the gate checks the bans), but the gate runs these tests on aarch64 alone, in a debug
  build. The Issue that flies the ship in live steps brings that run.
- How the numbers feel: the owner judges that when the ship can be flown.
- What a step costs.
- That the ceiling of a body stays clear of its moons, for bodies that a pack makes.
