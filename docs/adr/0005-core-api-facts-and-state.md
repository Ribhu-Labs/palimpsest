# The core's API: commands, facts, state and the lookup

The client, the editors and every acceptance test drive the core through one surface,
and an acceptance test on `main` is the owner's contract (AGENTS.md, rule 10). A save
will hold what this surface stores. So we put a game behind one type, change it only by
commands, make every change a fact with a cause, and compute what is generated each time
it is asked for.

The research team made decisions D1 to D12 on 2026-12-22 under AGENTS.md rule 12 (#26; D12
is R8 of its comment). The points marked "implementer" were left open there and settled
while building it. "Run" and "read" mean what they mean in
[ADR 0002](0002-rust-workspace-determinism-and-ci-installs.md).

## Decisions

- **D1. One type, `Core`.** `Core::new_game(setting, seed)` starts a game. State changes
  only through `Core::command(Command)`, which returns the events that it caused, or an
  error, and then it has changed nothing. Reads are `&self` methods. The core does no file
  I/O apart from the loader reading packs.
- **D2. The API only grows.** `Command`, `Event`, the kinds of fact, the causes and the
  error types are `#[non_exhaustive]`, and so are `Player`, `Entity` and `EntityKind`. A
  later Issue adds a variant, a field or a method. It changes and removes none.
- **D3. Game time** is `GameTime`, a `u64` count of time units, for a time and for a
  duration. 60 units are one game second, and a standard day has 86,400 game seconds. Only a
  command moves the clock. Implementer: a wait that would pass the largest `u64` is an
  error, `EndOfTime`. A wait of 0 is allowed, and is a fact like any other.
- **D4. A fact** is `{ seq, time, cause, kind }`. The causes are the player, and a
  simulation rule by its name. Implementer: `seq` is the fact's place in the log, from 0.
  `time` is when it happened, and for a wait when the wait began. Its fields are private,
  so that a cause and a kind that do not belong together cannot be put into one.
- **D5. Rule 8 as types.** The state has private fields, in `crates/core/src/fact.rs`, the
  module that applies facts. A change anywhere else does not compile, not even in the rest
  of the core (run: "field `time` of struct `State` is private"). `Core::player`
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
  - `MacroFact` has no variant yet, because there is no macro state, so no fact of a rule
    can be made. The macro tick (#32) adds the first one.
  - What the types do not stop: code in the core can still replace the whole state by that
    of a new game (run: it compiles). Review reads for that.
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
  place. Implementer: it goes to any position whose coordinates are finite and not all zero,
  on a body with regions, and leaves the player at that height, also above or under the
  ground. A star has no regions, so nobody can go there yet.
- **D8. A move right after a move replaces it.** A `Moved` fact says where the player is
  since when. While it is the last fact, the next move takes its place and its `seq`. This is
  the one exception to a log that only grows. `VISION.md` A3 needs it: a player who visits
  many regions and touches nothing leaves one fact.
- **D9. Lookup through layers.** `Core::entity(id)` and `Core::nearby(radius)` build an
  entity from the generators, with the setting's parameters, or from the authored records.
  Nothing generated is stored, and no query changes the state or adds a fact. The saved
  layer comes with the save (#27). Implementer: what they give is in
  [What a query gives](#what-a-query-gives).
- **D10. Replay.** `Core::replay(setting, seed, facts)` applies a log to a new game and
  reaches the same state. `Core::state_hash()` is the content hash (ADR 0002, D5) of the
  stored state. Implementer:
  - The hash covers the seed, the time, and the player's ID, body and coordinates. It leaves
    out the setting and the fact log. The log is stored too, but two waits are two facts, and #26 asks that
    they end at the same hash as one wait that is as long.
  - A replay checks each fact as a command would, and compares it with the one that it made.
    A fact that is missing, has another time or `seq`, or goes to a place that the setting
    does not have is an error with its place in the log.
- **D11. Severity** medium, for the reasons in #26.
- **D12. Only what has a parent in the world is in the world** (#26, R8). The lookup keeps
  the invariant of ADR 0003, D2. It resolves an ID from the top down: a body that a pack has,
  a region of that body's grid, a site that `Setting::sites` gives for that region, and then
  what is in the site. A generator runs only for a parent that was found that way.
  - Where a pack has a site, the generated site at its path is not in the world, and nothing
    generated is under that path, whichever layer an ID names.
  - `entity` gives `None` for an ID that is not in the world, and `nearby` lists no such
    entity. Without this rule it would answer: a generator is a pure function, and gives
    buildings for a site that does not exist too (run, in the tests of A6).

## What a query gives

- **Four kinds of entity:** sites, buildings, containers and items, each with its ID, kind
  and position. For any other ID `entity` gives `None`, also for that of a body, a region or
  the player, which exist. The player has a query of its own. Residents come with #31, and
  bodies get positions with #28.
- **An entity is on the ground.** Generators and packs give a place in a site in metres from
  its centre, on a plane without a height (ADR 0003, Consequences). The core puts that plane
  against the reference sphere at the centre of the site, and moves each place straight up or
  down to the ground. The first axis points the way that `i` of the region grows. The second
  is a quarter turn to the left of it, seen from above.
- **`nearby` measures a straight line** from the player, so nothing is near a player who is
  far above or below the ground. It gives a list in the order of the IDs. For a radius that
  is negative or NaN the list is empty.
- **It reads every region that can matter,** also on another face of the body, and not only
  the neighbours of the player's region, because no list of neighbours is right for every
  radius. A property test compares it with every entity of a small moon.
- **It reads at most 1,000 regions,** and else gives the error `TooWide`, because an answer
  that leaves things out looks like a right one. On the demo planet that allowed a radius
  between 26 and 46 km at the 62 places tried (run). A pack chooses the size of a region, and
  the time a query takes grows with their number.

## Considered options

- **An index of what is where (not now).** #26 asks to measure first. In a release build on
  the development host, `nearby` on the demo planet took about 0.1 ms or less for 50 m, 0.6 ms
  for 3 km and 47 ms for 40 km, which gave about 20,000 entities, and `entity` took less than
  0.03 ms (run, two seeds, two places).
- **Entities at the reference radius (rejected).** That needs no terrain, but the player will
  walk on the ground (#29), up to kilometres above or below them.
- **A player who starts exactly where the record says (rejected).** With almost every seed
  that is inside the ground or in the air (D6).
- **A setting that must have a player (rejected).** A mod alone could then not be loaded and
  checked.

## Consequences

- A new command, fact, cause, event or kind of entity is a new variant. A `match` outside the
  core needs an arm for the ones to come.
- Every state field that a later Issue adds goes into `State::hash`. Nothing but a test and
  review sees one that is missing.
- `nearby` reads every authored site of the player's body, whatever the radius, because a pack
  can put a thing any distance from the centre of its site. With thousands of authored sites
  that needs an index.
- The core knows how far a generator puts things from the centre of a site: `SITE_REACH` in
  `crates/core/src/lookup.rs`, 60 m. A larger layout has to raise it, or `nearby` can miss
  what lies in another region than its site. A test sees a value of 30 m, and not one of 45 m
  (run).

## Not verified

- Queries and commands on x86_64: the tests of the core's API run on aarch64 only.
- How long a query takes in the client.
