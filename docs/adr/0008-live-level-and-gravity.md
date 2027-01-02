# The live level: steps, walking, and the gravity of each body

`VISION.md` wants a player who walks on a planet, a gravity for each body that changes
walking, jumping and falling, of which A8 asks for the fall, and a sky that a human can watch
move (A15). So the core moves the player in steps of a fixed length, which the client asks for
on every physics frame. No step is stored: before a command, at a whole game hour, at the outcome of
a consult, when a thrown item lands, when an attack kills, when an animal hurts the player, when
what harms the player changes or they die, and for a save, the steps so far become two facts.

The research team made decisions D1 to D7 on 2026-12-22 under AGENTS.md rule 12 (#29), D8 to
D13 on 2026-12-23 and D14 on 2026-12-24, in comments there. The points marked "implementer"
were left open there and settled while building it. The research team read those points
before the PR and let them stand (#29, comment of 2026-12-24). #152 changed on 2026-12-24
what the opening says of A8, and added `Core::gravity` to D3, the axes of the region of the
step to D2, the jump that waits to the point on a teleport, and the point on the test of A8
to Consequences. #32 changed the opening, D8, D10, D11 and one point of Consequences on 2026-12-24
for the macro tick, and #33 the opening, D6, D8, D10, D11 and that point for the narrator. #267
made walking follow gravity in D5 on 2026-12-29, as the research team had decided there and the
owner confirmed (criterion B23 of milestone 2). #291 brought D2, D3, D4, D8, D11, the points after
D14 and on a teleport, one point of Consequences and one of "Not verified" in line with the flight
of the ship on 2026-12-30. #286 changed the opening, D10 and D11 for exposure and death on that
day. #310 brought the opening, D2, D6 and D10 in line with attack and hunting on 2027-01-01
([ADR 0022](0022-life-wildlife-and-combat.md#attack-and-hunting)). #314 brought the opening,
D10 and D11 in line with animals that hurt on 2027-01-01
([ADR 0022](0022-life-wildlife-and-combat.md#animals-near-the-player)). "Run" and
"read" mean what they mean in [ADR 0002](0002-rust-workspace-determinism-and-ci-installs.md).

The words "live step" and "commit" are in [CONTEXT.md](../../CONTEXT.md). The code is in
`crates/core/src/live.rs`.

## Decisions

- **D1. `Core::step()` runs one live step:** 1/60 s of motion, in which the game clock moves
  24 time units. So game time runs 24 times as fast as the player's motion: a game hour passes
  in 150 s of play, and a standard day in one hour. At 1:1 a day would take 24 hours, and a
  human has to be able to watch the sky move (A15). A fall is measured in live seconds, which
  is steps / 60. The length of a step is a constant, and nothing measures how long a frame
  took.
- **D2. Input is transient.** `Core::set_move_input(direction, heading)` and `Core::jump()` set
  what the next steps do, and are no facts. So does `Core::throw`, which came later
  ([ADR 0022](0022-life-wildlife-and-combat.md), T1) and `Core::attack` (C1 there), and so does
  `Core::set_flight_input`, for the
  steps aboard ([ADR 0020](0020-ships-flight-and-the-drive.md), D20). Implementer:
  - `direction` is `[right, forward]`, as seen from the heading. A length of 1 is walking
    speed, a shorter one is slower, and a longer one is no faster, so nobody is faster along a
    diagonal. It stays until the next call.
  - `heading` is an angle in radians from north to east, along the axes of the middle of the
    player's region. They are the axes of the region that the player is in when the step is
    taken, so a player who walks into another region walks along that one's from then on (run,
    in a test). The sky query has the same axes, and the client draws along them
    ([ADR 0007](0007-frames-and-celestial-motion.md), D4 and Consequences). Those of the
    player's own place turn round quickly near a pole and have no north on it.
  - The way is then along the player's own horizon, at the full speed, also far from the
    middle of a large region.
  - If one of the three numbers is not finite, the player stands still. The input can come
    from a device, and a position that is no number could not be saved.
  - A jump counts for the next step that is not refused, and for no other. In the air it does
    nothing, and is not kept for the landing.
- **D3. Gravity** is `gm / radius^2` of the body that the player is on, from its record or, for a
  generated body, from the generator `system` ([ADR 0019](0019-generated-systems.md), D16), and
  points at the centre of the body. On foot, and for what is thrown, it is the same at every height,
  and `Core::gravity` gives it; aboard the ship it is that at the ship's height
  ([ADR 0020](0020-ships-flight-and-the-drive.md), D21). A step is semi-implicit Euler: the speed
  changes first, and the new speed moves the player. In the game of seed 7 a fall from 10 m took 106
  steps on the demo's planet and 220 on its moon, where `sqrt(2 h / g)` is 106.3 and 220.0 steps
  (run).
- **D4. The ground** is the radius of the body plus the height of the `terrain` generator under
  the player. Nothing else is solid in milestone 1, so a player walks through buildings.
  Implementer:
  - A player who walks follows the ground up and down, however steep it is, and does not fall
    off a slope (no slope limit in milestone 1: the research team, open question 2 of #29). The
    speed is that over the ground as seen from above.
  - A player without a vertical speed who is at most 1 mm above the ground is on it, and a fall
    ends when it comes that near. Without such a margin, rounding decides whether a player who
    stands is falling. A player on the ground without input stays at the same coordinates, to
    the last bit.
  - **A step puts a player who is below the ground on it,** straight above. That is no landing
    and gives no event. A teleport can put a player there. A game does not start there (ADR
    0005, D6).
  - The input moves the player in the air as on the ground. On foot the live state has no speed but
    the vertical one (D8), so without that a jump could only go straight up. Whoever meets a
    rising ground in the air has landed there.
- **D5. First values:** walking 4 m/s, and 3 m/s upwards at the start of a jump. A jump goes
  0.68 m high on the demo's planet and 3.0 m on its moon (run).
  - **Walking follows gravity.** The walking speed of a body is `4 m/s * sqrt(min(g, g0) / g0)`,
    with `g0 = 6 m/s^2` and `g` that of D3, and never below 1.5 m/s. A body without `gm` gives
    4 m/s. So on the demo's planet it stays 4 m/s, bit for bit, and on its moon it is about
    2.0 m/s (worked out). A resident on their way has the same speed
    ([ADR 0009](0009-lazy-resident-schedules.md), S3). The function is `walk_speed` in
    `crates/core/src/live.rs`. The tests are `crates/core/tests/acceptance/b23_gravity_and_walking.rs`
    and, in `crates/core/tests/core_api.rs`, `a_player_walks_at_the_speed_of_the_body`, for the
    least speed `walking_is_as_fast_far_from_the_middle_of_a_region`, and for a body without `gm`
    `a_resident_is_at_home_at_work_or_on_the_straight_way`.
- **D6. Events.** `step` gives what happened in it. So far that is `Event::Landed`: the player
  was in the air and is on the ground. And it is `Event::DemandShifted`, if the step reaches the
  deadline of a consult ([ADR 0011](0011-narrator-interface.md)). And it is `Event::ItemLanded`
  for a thrown item that came down ([ADR 0022](0022-life-wildlife-and-combat.md), T4), and
  `Event::Hit` or `Event::Killed` for an attack that hit (C5 there), and `Event::Hurt` for an
  animal that hit the player (N6 there). `nearby` and the other queries of the game follow the
  player and the clock (D12), and give an animal that acts where it is
  ([ADR 0022](0022-life-wildlife-and-combat.md), N1). For them a core keeps the generated lines of
  one body ([ADR 0021](0021-transport-network-and-fast-travel.md), D23).
- **D7. Severity** medium, for the reasons in #29.
- **D8. The time of live steps is live state until the commit.** A step does not move the
  stored clock. The steps since the last commit are counted beside the live position, the
  vertical speed and the flight of the ship, outside the state, and no save has the count. So the
  fields of the state still change only in `State::act`, in `State::act_on_ship`, which applies the
  fact of a take-off or a refit, and in `State::tick` for a macro tick or the outcome of a consult
  ([ADR 0005](0005-core-api-facts-and-state.md), D5).
- **D9. The commit is two facts of the player,** in this order, if there was a step since the
  last commit, and else none:
  1. `Waited`, for 24 units for each step, at the stored time, which is when the steps began;
  2. `Moved`, to the live position, at the new time.

  A `Moved` says where the player is since its time (ADR 0005, D13), which is true only at the
  end of the steps. Both are written also when the player ends where they began. That costs one
  fact and makes D11 hold. On a ride the commit is the `Waited` alone
  ([ADR 0021](0021-transport-network-and-fast-travel.md), D36).
- **D10. When.** Before a command does anything, in a step that reaches a whole game hour, the
  deadline of a consult or the arrival of a ride
  ([ADR 0021](0021-transport-network-and-fast-travel.md), D37), or in which a thrown item lands
  ([ADR 0022](0022-life-wildlife-and-combat.md), T4), in a step in which an attack kills (C5
  there), in a step in which what harms the player
  changes or they die (E3 and E5 there), in a step in which an animal hurts the player (N6 there), in a
  `Core::pump` that finds the answer to the open one,
  and for a save. `Core::facts` shows the log as the last commit left it. A command that fails leaves the
  commit before it in the log.
  - The step that reaches a whole hour commits also if the macro tick after it changes nothing
    ([ADR 0010](0010-macro-tick-and-market.md), P3).
  - A `Core::pump` that finds nothing, or an answer to another consult, commits nothing
    ([ADR 0011](0011-narrator-interface.md)).
  - `Core::save` reads the game and does not change it. The bytes are those of the game as a
    commit at that moment would store it, and the log of the running game stays as it was.
    Implementer: for that, and for the state hash, the core commits into a copy of the state.
    That takes time in proportion to the state, the log included, and only if there was a step
    since the last commit.
- **D11. The log does not depend on where the commits fell.** The rule for moves and waits
  (ADR 0005, D13) joins the `Waited` of two commits, and the second `Moved` takes the first one
  out. So a player who walks for hours, touches nothing, asks for no news, meets no harm
  and is hurt by no animal leaves at most two facts before each fact of a rule in that time and two after the last
  ([ADR 0010](0010-macro-tick-and-market.md), D11). A harm and a hurt add `endured`s
  (ADR 0005, D13). A commit changes
  nothing in the motion: a fall goes on after it (run, in a test, with a wait in the middle), and
  so does a flight (`the_log_of_a_flight_does_not_depend_on_where_the_commits_fell`).
- **D12. Queries read the live game.** `Core::time` has the steps in it, `Core::player` is where
  the steps brought the player, and `Core::state_hash` is that of the state as a commit now
  would store it. So a commit changes the answer of no query but `Core::facts`.
- **D13. A step past the largest `u64` is refused** with `EndOfTime`, and changes nothing. So a
  commit cannot fail. Implementer: a step answers as a command does, with events or a
  `CommandError`.
- **D14. A step on a body without `gm` is refused** and changes nothing. `gm` is optional in a
  record. Implementer: the error is `CommandError::Lacks`, and its text names the body and the
  field, as that of the sky query does.
- **Aboard the ship a step flies the ship,** and the player with it
  ([ADR 0020](0020-ships-flight-and-the-drive.md), D19). The walking and the jump of D2, and the
  falling of D3 and D4, are for a player on foot, and so is D14: over a body without `gm` the ship
  holds still (ADR 0020, D22). A ship also flies at a body without regions, where nobody walks (D27
  there).
- **On a ride a step takes the player along with the vehicle.** D2 to D4 and D14 are not for
  them ([ADR 0021](0021-transport-network-and-fast-travel.md), D36).
- **Implementer: a step to no place is refused** with `NoSuchPlace`, and changes nothing. A
  teleport takes any finite coordinates, and a pack nearly any radius, `gm` and ground, so a step
  can lead to a number that is not finite, or to the centre of the body. For example it is
  refused for a player whose distance from the centre is more than the largest `f64`.
- **Implementer: a teleport ends a fall.** The player is at the new place at rest, and falls from
  there if it is in the air. The input stays, a jump that waits included. The use of an
  anomaly is a teleport too ([ADR 0012](0012-realms-and-anomalies.md), D3). A take-off ends a
  fall too: aboard the player is at rest
  (`a_jump_under_way_at_a_take_off_does_not_go_on_after_the_landing` in
  `crates/core/tests/core_api.rs`). A teleport aboard, a take-off and a jump leave the ship at
  rest and level, and the flight input stays (ADR 0020, D20). A command that does not
  move the player leaves the motion alone: while a wait passes, a player in the air stays where they
  are, and falls on with the next step.

## Considered options

- **One fact for each step (rejected).** The save would grow with every frame.
- **A new kind of fact for live time (rejected).** `Waited` already says that the player let a
  time pass. A second kind would be a second way to move the clock, outside ADR 0005, D13.
- **The time inside the `Moved`, or no fact for it (rejected).** The clock would move without a
  `Waited`, against rule 8, and a replay would not reach the same time.
- **No gravity where `gm` is missing (rejected).** A missing number is not 0, and the author of
  the pack would see a player who floats, and no reason.
- **A loader that asks for `gm` on every body with regions (rejected).** The files of the sample
  save may not change ([ADR 0006](0006-save-format.md), D15), and their bodies have none.
- **A physics engine (rejected).** #29 rules it out, and one point over a height needs none.
- **A walking speed above 4 m/s in higher gravity (rejected).** It would change every recorded
  walk on the demo's planet (#267).

## Consequences

- A save in the middle of a fall has neither the speed nor the input. After a load the player
  is at rest, and falls again from there. The research team accepts that for milestone 1
  (#29, comment of 2026-12-24): the speed in a save would be another save format (AGENTS.md,
  rule 7), and no acceptance criterion of milestone 1 saves in a fall.
- The same holds for a flight: a save has neither the ship's velocity nor its attitude nor the
  flight input ([ADR 0020](0020-ships-flight-and-the-drive.md), D20).
- The test of B23 relies on the demo's planet and moon giving walking speeds that differ by
  more than a tenth: it is red otherwise, so whoever changes the `gm` or `radius` of one of the
  two runs it. It also relies on a walk of 600 steps from the start of a game having no event,
  and on the distances of the two walks over the ground, as seen from above (D4), being in the
  ratio of the speeds to within 1 in 1,000.
- **Another time scale** is one constant, and no other save format.
- The macro tick runs in the step in which the clock reaches a whole game hour, and the commit comes
  first ([ADR 0010](0010-macro-tick-and-market.md), P3). So the log has the move of that step before
  the facts of the rules, though the hour can be up to 23 units earlier. The same holds for the
  deadline of a consult ([ADR 0011](0011-narrator-interface.md)).
- Each step of a player on foot makes the terrain of their body again. A walking step took 1.6
  to 1.7 microseconds in a release build on the development host, and 51 in a debug build (run,
  100,000 steps on the demo's planet and on its moon).
- The test of A8 asserts before every step of a fall that the player is more than 10 mm up,
  and a fall ends only within 1 mm. Today the last step before the landing ends 142 mm up on
  the demo's planet and 45 mm on its moon (worked out from `gm`, `radius` and the 10 m of
  the test). With another `gm` or `radius` for one of the two bodies that step can end
  between 1 and 10 mm up, and then A8 is red with correct gravity: near today's values the
  chance is about 1 in 20 for the planet and 1 in 10 for the moon. Whoever changes those
  numbers runs A8 and takes other ones if it is red. The test itself changes only by the
  owner's decision (AGENTS.md, rule 10).
- The margin of 1 mm is for bodies up to the size of a planet or a star. At 1e12 m from a
  centre, neighbouring numbers are already 0.12 mm apart (worked out).

## Not verified

- Steps on x86_64 beyond those of the tests that the gate runs there, under qemu. The scripted walk
  and the scripted flight of `crates/core/tests/determinism.rs` are among them.
- How the speeds, the time scale and the jump feel to a player (A15).
- How long a save takes after a step in a game with a very long log.
