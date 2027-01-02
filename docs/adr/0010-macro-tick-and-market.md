# The macro tick, and one market

`VISION.md` wants a macro level that runs at a fixed interval of game time, in a wait and in live
play, and A9 asks for one use of it: a market whose stock and price change in each tick. So the
core runs a tick at every whole game hour. What a tick changes is a fact with a rule as its
cause, and a replay runs the ticks again and gets the same facts.

The research team made decisions D1 to D7 on 2026-12-22 under AGENTS.md rule 12 (#32), D8 to D12
on 2026-12-23, and P1 to P17 on 2026-12-24, in comments there. The last of them, of 2026-12-24
16:48, settled what P4 and P14 say of a move. #33 brought P2, P4, P6, P7, P11, P16, D4, "What A9
relies on", one of the considered options and Consequences in line with the narrator's shift on
2026-12-24 and 2026-12-25 ([ADR 0011](0011-narrator-interface.md)). The numbers are those of the
Issue. #286 brought D11 in line with exposure on 2026-12-31, and #314 with animals
that hurt on 2027-01-01. #301 brought the opening, D2, D3, D4, D5, D11, P2, P3, P4 and one of the
Consequences in line with a second rule of the tick, `transport`. "Run" and "read" mean what they
mean in [ADR 0002](0002-rust-workspace-determinism-and-ci-installs.md), and "worked out" is
arithmetic.

The words "macro tick" and "macro state" are in [CONTEXT.md](../../CONTEXT.md). The code is in
`crates/core/src/market.rs`, in `State::tick` in `fact.rs` and, for the rule `transport`, in
`transport.rs`.

## When a tick runs

- **D1. A tick runs at every whole game hour** (216,000 time units), in every realm of the
  setting. In live play that is one tick in 150 s.
- **P1. Which hours.** When the clock goes from one time to a later one, the hours after the first
  and up to the second tick, one after another. None ticks at time 0. So 30 standard days are 720
  ticks, whatever time they start at.
- **P2. The fact of a tick has the time of its hour,** and not that of the clock. In a wait the log
  has the `Waited`, and then the facts of the rules in the order of the hours (in one hour, by D2),
  with the fallback of a consult among them if its deadline is in the wait. At the same time the
  tick comes first.
- **P3. A live step that reaches a whole hour commits at once,** also if the tick then changes
  nothing. The tick runs after the commit. So the log has the `Waited`, the `Moved` and then the
  rules' facts. On a ride the commit has no `Moved`
  ([ADR 0021](0021-transport-network-and-fast-travel.md), D36).
  - A step takes 24 units, so the hour can be up to 23 units before the time of that `Moved`.
  - No fact of a rule is put before the `Moved`. A command that fails earlier in the hour commits
    a `Moved` too, and then the log would depend on where the commits fell, against
    [ADR 0008](0008-live-level-and-gravity.md), D11.
  - Steps that are not committed never reach a whole hour. So a save and the state hash, which read
    the game as a commit now would leave it, need no tick.
- **D8. One `Wait` passes at most 30 standard days** (`MOST_WAIT` in
  `crates/core/src/command.rs`). A longer one is refused with `WaitTooLong` and changes nothing of
  its own. That is the stretch that the budget is measured on (D5), and A2 of `VISION.md` waits as
  long. A higher limit later breaks no caller, and a lower one could.
- **P5. The end of time is checked first,** and then the limit. At time 0 a wait of the largest
  `u64` ends exactly at the end of time, so it is the limit that refuses it.
- **D9. The limit is one of the command, and not of the fact.** Waits with no other fact between
  them are one `Waited`, which can be longer. A replay, a load and the commit do not ask for the
  limit. So a replay costs the ticks that the game ran, and a log that no game made, with a
  `Waited` of 2^60, costs its hours: nothing guards against that.
- **D10. Ticks are stepped,** never worked out at once and never owed. Rejected:
  - *A formula for many ticks, or none while nothing changes.* The market has such a formula, but
    then it is a lazy system, and A9 is the proof of the macro level. The rules to come have none.
  - *A budget for each command, with the rest owed.* A query would show the market of an earlier
    time. The count of what is owed would be stored state that no fact made, and a replay would
    depend on how the waits were cut.
- **D2. The order in a tick:** the rules by name, and each rule visits its entities in the order of
  their path IDs. The rules of the tick are `market` and then `transport` (#301,
  [ADR 0021](0021-transport-network-and-fast-travel.md), D42): one function runs them in that
  order, and there is no list of rules.

## The market

- **D3. The market has one rule, `market`,** and one type of record, `market`, under a site
  ([ADR 0004](0004-content-pack-format.md) has its fields). Nobody trades there yet.
- **P7. What a tick does** with each market that a pack has:

  ```text
  used  = consumption_per_tick * (100 + percent) / 100
  stock = min(stock + production_per_tick - used, capacity)
  price = base_price * target_stock / max(stock, 1)
  ```

  The `percent` is the shift that holds for the market, from -20 to 20, and 0 without one ([ADR
  0011](0011-narrator-interface.md)). What is used is rounded down. So a shift up changes nothing
  while `consumption_per_tick * percent` is below 100, and a shift down takes at least one unit off
  any consumption above 0 (run, for twelve consumptions from 0 to 100). The subtraction stops at 0.
  The price is worked out from the new stock, rounded down, and then brought into `min_price` to
  `max_price`. All numbers of the record are `u32`, and the sums and products are `u64`, in which
  the largest one fits. So there are no floats.
- **P8. The loader refuses** a `min_price` above the `max_price` and a `stock` above the `capacity`,
  after the merge. It also refuses a market that is not directly under a site that a pack has, or
  that has the ID of a building or an item. `good` is a plain name and is compared with nothing in
  milestone 1.
- **P9. A market is stored once a tick has changed it,** as an item is once it is touched. Until
  then it is what its record gives: that stock, and the price that P7 works out for it. So a game
  without a tick has no line of a market in its save.
  - A save from before a pack had the market starts it from its record at the time of the save. A
    save that the core made before there were markets is in
    `crates/core/tests/fixtures/saves/v1-market/before-the-market.jsonl`. It was made at commit
    7ffb94a, in the demo with seed 7: a wait of 5 hours, a take of `dropped-kit`, 100 live steps
    to the north, and a wait of 1 hour.
- **P10. A stored market whose record is gone** stays in the state and in the save. No tick changes
  it, and no query gives it. The load report has no line for it, because the line of the pack says
  it. If the record comes back, the stored stock and price go on. A tick takes the numbers of the
  packs that are there now.
- **P11. The API.** `Core::market(id)` gives the good, the stock and the price, and `None` for any
  other ID. `Core::setting().records(RecordType::Market)` gives the IDs. `entity`, `nearby` and
  `contents` do not give a market, and a take of one is `NoSuchItem`. A tick makes no event.
  `Core::macro_ticks` and `Core::market_visits` count the ticks, and how often a tick visited a
  market, in this game since it was made or loaded. They are in no save, no state hash and no fact.
  A visit is counted where a market is visited (#33), and today that gives the same number as the
  ticks times the markets, because a tick visits every market. A replay counts its own ticks.
- **P12. The state hash covers the stored markets.** Without one it is what it was before there were
  markets.

## The facts of a rule

- **D4. A rule makes one fact in each tick in which it changes something.** The one of `market` is
  `MacroFact::Markets`: each market that changed, in the order of the IDs, with its new stock and
  price. The one of `transport` is `MacroFact::Lines` (ADR 0021, D42). The rule
  `narrator-fallback` does not run in a tick: it makes its fact where a consult ends
  without the narrator ([ADR 0011](0011-narrator-interface.md)).
- **P16. The cause follows from the kind,** in `State::tick`. The code that runs a tick or a load, or
  ends a consult, names no rule to it. What the types do not stop there is in
  [ADR 0005](0005-core-api-facts-and-state.md), D5.
- **P6. After a fact of a rule or of the narrator the tail starts anew** (ADR 0005, D13). So a game
  that waits and one that steps have other logs for the same hours. They have the same market, and
  the same state hash if the player ends at the same place (run, in a test).
- **P4. A replay makes the rules' facts itself** and compares each with the one in the log. A fact
  that is missing, one too many or another one is `ReplayError::Fact`, with the place of the first
  difference. If the log ends too early, that is its length.
  - A `Waited` that reaches whole hours ticks right after it. If a `Moved` and then a macro fact come
    behind the `Waited`, a step made them, or a `Core::pump` with the answer of the narrator. If the
    wait reached a whole hour, its last one then ticks after the `Moved`.
  - **Behind the `Moved`, only the last whole hour that the wait reaches can have a tick,** however
    long before the end of the wait that is. A step commits as soon as it reaches a whole hour, so
    that hour is always the last one. This holds for a step of any length up to an hour, so
    another length later refuses no older save. The deadline of a consult can be reached by that step
    too, and its fallback then stands behind the `Moved` as well, in the order of time: up to 23
    units before that hour, or after it ([ADR 0006](0006-save-format.md), "The narrator's facts and
    the shift").
  - The other order, with the rules' facts before the `Moved`, is a good log too: the player waited
    over the hour, and then went there.
  - **A replay is of one world.** The log of a game from before the market, played on in the demo of
    today, does not replay there: a new game ticks in the first wait, and the log has no fact for
    it (run, in a test). [ADR 0006](0006-save-format.md), D8, promises a replay only for a game that
    stayed in its setting.

## The save

The lines are in [ADR 0006](0006-save-format.md), "Markets and the facts of a rule", with what a
load checks (P13 to P15).

- **D11, D12. How the ticks make a save grow.** By at most one fact for each rule and tick, so with
  game time and not with the places that the player visits. A year is 13 waits and 8,760 ticks. A
  player who only walks, meets no harm and is hurt by no animal leaves up to three lines an hour: a
  `Waited`, a `Moved` and the fact of the rule `market`, and one more in an hour in which a line is
  suspended or runs again. A harm and a hurt add `endured`s ([ADR 0005](0005-core-api-facts-and-state.md), D13).
  Merging old facts is milestone 3.
  - The market of this rule comes to rest: with fixed rates the stock reaches 0 or the capacity, or
    never moves. From then on no tick makes a fact. That of the demo has no stock left after 1,334
    ticks, which is 56 standard days (run).
- **P17. A setting can have too many markets to be saved.** The fact of a tick names every market
  that it changed. So what the markets add to a save grows with their number times the ticks in
  which they change. Past a limit the game cannot be saved (`SaveError::TooLong`). Milestone 1 has
  one market.
  - For a game that is played on, the first limit is that of the whole save, 256 MiB
    (`MOST_BYTES`). Measured with waits of 30 standard days in the demo, and a save after each of
    up to 13 (run):

    | Markets | With the demo's numbers, at rest after 1,334 ticks | With a stock that falls for good |
    | ---: | :--- | :--- |
    | 500 | saved each time, 65 MB at rest | refused after wait 8 |
    | 1,000 | saved each time, 131 MB at rest | refused after wait 4 |
    | 2,000 | saved each time, 262 MB at rest | refused after wait 2 |
    | 4,000 | refused after wait 1 | refused after wait 1 |

    A market took 98 bytes in a fact there, and 103 in the last column. So a save holds about 2.6
    million changes of a market (worked out).
  - One line has at most 1 MiB (`MOST_LINE`), and one tick can pass that. It is the first limit only
    with many more markets, soon after the start: a market of the demo takes 93 bytes, so about
    11,000 fit in one fact. With the longest IDs and numbers it is 303 bytes, and about 3,400
    (worked out).

## The budget

- **D5. 720 ticks take less than 1 s in a debug build.** They cover 2,592,000 game seconds. If the
  margin is less than ten times, the limit is not raised: that is reported. A9 measures the fastest
  of three games. It also counts exactly 720 ticks, and `core_api.rs` the 720 visits, which no load
  on the machine can change.
  - Measured on the development host, for the wait of 30 days in A9: 0.32 to 0.57 ms in a debug
    build, and 0.12 ms in a release build (run). That is at least 1,700 times under the limit.
  - 13 such waits in the demo left 1,338 facts, and a save of 238 KB. In a debug build the save took
    9 ms, the load 15 ms and the replay 3 ms (run).
- **D6. The same facts on both architectures.** `crates/core/tests/determinism.rs` compares a hash of
  the fact lines after 720 ticks with a constant, in the setting of the sample save and not in the
  demo, whose log later Issues change.
- **D7. Severity** medium, for the reasons in #32.

## What A9 relies on

The test `crates/core/tests/acceptance/a9_macro_tick.rs` is the owner's from the merge on. The
research team took it out of the demo on 2026-12-24 (#32, the ruling of 16:55), because the demo
grows. It needs all of this, and goes red without it:

- the setting of the sample save, `crates/core/tests/fixtures/saves/v1-market/setting.toml`, with the
  pack `market` and its file `records/market.toml`. The test puts its own text in place of that
  file, with other numbers, because the price of the market there does not change in every tick;
- `Setting::load_with_text`, and the fields of a market in ADR 0004;
- the formulas of P7, in that order. With the numbers in the test, the stock and the price change in
  each of 744 ticks;
- a tick at every whole hour, facts with the time of their hour, and the cause `market`;
- one `Wait` of 30 standard days is allowed (D8);
- 720 ticks take less than 1 s in the build that runs the test;
- a replay runs the ticks again and counts them (P4, P11);
- a later wait changes no fact that is already in the log. Today the last one is the rule's own;
- the formulas of P7 without a shift: nothing in the test asks for news, and the setting has no texts
  for it;
- a record gives its numbers as integers;
- the names in the API: `Core::macro_ticks`; `Core::market`; `Core::replay` with a setting, a seed
  and facts, and no provider; `Cause::Rule`; `FactKind::Macro`; `MacroFact::Markets` with the `id`,
  the `stock` and the `price` of each market; and those that other acceptance tests use too.

What other rules do, how other markets change, how often a tick visits a market, and what the facts
of the player hold do not matter to it.

## Considered options

- **A tick inside the uncommitted steps (rejected).** Live state would hold a market of its own, and
  a save would have to run the tick.
- **The state of a market only in its facts (rejected).** Merging old facts would then lose it.
- **A narrower door than `State::tick` (rejected by the research team).** The rule, the
  end of a consult and the load are in three modules and all need it, so it stays open to the rest
  of the core.

## Consequences

- A new rule adds a kind to `MacroFact`, an arm in `State::tick` that names it, and its state to the
  save and to `State::hash` ([ADR 0006](0006-save-format.md), "Consequences", has the exception for
  what does not go into the hash). So did the narrator and its fallback, with two kinds and one state.
  Only a rule of the tick also runs in `run_ticks`.
- With another length of a tick, a load refuses an older save whose facts of a rule of the tick are
  not at a whole tick of the new length. That change needs a migration (AGENTS.md, rule 7).
- **Milestone 3 needs fewer or smaller facts of a tick.** One wait of 30 standard days with 4,000
  markets like that of the demo makes more than a save can hold (P17), and none of its facts is older
  than that wait. So merging facts as they age (`VISION.md`, "Touch, promotion and history") may not
  be enough by itself.

## Not verified

- Ticks on x86_64 beyond those of the core's test targets `determinism` and `acceptance`, which the
  gate runs there (`scripts/gate.sh`).
- How long the ticks take on the CI machine, beyond the limit in A9.
- The limit of a line in P17 is worked out: no game had that many markets.
