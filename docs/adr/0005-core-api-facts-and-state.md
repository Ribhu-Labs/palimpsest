# The core's API: commands, facts, state and the lookup

The client, the editors and every acceptance test drive the core through one surface,
and an acceptance test on `main` is the owner's contract (AGENTS.md, rule 10). A save
will hold what this surface stores. So we put a game behind one type, change what is stored
of it only by the start of a game, by commands, by the live steps that reach a time at which
something is due or in which something happens to what is stored, and by an answer of the narrator,
make every such change a fact with a cause, and compute what is generated each time it is asked
for (but for the lines that a core keeps,
[ADR 0021](0021-transport-network-and-fast-travel.md), D23).

The research team made decisions D1 to D12 on 2026-12-22 under AGENTS.md rule 12 (#26; D12 is
R8 of its comment), and D13 on the same day (#84). The points marked "implementer" were left
open there and settled while building it. "Run" and "read" mean what they mean in
[ADR 0002](0002-rust-workspace-determinism-and-ci-installs.md). #130 changed D5 on
2026-12-23: it named what the types do not stop, and its implementer ran what that list marks
"run". #142 changed the list on 2026-12-23, and added the point after it on the setting and
the generator set, which the research team decided. #29 brought the opening, D1, D3, D5, D7,
D10, D13 and one of the considered options in line with the live steps and their commit on
2026-12-24; [ADR 0008](0008-live-level-and-gravity.md) says what they are. #152 added the
queries `Core::setting`, `Core::ground` and `Core::gravity` to
[What a query gives](#what-a-query-gives) on 2026-12-24. #31 added residents to the kinds of
entity there on 2026-12-24. #32 brought the opening, D1, D3, D5, D10 and D13 in line with the
macro tick and its market on 2026-12-24; [ADR 0010](0010-macro-tick-and-market.md) says what
they are. #33 brought the opening, D1, D3, D4, D5, D10 and D13 in line with the narrator and its
fallback on 2026-12-24 and 2026-12-25; [ADR 0011](0011-narrator-interface.md) says what they are.
#275 pointed D12 at the resolver of bodies and added the queries `Core::sky`, `Core::body` and
`Core::system` to [What a query gives](#what-a-query-gives) on 2026-12-29. #290 brought D12 and
that section in line with the generated systems in the world on 2026-12-30. #291 added
`Core::flight` there, brought the point on `Core::gravity` in line with the flight of the ship and
added `FlightState` to D2 on 2026-12-30. #286 brought the opening, D1, D3, D5, D10 and D13 in line
with exposure and death on 2026-12-30, and D8 on 2026-12-31;
[ADR 0022](0022-life-wildlife-and-combat.md#exposure-protection-and-death) says what they are. #303
added the direction of an entity to that section on 2026-12-31. #285 added the purse to D10 on
2026-12-31. #310 brought D1, D5, D10 and D12 in line with attack and hunting on 2027-01-01
([ADR 0022](0022-life-wildlife-and-combat.md#attack-and-hunting)). #314 brought D1 in line with
animals that hurt on the same day
([ADR 0022](0022-life-wildlife-and-combat.md#animals-near-the-player)). #301 brought D5, D10 and
[What a query gives](#what-a-query-gives) in line with the suspended lines on 2027-01-02
([ADR 0021](0021-transport-network-and-fast-travel.md), D42 and D43).

## Decisions

- **D1. One type, `Core`.** `Core::new_game(setting, seed)` starts a game. State changes
  through `Core::command(Command)`, which returns the events that it caused, or an
  error, and then it has changed nothing, but for the commit of the live steps before it
  ([ADR 0008](0008-live-level-and-gravity.md), D10). It also changes
  - in a live step that reaches a whole game hour, by a commit and a macro tick
    ([ADR 0010](0010-macro-tick-and-market.md), P3);
  - in a live step that reaches the deadline of a consult, by a commit and the fallback, and in a
    `Core::pump` that finds the answer to one, by a commit and its outcome
    ([ADR 0011](0011-narrator-interface.md));
  - in a live step in which a thrown item lands, by a commit and the fact of the throw
    ([ADR 0022](0022-life-wildlife-and-combat.md), T4);
  - in a live step in which an attack of the player kills, by a commit and the fact `killed` (C5
    there);
  - in a live step that reaches the arrival of a ride, by the wait of a commit and the arrival
    ([ADR 0021](0021-transport-network-and-fast-travel.md), D37);
  - in a live step that changes what harms the player or in which they die, by a commit and, for a
    change, the fact `endured` ([ADR 0022](0022-life-wildlife-and-combat.md), E3 and E5);
  - in a live step in which an animal hurts the player, by a commit and the fact `endured` (N6
    there).

  A new game in a harm starts with an `endured` (E3 there).

  It changes in no other call. Reads are `&self` methods. The core does no file I/O apart from the
  loader reading packs.
- **D2. The API only grows.** `Command`, `Event`, the kinds of fact, the causes and the
  error types are `#[non_exhaustive]`, and so are `Player`, `Entity`, `EntityKind`,
  `ShipState` and `FlightState`. A later Issue adds a variant, a field or a method. It changes and
  removes none.
- **D3. Game time** is `GameTime`, a `u64` count of time units, for a time and for a
  duration. 60 units are one game second, and a standard day has 86,400 game seconds. Only a
  wait and the commit of live steps move the stored clock
  ([ADR 0008](0008-live-level-and-gravity.md), D8 to D10). One wait passes at most 30 standard days
  ([ADR 0010](0010-macro-tick-and-market.md), D8). Implementer: a wait
  that would pass the largest `u64` is an error, `EndOfTime`, as a consult at that time is. A wait
  of 0 is allowed, and goes into the log like any other: if the last fact is a `Waited` it changes
  nothing there, and else it is a fact (D13). A wait that the player does not live to the end of
  is cut there ([ADR 0022](0022-life-wildlife-and-combat.md), E5).
- **D4. A fact** is `{ seq, time, cause, kind }`. The causes are the player, a
  simulation rule by its name, and the narrator, whose facts hold a shift that the validator took
  ([ADR 0011](0011-narrator-interface.md), D3 and D4). Implementer: `seq` is the fact's place in the
  log, from 0. `time` is when it happened, and for a wait when the wait began. Its fields are
  private, and a constructor gives the cause: a fact of the player has no other one, and a macro fact
  never has that of the player. Among macro facts the types leave the pairing open: `Fact::by_rule`
  takes any name with any `MacroFact`, also with a shift of the narrator (run in a scratch crate, in
  the review of PR #220). No such fact gets into a game: `State::tick` takes the cause from the kind,
  and a replay and a load refuse a fact with another one.
- **D5. Rule 8 as types.** The state has private fields, in `crates/core/src/fact.rs`, the
  module that applies facts. Code anywhere else that sets one of those fields does not
  compile, not even in the rest of the core (run: "field `time` of struct `State` is
  private"). The cases known that the types do not stop are listed below. `Core::player`
  gives a reference that cannot be written through. Facts have two enums of kinds:
  `PlayerFact` may change an individual entity, and `MacroFact` may change macro state
  only. `Fact::by_rule` takes a `MacroFact` and nothing else, so this does not compile:

  ```rust
  fn a_rule_decides(kind: PlayerFact) -> Fact {
      Fact::by_rule(0, GameTime(0), "some-rule", kind)
  }
  ```

  ```text
  error[E0308]: mismatched types
       Fact::by_rule(0, GameTime(0), "some-rule", kind)
       -------------                              ^^^^ expected `MacroFact`, found `PlayerFact`
  ```

  The gate runs the same example, as a documentation test of `Fact`, beside a copy with a
  `MacroFact` that does compile. Implementer:
  - `MacroFact` has one variant for the rule `market`, `Markets`
    ([ADR 0010](0010-macro-tick-and-market.md), D4), one for the rule `transport`, `Lines`
    ([ADR 0021](0021-transport-network-and-fast-travel.md), D42), and two for the outcome of a consult,
    `NarratorShift` and `FallbackShift` ([ADR 0011](0011-narrator-interface.md), D4). `State::tick`
    in `fact.rs` makes the change of such a fact, as `State::act` does for one of the player, and
    takes its cause from its kind.
  - What the types do not stop, as far as is known. Nobody has shown that this list is
    whole: whoever finds another case adds it here and to the row. Review reads for these
    cases, by the row for rule 8 in
    [verification.md](../verification.md#keep-the-checks-honest). The row repeats this list,
    and a change to one is a change to the other:
    - Code in the core can still replace the whole state of a game by another one: the types
      guard the fields of a state, not the state as a whole. Run: a method of `Core` compiles
      that puts the state of a new game there, and so does one that puts there the state that
      `save::read` gives (the second by the implementer of #142).
    - Code in the core outside `fact.rs` can call `State::act` with a `PlayerFact`, or
      `State::act_on_ship`, which applies that of a take-off or a refit, where there is no command of the
      player, no live step, no commit of the player's live steps
      ([ADR 0008](0008-live-level-and-gravity.md), D9), no new game, no replay and no load of a
      save. If a
      rule does that, the log names the player as the cause (run, with a `Took` from a method of
      `Core` that is no command).
    - Code in a live step can apply a `killed` that no attack of the player made, and the log then
      names the player as the cause (read).
    - Code in the core outside `fact.rs` can call `State::tick` with a `MacroFact` where no macro
      tick runs, no consult has its outcome and no save is loaded. If a command does that, the log
      names a rule as the cause, or the narrator with a shift that the validator took for something
      else (read).
    - Code in `fact.rs` itself can change the state without a fact, or change an individual
      entity for a `MacroFact` (run: both compile).
  - Not a case of rule 8 (the research team, #142): the setting and the generator set of a
    game. They are fields of `Core`, not of the state. Giving a running game another
    setting changed no state (run by the implementer of #142: the same state hash, log and
    save lines after the header); it changed what queries compute, which is never stored,
    and the header of a later save, which says what a game was made with
    ([ADR 0006](0006-save-format.md), D5 and D8). `VISION.md` lets both differ between a
    save and a load with no fact (A4, A5). A game gets them when it is made and keeps them:
    the setting because packs are read-only at play time, the generator set because the
    generated layer is a generator's output for a seed and a generator version
    (`VISION.md`, State model). Code that changes either in a running game is a finding
    against that, not against rule 8. Since #410 a core keeps the generated lines of one body
    ([ADR 0021](0021-transport-network-and-fast-travel.md), D23) and would not make them anew
    after such a change, nor after a state with another seed takes the place of its own.
- **D6. The player** is an entity that a pack makes: a `player` record with a `body` and a
  `position` ([ADR 0004](0004-content-pack-format.md)). A position is the path ID of a body
  and three coordinates in metres from its centre, which turn with it. The region comes from
  the mapping of [ADR 0003](0003-path-ids-generators-and-world-scale.md), D6. Implementer:
  - **A game starts on the ground.** Of the position in the record only the direction from
    the centre counts, and the terrain of the seed gives the height. An author cannot know
    it: over the seeds 0 to 999 the ground at the start of the demo lies from 1,474 m below
    the reference radius to 1,429 m above it (run).
  - `new_game` fails if no pack has a player (`NoPlayer`), and if the ground is so far from
    the centre of the body that `f64` has no number for it (`NoGround`), which a pack can
    bring about with a radius of 1.7e308 m.
- **D7. Two commands,** `Teleport { to }` and `Wait { duration }`. Milestone 1 has no ships
  and no transport, so a teleport is how the client, the editors and the tests reach a
  place that is too far to walk to. Implementer: it goes to any position whose coordinates are
  finite and not all zero, on a body with regions, and leaves the player at that height, also
  above or under the ground. A star has no regions, so nobody goes there on foot; a ship can be
  there ([ADR 0020](0020-ships-flight-and-the-drive.md), D27).
  Other ways to a far place came later: the anomaly ([ADR 0012](0012-realms-and-anomalies.md), D3),
  and the ship, which can land at any site of its body
  ([ADR 0020](0020-ships-flight-and-the-drive.md), D13), and jump to another body (D24 there).
- **D8. A move right after a move replaces it.** A `Moved` fact says where the player is
  since when. While it is the last fact, the next move takes its place and its `seq`.
  `VISION.md` A3 needs it: a player who visits many regions, meets no harm, is hurt by no
  animal and touches nothing leaves one fact. That is not enough when time passes between the
  visits, so D13 says the same for moves with waits in between, and for waits. Together they are
  the one exception to a log that only grows.
- **D9. Lookup through layers.** `Core::entity(id)` and `Core::nearby(radius)` build an
  entity from the generators, with the setting's parameters, or from the authored records.
  Nothing generated is stored, and no query changes the state or adds a fact. The saved
  layer comes with the save (#27). Implementer: what they give is in
  [What a query gives](#what-a-query-gives).
- **D10. Replay.** `Core::replay(setting, seed, facts)` applies a log to a new game and
  reaches the same state. `Core::state_hash()` is the content hash (ADR 0002, D5) of the
  stored state, as a commit of the live steps now would leave it
  ([ADR 0008](0008-live-level-and-gravity.md), D12). So after a live step and before the
  next commit, a replay of `Core::facts()` reaches the state of the last commit, which has
  another hash (run). Implementer:
  - The hash covers the seed, the time, the player's ID, body and coordinates, the ship from its
    first take-off or refit on ([ADR 0020](0020-ships-flight-and-the-drive.md), D12), the player's money and
    ticket from the first fact of them on
    ([ADR 0021](0021-transport-network-and-fast-travel.md), D26), the ride while there is one
    (D33 there), and the ID,
    item kind and place of each promoted item ([ADR 0006](0006-save-format.md)), of one that is used
    up the ID and item kind alone ([ADR 0022](0022-life-wildlife-and-combat.md), D8), the ID, stock
    and price of each stored market ([ADR 0010](0010-macro-tick-and-market.md), P12), each
    suspended line with its hour ([ADR 0021](0021-transport-network-and-fast-travel.md), D42), the
    percentage of each shift by the ID of its market ([ADR 0011](0011-narrator-interface.md)), and
    of what was killed, the count and time of each hunted herd, the numbers of its animals that
    are dead and the ID, home, work and shift of each dead resident
    ([ADR 0022](0022-life-wildlife-and-combat.md), C9). It
    leaves out the fact log, the fields that [ADR 0006](0006-save-format.md), "Consequences", says
    do not go into it, and what the header of a save says of the format, the setting and the
    generators. The log is stored too, but it says
    how the state came about: a move and then a wait end at the same hash as the wait and then the
    move, and their logs differ. #26 asks that two waits end at the same hash as one that is as
    long. Since D13 their logs are the same too, if no fact of a rule or of the narrator comes
    between the two.
  - A replay checks each fact of the player as a command would, but for the limit of a wait and
    the wait of a boarding, makes an arrival itself ([ADR 0006](0006-save-format.md), D11), and
    compares each fact with the one that it made. It runs the macro ticks itself, and compares the
    facts of rules that these make with those in the log ([ADR 0010](0010-macro-tick-and-market.md), P4).
    It asks no narrator: when an outcome came, and what the narrator proposed, is taken from the log
    and checked ([ADR 0011](0011-narrator-interface.md), "Save, load and replay"). Where a thrown
    item landed is taken from the log too
    ([ADR 0022](0022-life-wildlife-and-combat.md), T5), and so is what an `endured` says (E3
    there). What a `killed` says is checked against the world, but for where an animal was
    (C8 there).
    A fact that is missing, has another time or `seq`, or goes to a place that the setting
    does not have is an error with its place in the log. So is a fact that D13 would have
    replaced or joined to another.
- **D11. Severity** medium, for the reasons in #26.
- **D12. Only what has a parent in the world is in the world** (#26, R8). The lookup keeps
  the invariant of ADR 0003, D2. It resolves an ID from the top down: a body that the resolver
  of bodies has (`Bodies`, `crates/core/src/system.rs`),
  a region of that body's grid, a site of that region (`Setting::sites_on`,
  `crates/core/src/setting.rs`), and then what is in the site. A generator runs only for a parent
  that was found that way.
  - Where a pack has a site, the generated site at its path is not in the world, and nothing
    generated is under that path, whichever layer an ID names.
  - `entity` gives `None` for an ID that is not in the world, and `nearby` lists no such
    entity. Without this rule it would answer: a generator is a pure function, and gives
    buildings for a site that does not exist too (run, in the tests of A6). A promoted item, or a
    promoted ship, is the exception: `entity` and `nearby` give it as long as the resolver has its body
    ([ADR 0006](0006-save-format.md), W7) and it is not used up
    ([ADR 0022](0022-life-wildlife-and-combat.md), D8).
  - A killed animal and a dead resident are in the world no longer (C6 and C7 there).
- **D13. Moves and waits do not pile up** (2026-12-22, #84). `VISION.md` A3 says that visiting
  many regions without touching anything does not grow the save, and a move or a wait is no
  touch (`CONTEXT.md`). With D8 alone, 100 teleports with a wait of 1 unit after each left 200
  facts (run). Now, where nothing harms the player, they leave three.
  - **The tail** of the log is the player's `Moved`, `Waited` and `Endured` facts at its end, back
    to the last fact of any other kind or to the start (#84 calls it the run). Nothing but the
    clock, the player's place, their health and what harms them changed while they were made: any
    other change is a fact (rule 8), and would end the tail.
  - **The tail has at most one `Moved`, one `Endured`, and no two `Waited` side by side.** So it
    has at most five facts, and can hold as many (`the_tail_can_hold_five_facts` in
    `crates/core/tests/life.rs`), three without the `Endured`. A new `Endured` takes that of the tail
    out, as a new `Moved` does that of its kind: it says what is left of the health and what harms
    since its time ([ADR 0022](0022-life-wildlife-and-combat.md), E3). A wait right after a
    `Waited` adds its
    duration to that fact, whose time stays, and so does the `Waited` of a commit
    ([ADR 0008](0008-live-level-and-gravity.md), D11). A new `Moved`, of a command or of a commit,
    takes the `Moved` of the tail out. If two `Waited` become neighbours by that, they become
    one, with the time of the first and both durations. Then the new `Moved` is added. `seq`
    stays the place in the log (D4), so a `Waited` behind the `Moved` that went gets a new one.
    No fact before the tail changes.
  - **Every fact that stays is true.** A `Waited` says how much time the player let pass from
    its time on, in waits, in live steps or in both
    ([ADR 0008](0008-live-level-and-gravity.md), D9). A `Moved` says where the player is since
    its time, and an `Endured` what they had left and what harms them since its time. What goes is
    where the player was and what harmed them before, while nothing else happened.
  - **A log in this form makes itself again in a replay,** fact by fact. No game has a log in
    another form, and a replay refuses one (D10). Implementer: for that, `Core::replay` also
    compares the `seq` of each fact with its place in the log that it was given. Two moves
    that both have the `seq` 0 passed before, because the second took the place of the first
    (run).
  - **Commands and events are the same as before** (D2). Only what `Core::facts` holds after
    them is not.
  - **The facts of a rule end the tail** (#32), and so do a consult and its outcome (#33). So the
    log grows with game time, with what the player touches, the ship at each take-off, jump,
    landing and refit among it, and with how often they ask for news, by at most five moves, waits and
    `Endured`s
    between two other facts, and not with the number of places that they walk or teleport to.
  - **Rejected:**
    - *Accept the growth.* A3 would then hold only for a player who never lets time pass between
      two places.
    - *A wait that is no fact.* The clock is stored state, and rule 8 allows no change of it
      outside a fact.
    - *Two facts, with the time of the `Moved` put at the end of the last wait.* The fact would
      then say something that is not so.
    - *One tail across the facts of rules.* Whether what a rule does may depend on where the
      player was is not decided, and nothing in milestone 1 needs it.

## What a query gives

- **Eight kinds of entity:** sites, buildings, containers, items, residents, vehicles, the ship
  ([ADR 0020](0020-ships-flight-and-the-drive.md), D11) and animals
  ([ADR 0022](0022-life-wildlife-and-combat.md), W8), each with its ID, kind and position, and the
  ship, an animal and a vehicle with their direction
  ([ADR 0018](0018-assets-of-milestone-2.md), D10). For any other ID `entity` gives `None`, also for that of a body, a
  region, a herd, a market or the player, which exist. The player and a market have queries of their own
  (`Core::player`, and `Core::market` of [ADR 0010](0010-macro-tick-and-market.md), P11), and
  `sky::position` says where a body is ([ADR 0007](0007-frames-and-celestial-motion.md), D4). Where a
  resident is follows from the game time ([ADR 0009](0009-lazy-resident-schedules.md)), and so
  does where a vehicle of a line is, which is an entity while it is on the ground
  ([ADR 0021](0021-transport-network-and-fast-travel.md), D8;
  `a_vehicle_near_the_player_is_an_entity_under_its_line` and
  `between_two_bodies_a_vehicle_is_on_no_ground` in `crates/core/tests/transport.rs`).
  While its line is suspended it stays where its run ends
  ([ADR 0021](0021-transport-network-and-fast-travel.md), D43).
- **An entity is on the ground,** but for an item in the air
  ([ADR 0022](0022-life-wildlife-and-combat.md), T3), a flier that acts (N2 there) and the ship
  while it is flown
  ([ADR 0020](0020-ships-flight-and-the-drive.md), D11). Generators and packs give a place in a site in metres from
  its centre, on a plane without a height (ADR 0003, Consequences). The core puts that plane
  against the reference sphere at the centre of the site, and moves each place straight up or
  down to the ground. The first axis points the way that `i` of the region grows. The second
  is a quarter turn to the left of it, seen from above.
- **`nearby` measures a straight line** from the player, so nothing on the ground is near a
  player who is far above or below it. The ship that is flown is where the player is, so it is
  near at every height ([ADR 0020](0020-ships-flight-and-the-drive.md), D11). It gives a list in
  the order of the IDs. For a radius that is negative or NaN the list is empty.
- **It reads every region that can matter,** also on another face of the body, and not only
  the neighbours of the player's region, because no list of neighbours is right for every
  radius. A property test compares it with every entity of a small moon.
- **It reads at most 1,000 regions,** and else gives the error `TooWide`, because an answer
  that leaves things out looks like a right one. The animals are bounded in another way
  ([ADR 0022](0022-life-wildlife-and-combat.md), W9). On the demo planet that allowed a radius
  between 26 and 46 km at the 62 places tried (run). A pack chooses the size of a region, and
  the time a query takes grows with their number.
- **`Core::setting` gives the setting** that the game was made with or loaded into, as a
  reference that cannot be written through (#152). With it a caller asks the core's own
  functions about this game: `sky::sky`, with the player's position and `Core::time`, and
  `Frame::surface`, through `Setting::body` and `Region::at`. So there is one accessor, and no
  wrapper for each function. `Core::sky` is the exception, by the next point. `sky::sky` and
  `Setting::body` know the bodies of packs alone (#290).
- **`Core::sky`, `Core::body` and `Core::system` go through one resolver of bodies** (#275),
  `Bodies` in `crates/core/src/system.rs`, and so do the lookup, the live step, the schedule and
  the commands, `Core::environment`, `Core::species`, `biome` and `trip` (#379), `Core::herds`, and `Core::ports`
  (#289). The bodies
  of generated systems come in there (#290, [ADR 0019](0019-generated-systems.md), D16). `Setting` still reads a body of a pack from its
  record, in its checks at the load and in `Setting::body`, `sites`, `environment` and
  `habitat`. `sky::position`, `sky::orientation`, `sky::sky`, `Setting::body` and
  `Setting::sites` keep their signatures, for authored systems.
  `Setting::body_in_game` gives the radius and the regions of a body of any system,
  `Setting::habitat_in_game` the environment of one that can have wildlife,
  `Setting::region_chances_in_game` the chances of `region` on a body (ADR 0019, D15), and
  `Core::system_position` the place of a generated system in its realm (ADR 0019, D17).
  `Core::body` gives what a body is, not where it is at a time. The test
  `the_core_gives_every_body_and_its_sky_as_sky_and_setting_do` in
  `crates/core/tests/core_api.rs` compares the queries with `sky` and `Setting`.
- **`Core::systems_near` gives the systems in reach** of the player's system, and `Core::system`
  the bodies of one, each with a name and a kind to choose by
  ([ADR 0019](0019-generated-systems.md), D6 and D19; #297).
- **`Core::ground` gives the place on the ground** straight above or below a position, with the
  terrain of this game's seed and generators (#152). A live step puts a player on foot, not on a
  ride, who is more than 1 mm below the ground, and neither walks nor jumps, at the same place
  ([ADR 0008](0008-live-level-and-gravity.md), D4). It is `None` where `Core::region` gives
  `None`: at the centre of the body, for coordinates that are not finite, and for a body that
  the game does not have or that has no regions. Implementer: also where the ground is so
  far from the centre that `f64` has no number for it (D6).
- **`Core::grounds` gives the ground under many places** of one body at once, as coordinates,
  each as `Core::ground` gives it (#302;
  `the_ground_under_many_places_is_that_under_each_alone`). It makes a generated system and the
  terrain once for all of them
  (`the_ground_under_many_places_makes_the_system_and_the_terrain_once`).
- **`Core::gravity` gives the gravity under the player** in m/s^2 (#152). It is the number that
  a live step on foot uses, from the same function ([ADR 0008](0008-live-level-and-gravity.md), D3),
  and aboard the ship that at the ship's height ([ADR 0020](0020-ships-flight-and-the-drive.md),
  D21). Where a step on foot is refused for want of it, the query gives the same error: `NoSuchBody`
  or `Lacks`. A pack can give a `gm` and a `radius` with which the number is infinite or 0 (run),
  since the loader takes each from the smallest normal `f64`, about 2.2e-308, to the largest.
  A step takes it as it is, so the query refuses none (read).

- **`Core::flight` gives the flight of the ship** while the player is aboard, and `None` on foot
  ([ADR 0020](0020-ships-flight-and-the-drive.md), D21).

## Considered options

- **An index of what is where (not now).** #26 asks to measure first. In a release build on
  the development host, `nearby` on the demo planet took about 0.1 ms or less for 50 m, 0.6 ms
  for 3 km and 47 ms for 40 km, which gave about 20,000 entities, and `entity` took less than
  0.03 ms (run, two seeds, two places, before residents;
  [ADR 0009](0009-lazy-resident-schedules.md) has the times with them).
- **Entities at the reference radius (rejected).** That needs no terrain, but the player
  walks on the ground (#29), up to kilometres above or below them.
- **A player who starts exactly where the record says (rejected).** With almost every seed
  that is inside the ground or in the air (D6).
- **A setting that must have a player (rejected).** A mod alone could then not be loaded and
  checked.

## Consequences

- A new command, fact, cause, event or kind of entity is a new variant. A `match` outside the
  core needs an arm for the ones to come.
- Every state field that a later Issue adds goes into `State::hash`.
  [ADR 0006](0006-save-format.md), "Consequences", names the exceptions. Nothing but a test and
  review sees that a field of `State` is missing from the hash.
- `nearby` reads every authored site of the player's body, whatever the radius, because a pack
  can put a thing any distance from the centre of its site. With thousands of authored sites
  that needs an index.
- The core knows how far a generator puts things from the centre of a site: `SITE_REACH` in
  `crates/core/src/lookup.rs`, 60 m. A larger layout has to raise it, or `nearby` can miss
  what lies in another region than its site. A test sees a value of 30 m, and not one of 45 m
  (run).

## Not verified

- Queries and commands on x86_64 beyond those of the core's test targets `determinism` and
  `acceptance`, which the gate runs there under qemu (`scripts/gate.sh`): the tests in
  `crates/core/tests/core_api.rs`, among others, run on aarch64 only.
- How long a query takes in the client with many entities near.
  [ADR 0016](0016-client-rendering-and-floating-origin.md) has the times at the start of the
  demo.
