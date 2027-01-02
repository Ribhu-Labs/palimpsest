# Taking and dropping, promotion, and the save format

`VISION.md` wants a dropped item to stay where it is for good (A2), a save that visits do
not grow (A3), and saves that every later version can read. So an item that the player
takes is copied into the saved layer, and a save is a text file of what is stored: the
header, the player, the promoted entities, the markets that a macro tick has changed, the
suspended lines, the shifts of what a market uses, the player's purse, the hunted herds, the dead
residents, and the fact log.

The research team made decisions D1 to D10 on 2026-12-22 under AGENTS.md rule 12 (#27), and D11
to D15 on 2026-12-23 (R8 to R12 in its comments, where R14 and R15 changed D9 and D7). A later
comment there, for the rework of PR #112, rewrote D8 and D13 (what it adds to R10, and R16).
W1 to W8 are D1 to D8 of #30, with its rulings of 2026-12-23 and 2026-12-24, which also changed
D8, D13 and D15 here. #32 added the markets and the facts of a rule on 2026-12-24, and #33 the
shifts and the facts of a consult on that day and on 2026-12-25. #286 added the fact `endured`,
with D5, D7, D9, D11, D13 and D15, on 2026-12-30
([ADR 0022](0022-life-wildlife-and-combat.md#exposure-protection-and-death)). #285 added the
purse and the fact `bought`, with D5, D7, D8, D9, D11, D12, D13, D15 and W6 here, on 2026-12-31
([ADR 0021](0021-transport-network-and-fast-travel.md), D26 and D27). #293 added the facts
`boarded` and `arrived`, with D5, D7, D9, D11, D13, D15 and W6 here, on 2026-12-31 (ADR 0021,
D31 to D37). #299 added the fact `refitted`, with D5, D7, D8, D9, D11, D13, D15 and W6 here, on
2026-12-31 ([ADR 0020](0020-ships-flight-and-the-drive.md), D30 to D32). #310 added the fact
`killed` and the lines `herd` and `dead`, with D3, D5, D7, D8, D9, D11, D12, D13, D15, W1, W4 and
W6 here, on 2027-01-01 ([ADR 0022](0022-life-wildlife-and-combat.md#attack-and-hunting)). #301
added the fact `lines` and the line `line`, with D5, D7, D8, D9, D11, D12, D13, D15 and W6 here,
on 2027-01-02 ([ADR 0021](0021-transport-network-and-fast-travel.md), D42).
The points marked "implementer" were left open there and settled while building it. "Run" and
"read" mean what they mean in [ADR 0002](0002-rust-workspace-determinism-and-ci-installs.md).

This adds to [ADR 0005](0005-core-api-facts-and-state.md). The commands are the variants of
`Command` in `crates/core/src/command.rs`: ADR 0005, D7, decided `Teleport` and `Wait`, D1 here
`Take` and `Drop`, [ADR 0011](0011-narrator-interface.md) `ConsultNarrator`,
[ADR 0012](0012-realms-and-anomalies.md), D3, `UseAnomaly`,
[ADR 0022](0022-life-wildlife-and-combat.md), D8 and D9, `Use` and `Sleep`,
[ADR 0020](0020-ships-flight-and-the-drive.md), D13, `TakeOff` and `Land`, D24, `JumpTo`, and D32, `Refit`, and
[ADR 0021](0021-transport-network-and-fast-travel.md), D27, `BuyTicket`, and D31, `Board`. D9 of
ADR 0005 still says that nothing generated is stored, but a promoted item is, and a killed resident.
Its "An entity is on the ground" holds for every entity but a promoted item and, while it is flown,
the ship. Its D2 has one exception, which D8 here names: `LoadError::Differs` lost a field.

## Decisions

- **D1. Two commands,** `Take { item }` and `Drop { item }`, and a player fact for each. The
  player takes an item that is at most 3 m away, in a straight line. That is a first value
  (`REACH` in `crates/core/src/command.rs`). A drop puts a carried item exactly where the
  player is, in the building, site or region there. Implementer:
  - A take that cannot be is an error, and changes nothing: the item is carried already, is
    farther away or on another body, or is not in the world; or the ID is that of something
    else, such as a building. So is a drop of what the player does not carry.
  - The player is in a building if they are over or under its footprint, and else in a site if
    they are at most 60 m from its centre on the plane of the site, however high they are. That
    is `SITE_REACH`, as far as a generator puts things. Else they are in the region. Where
    several buildings or several sites overlap, it is the one whose ID comes first.
  - The fact of a drop names that parent and the position. They could be worked out again from
    the place of the player, but then a new version of a generator could change what an old
    fact says.
  - The fact of a take does not name the item's kind: the first take copied it into the item's
    line, no fact changes it, and a save with a take but no such line does not load. A drop's
    parent has no such place, because the next take or drop overwrites it (#125, D1).
  - On a body with very small regions, where 60 m reach more than 1,000 of them, a drop of a
    carried item fails with the error of `nearby`, `TooWide`. Whether the item is carried is
    checked first (#125).
- **D2. Where an item is, is state of the item:** carried, or a parent and a position. What is
  in a container or a building follows from that: what the generator or the packs put there,
  without the items that are elsewhere now, and with those that are there now. An item in the
  air is stored as carried ([ADR 0022](0022-life-wildlife-and-combat.md), T3). So taking an
  item out of a container changes the item and not the container. Implementer: `Core::contents`
  gives what is directly in a region, site, building or container, `Entity` has a `parent`, and
  `nearby` leaves out what the player carries.
- **D3. Promotion.** The first fact that changes an entity copies its whole state into the saved
  layer, and from then on the layers below do not count for it. For an item that is its kind and its
  place. A resident is promoted by the kill: the `dead` line under their ID has their home, work and
  shift as the kill found them. A kill of an animal promotes nothing. An animal has no identity of
  its own beyond its number (#310), which the fact holds, and a herd is a population, which
  `VISION.md`, "Who changes what", lists as macro state: the `herd` line is stored macro state, as
  the line of a changed market is, with the count that the last kill left and its time
  ([ADR 0022](0022-life-wildlife-and-combat.md), C6 and C7). A query promotes nothing. Implementer:
  only a take can be the first fact of an item, because a drop needs an item that was taken. An
  authored item is promoted like a generated one.
- **D4. Format 1 is JSON Lines:** one JSON value on each line, written with `serde_json` and
  its `float_roundtrip`.
  - Golden data is append-only by line, and the base gate compares it by line. A binary format
    cannot be compared like that.
  - Without `float_roundtrip`, 20% of 5,000,000 `f64` values came back different (run by the
    research team, #27), and a save of a loaded game would not have the same bytes.
- **D5. The lines.** `golden/saves/v1.jsonl` has one of each kind but those of a market and of the
  rule `market`, which are in `golden/saves/v1-market.jsonl`, those of a consult, its outcomes and
  a shift, which are in `golden/saves/v1-narrator.jsonl`, those of a used item, a use and a
  sleep, which are in `golden/saves/v1-use.jsonl`, that of a throw, which is in
  `golden/saves/v1-throw.jsonl`, those of a ship, a take-off and a landing, which are in
  `golden/saves/v1-ship.jsonl`, that of an `endured`, which is in
  `golden/saves/v1-endured.jsonl`, that of a jump, which is in `golden/saves/v1-jump.jsonl`,
  those of a purse and a purchase, which are in `golden/saves/v1-ticket.jsonl`, those of a
  boarding and an arrival, which are in `golden/saves/v1-ride.jsonl`, that of a refit, which is in
  `golden/saves/v1-refit.jsonl`, jumps between systems, which are in
  `golden/saves/v1-far.jsonl`, a `killed`, a hunted herd and a dead resident, which are in
  `golden/saves/v1-kill.jsonl`, and a suspended line and the fact of the rule `transport`, which
  are in `golden/saves/v1-lines.jsonl`.
  1. The header: `format`, the ID of the `setting`, the `seed`, the `time`, the version of each
     of the `generators`, and of each of the `packs` in load order its `id`, `version` and
     content `hash` (D14).
  2. An `entity` line for the player, for each promoted item (of the kind `used` once it is used up,
     [ADR 0022](0022-life-wildlife-and-combat.md), D8), for each stored market, for each shift,
     for each hunted herd and each dead resident (C6 and C7 there), for each suspended line,
     for the ship from its first take-off or refit on ([ADR 0020](0020-ships-flight-and-the-drive.md), D12)
     and for the player's purse from the first fact of it on
     ([ADR 0021](0021-transport-network-and-fast-travel.md), D26),
     in the order of their IDs, with `id`, `kind` and `state`. The state of the player is the
     position. What they carry is in the lines of the items, and their money in that of the purse.
  3. A `fact` line for each fact, in the order of the log, with `seq`, `time`, `cause` and
     `kind`.

  For a player who touches nothing, does not sleep and asks for no news, the fact lines between two
  facts of a rule are the moves, waits and `endured`s of ADR 0005, D13, however many places the
  player visited. D13 says how many there can be.
- **D6. The same game gives the same bytes.** Lines are written from structs and sorted maps,
  never from `serde_json::Value`, whose order of keys another crate can change with a feature.
  Seeds and hashes are text, because JavaScript, and so an editor, reads a number above 2^53
  wrong. Times, durations and `seq` are numbers. They pass 2^53 only after 4.7 million years of
  game time. A coordinate that is not finite is an error, because `serde_json` would write `null`.
- **D7. What a new format is.** A change to the lines, or to what an existing field means, is a
  new format, with a migration (AGENTS.md, rule 7). A new kind of entity or fact is not. A
  loader that does not know a kind, or a field, stops and names it. There is no code for a
  migration while there is one format. The editors read the lines of a save by the names of format 1
  too, so a PR that brings a new format changes them with it
  ([ADR 0014](0014-editors-front-end-and-browser-test.md), "Previews and saves"). A PR that adds a
  kind of entity line or of fact to
  format 1 adds a new sample file under `golden/saves/` that holds it, with a test that loads it,
  and never adds a line to `v1.jsonl` (R15). `v1-market.jsonl` (#32), `v1-narrator.jsonl` (#33),
  `v1-use.jsonl` (#278), `v1-throw.jsonl` (#281), `v1-ship.jsonl` (#283), `v1-endured.jsonl`
  (#286), `v1-jump.jsonl` (#292), `v1-ticket.jsonl` (#285), `v1-ride.jsonl` (#293) and
  `v1-refit.jsonl` (#299), `v1-kill.jsonl` (#310) and `v1-lines.jsonl` (#301) are such files.
- **D8. `Core::save()` gives bytes,** and `Core::load(setting, bytes)` gives the game and a load
  report. The caller decides where the bytes live. Neither calls the narrator. Implementer:
  - The report says what differs between the save and the world that it is loaded into
    ([A save in a changed world](#a-save-in-a-changed-world)). A save of another setting does
    not load, and the error has both IDs. It has nothing else since #173: a field that named
    what differs could only say `setting`. That is an exception to
    [ADR 0005](0005-core-api-facts-and-state.md), D2, made because nothing outside the core and
    its tests named the variant.
  - `load` applies the facts again, with the code that applied them in the game
    (`State::act`, `State::act_on_ship` for a take-off and a refit, and `State::tick` for a fact of a rule or of
    the narrator). It compares each
    fact, its `seq` and its time with what that code makes, and where a fact says that things are
    with where the lines before it put them (D13). At the end it compares the time, the place of the
    player, the items, the markets, the shifts, the suspended lines, the ship, the purse, the hunted
    herds and the dead with the header and the entity lines. The ride has no line, and neither have the numbers of
    the killed animals: they are what the facts leave of them.
  - A save that loads need not replay. `Core::replay` plays a log in the world as it is, and a
    load checks no fact against the world (D13). A replay to the same state is promised only for
    the log of a game from `Core::new_game`, with the same setting, seed and generators.
  - Since #29 a game can have live steps that are no facts yet. `Core::save` writes them as
    the two facts of a commit, so its fact lines can differ from `Core::facts` of the running
    game, and a load starts with the player at rest, and a ship that is flown at rest, level, with
    assistance on ([ADR 0008](0008-live-level-and-gravity.md), D10 and Consequences;
    [ADR 0020](0020-ships-flight-and-the-drive.md), D20).
- **D9. The sample save,** `golden/saves/v1.jsonl`, comes from a session in
  `crates/core/tests/saves.rs`: a new game, a teleport into a generated building, two takes from
  one container, a teleport within the building, a drop, a wait of 30 standard days, and a
  teleport to another body (R14). So it has a carried item and one that lies somewhere, the
  player, the item and the first move are in three places, and one fact has a time after 0. A
  loader that takes one for the other does not get the state that the tests expect. No test
  writes the file. The session of `golden/saves/v1-market.jsonl` is beside it (#32): a wait, two live
  steps at rest that cross a whole hour, a take, and a wait of two hours. So the market changed in
  a step and in a wait. The PR of #32 wrote its lines of the market by hand from the decided text,
  and the core then made the same file. The session of `golden/saves/v1-narrator.jsonl` is there too
  (#33): a move to the site of the market; a consult that the recorded fake answers after one live
  step, with a proposal that the validator takes; a wait up to the first whole hour; and a consult
  without an answer, which ends in the fallback inside a wait of an hour. The PR of #33 worked its
  lines out from the decided rules, the draw of the fallback included, with a program that has no
  code of the core. The place of the player and the first part of the header are those of
  `v1-market.jsonl`. The core then made the same file. The session of
  `golden/saves/v1-throw.jsonl` is there too (#281): the lamp and the coil taken, the lamp thrown
  from where it lay, and after it landed the coil dropped there, so that a load that took the
  landing for the player's place would refuse the drop. The core made that file. The session of
  `golden/saves/v1-ship.jsonl` is there too (#283): a take-off from the camp, a teleport aboard to
  the other moon, a wait of an hour, and a landing there. The core made that file. The session of
  `golden/saves/v1-generated.jsonl` is there too (#290), a save with what a game holds on generated
  bodies: a landing on a generated moon, and on a generated planet an item dropped in a house and
  another carried. The core made that file. The session of `golden/saves/v1-endured.jsonl` is there
  too (#286): on a moon that harms, a wait, a mask and a suit taken in a hut, the suit dropped
  outside and taken again, a sleep, a take-off, a landing on the other moon, and there the suit
  dropped, a wait and two live steps. The core made that file. The session of
  `golden/saves/v1-jump.jsonl` is there too (#292): a consult at the camp, a take-off, a jump to the
  other moon, a landing and a take-off there, a jump to the star, live steps and a wait. So the save
  has the ship in flight at a body without regions. The core made that file. The session of
  `golden/saves/v1-ticket.jsonl` is there too (#285): a move to the camp, a ticket bought there,
  and a wait. The core made that file. The session of `golden/saves/v1-ride.jsonl` is there too
  (#293): a move to the camp, a ticket bought there, a wait, a boarding, the ride waited away, the
  arrival, a short wait, a ticket back to the camp, a wait, a boarding, a wait of a third of that
  ride and ten live steps. So the save is on a ride and holds an arrival too. The core made that
  file. The session of `golden/saves/v1-refit.jsonl` is there too (#299): a move to the ship, a jump
  drive put in, a take-off, a jump to the other moon, a landing there, and there the drive replaced
  by a tank and the engine by a heavier one. The core made that file. The session of
  `golden/saves/v1-far.jsonl` is there too (#308): a take-off, a jump to the star of a generated
  system, a wait there, a jump back to the other moon, a landing and a take-off there, a jump to the
  first moon and a wait. The core made that file. The session of `golden/saves/v1-kill.jsonl` is
  there too (#310): two weapons and a lamp taken in a camp, a grazer killed with each weapon, a
  resident of a settlement killed, and a wait of an hour. The core made that file. The session of
  `golden/saves/v1-lines.jsonl` is there too (#301): a ticket for a line, a wait to the tick that
  suspends it, a ticket for another line in its place, and news of the market twice, on two days,
  that lets the line run and then suspends it again. The core made that file.
- **D10. Severity** medium, for the reasons in #27.
- **D11. A replay checks a take and a drop as the game does** (R8). `Core::replay` turns each move,
  take, drop and purchase into its command and does what the command does. It applies a wait itself,
  because the fact of one can be longer than the command allows, an `endured`, which has no command
  ([ADR 0022](0022-life-wildlife-and-combat.md), E3), and a throw, which has no command
  ([ADR 0022](0022-life-wildlife-and-combat.md), T5), and a `killed`, which has no command
  either (C8 there), and makes the facts of the rules
  `market` and `transport` by running the ticks ([ADR 0010](0010-macro-tick-and-market.md), D9 and
  P4). A refit it
  turns into the command whose bay and module give the list of the fact, so that every other field
  has to be what the command gives
  (`a_replay_refuses_a_refit_that_the_command_does_not_give`). A take-off and
  a landing it applies itself too, because their wait is a fact before them: it asks for that wait,
  and checks the rest as their commands do. So it does a jump. A consult goes
  through the checks of its command, and its request goes to no provider. What becomes of it is in
  [ADR 0011](0011-narrator-interface.md), "Save, load and replay". A boarding goes through the
  checks of `Board` without its wait, so the departure has to be at the time of the fact, with the
  vehicle, the arrival and the place that the fact names. An `arrived` the replay makes itself,
  where the time reaches the arrival, so a log that has it elsewhere, or lacks it, does not replay
  (`a_replay_refuses_a_ride_that_cannot_be` in `crates/core/tests/saves.rs`).
- **D12. The state hash covers the promoted items** (R9): the ID, the kind and the place of
  each, and the ID and the item kind of one that is used up
  (`the_state_hash_covers_the_used_items` in `crates/core/tests/life.rs`). What the player carries
  follows from the places. It covers the stored markets
  ([ADR 0010](0010-macro-tick-and-market.md), P12), the suspended lines with the hour of each, the
  shifts, the ship and the purse too
  (`the_state_hash_covers_the_purse` in `crates/core/tests/saves.rs`), and, while there are any,
  the hunted herds, the numbers of the killed animals and the dead with their state
  ([ADR 0022](0022-life-wildlife-and-combat.md), C9).
- **D13. A load refuses a log that no game can have, as far as the log alone shows it** (R10): a
  `seq` that is not the place of the fact, a time that is not that of the clock at that point,
  or moves, waits and `endured`s that ADR 0005, D13 would have joined or taken out. The error names the
  line. The rule for what else is checked: every game that `Core::load` gives can be played on,
  and every save of it loads again. So a load checks a fact only against what a command takes
  from the stored state, or against what holds in every world, and never against what a command
  works out from the world. Implementer: so a load also refuses
  - a take of an item that the player carries, and a drop or a throw of one that they do not
    carry;
  - a drop where the log does not have the player: at another place than the last move, drop,
    take-off, jump, landing or arrival before it, or, with no move, take-off, landing or arrival in
    the log, than the place in the player's line. For this last one the error names the place of
    the player and no line;
  - a move, a take-off, a jump or a landing to the centre of a body, a drop or a throw there, or a
    player's line with that place, and a `killed` whose target was there (read);
    Where a thrown item landed is no place of the player
    (`a_load_refuses_a_throw_that_cannot_follow` and the sample save with a throw, in
    `crates/core/tests/saves.rs`);
  - a take of an item that an earlier drop or throw put more than 3 m away or on another body;
  - behind a refit with no move, drop, take-off, jump, landing or arrival before it, what a player
    by the ship cannot do, since a refit has them within 15 m of it: a take-off or a boarding from
    another body, a drop farther from the ship, and a take of such an item farther from the ship
    than those 15 m and 3 m together
    (`a_load_refuses_a_fact_where_the_log_does_not_have_the_player`,
    `a_load_holds_a_take_off_and_a_boarding_to_the_body_of_a_refit` and
    `a_load_holds_a_drop_and_a_take_to_the_reach_of_the_ship_of_a_refit`, in
    `crates/core/tests/saves.rs`);
  - a take of an item that has no entity line, because the line has its kind;
  - a use of an item that the player does not carry, a use that gives nothing, a take of an item
    that is used up, and a sleep without a wait of 6 standard hours or more before it
    ([ADR 0022](0022-life-wildlife-and-combat.md), D8 and D9);
  - an `endured` that no game has, and of a dead player a take, a drop, a consult, a use, a sleep,
    a take-off, a jump, a landing, a purchase, a boarding, a refit and an arrival
    ([ADR 0022](0022-life-wildlife-and-combat.md), E3 and E5);
  - with the player aboard the ship, a take, a drop, a consult, a take-off, a purchase, a
    boarding and a refit, and on foot a jump and a landing
    ([ADR 0020](0020-ships-flight-and-the-drive.md), D16 and D25);
  - of a player on a ride, a move, a take, a drop, a consult, a take-off, a purchase, a
    boarding and a refit; a boarding without a ticket to that stop of that line, with an arrival
    that is not after its time, with a vehicle that no line can have, or with the place of arrival at the
    centre of a body or on another one than the log has the player on (where no fact says where
    they were and no refit has them by the ship, that is the body in their line, and the error
    names the place of the player and no line); an `arrived` of a player who does not ride, or at
    another time than the arrival; and any other fact of the player, or a shift of the narrator,
    once the clock has reached the arrival, also at the end of the log
    ([ADR 0021](0021-transport-network-and-fast-travel.md), D33 to D37;
    `a_load_refuses_a_ride_that_cannot_be` and
    `a_load_holds_the_player_of_a_log_without_a_move_to_the_body_of_the_ride` in
    `crates/core/tests/saves.rs`, and for the shift
    `a_shift_between_the_wait_and_the_arrival_is_refused_by_a_load_and_a_replay` in
    `crates/core/tests/transport.rs`);
  - a purchase after which the price and the balance together are not what the player had: the
    balance before it, or, at the first one, an amount that a `player` record can give; and a
    purchase while a ticket of a line that runs is held. A line of the purse that the facts do not lead to, one of
    another ID than the player's, and one before the line of the player
    (`a_load_refuses_a_purchase_that_cannot_be` and
    `a_load_refuses_a_purse_line_that_the_facts_do_not_give`, in `crates/core/tests/saves.rs`);
  - a `killed`, a `herd` line and a `dead` line that no game has
    ([ADR 0022](0022-life-wildlife-and-combat.md), C8)
    (the `a_load_refuses_` tests and
    `a_load_and_a_replay_refuse_a_kill_by_the_dead_the_aboard_and_the_riding` in `mod kill` of
    `crates/core/tests/saves.rs`);
  - a jump without a wait of 2 standard hours or more before it, or to the body that the log has
    the player on. Which system a body is in is the world's, and is not asked;
  - a jump or a landing whose fuel cannot follow that of the last fact before it that holds the
    fuel ([ADR 0020](0020-ships-flight-and-the-drive.md), D38). A jump with less was one between
    systems, and needs a wait before it at least as long as a jump for one light year less than the
    units that are gone. A jump with more needs more than 2 standard hours since that fact, for the
    tank to have filled. How much it then has is not held against the time: a larger tank of changed
    packs fills faster, and the log does not say what a tank holds. A landing never has less, and a
    refit, which takes no time, can have any amount: it holds the full tanks of its modules
    (`a_jump_with_more_fuel_than_a_refit_left_loads_where_changed_packs_filled_the_tank` there).
    Where no such fact is before a jump and none follows it, its fuel is that of the ship's line.
    How much a tank holds is the packs', and is not asked
    (`a_load_refuses_a_jump_that_cannot_be`,
    `a_load_holds_the_fuel_that_a_jump_used_against_the_wait_for_it` and
    `a_load_refuses_more_fuel_without_time_and_a_landing_that_took_fuel` in
    `crates/core/tests/saves.rs`; that a replay refuses what a load refuses of a changed log of
    jumps, `a_replay_refuses_what_a_load_refuses_of_a_changed_log_of_jumps` there);
  - a take-off or a landing without a wait of 30 standard minutes or more before it, or one that
    leaves the body that the log has the player on; a take-off from farther than 15 m from where the
    ship stands, once the log has landed or refitted it; and a landing at what can be no site of that body
    (`a_load_refuses_a_take_off_that_cannot_be` and `a_load_refuses_aboard_what_cannot_be`, in
    `crates/core/tests/saves.rs`);
  - a refit of a ship that does not stand where the fact has it, once the log has landed or refitted
    it; farther than 15 m from where the log has the player, or, with no move, take-off or landing
    in the log, than the place in the player's line, and then the error names the place of the
    player and no line; at what can be no site of that body; with a module that is no plain name;
    behind another refit, with modules that no change of one bay makes of those that it left; or
    after which what was paid and the balance together are not what the player had and got back,
    where at the first fact of money what they had is an amount that a `player` record can give
    (`a_load_refuses_a_refit_that_cannot_be`, `a_load_holds_a_refit_to_one_bay_of_the_refit_before`
    and `a_load_refuses_a_refit_far_from_where_the_player_started`, in
    `crates/core/tests/saves.rs`);
  - a take-off or a refit without a line of the ship, a line of the ship with neither, and a ship's
    line that the facts do not lead to, with a module that is no plain name, or, as for a player's line,
    with anything but an ID in the `auth` layer with two segments; a second line of a ship; and,
    through the order of the lines, one with the ID of the player
    (`a_load_refuses_a_line_of_a_ship_that_cannot_be`, there);
  - a player's line with an ID that no player can have: anything but an ID in the `auth` layer
    with two segments, which is what "directly under a realm" comes to in every world. Else a
    save could give the player the ID of an item of the world, and after a take of that item
    the save had two lines with one ID and did not load again (run, #30);
  - a second line of a player, whatever its ID: a game has one, and the load would drop the other.
    Two lines with one ID do not load, but for the player's and their purse's, and for a shift, a
    market, a suspended line, a ship, a hunted herd, a dead resident and an item, which can be used
    up ([below](#the-narrators-facts-and-the-shift)). Their order refuses them (D5), or, for an
    `item` and a `used` line, the facts;
  - a header that names one pack twice;
  - a fact of a rule of the tick that no tick can have made there
    ([markets](#markets-and-the-facts-of-a-rule), [lines](#suspended-lines-and-the-rule-transport));
  - a consult or an outcome that cannot follow the facts before it, and a deadline that passed without
    an outcome ([below](#the-narrators-facts-and-the-shift)).
- **The ship's line is the ship at the end.** So the first fact of the ship promotes it with the
  line, and a load takes from that nothing that a later fact could have changed: the modules count
  from the first `refitted` on, the fuel from the first fact that holds it, and until then the fuel
  is unknown, whatever the line says (`a_save_after_a_flight_and_then_a_refit_without_the_tank_loads`
  and `a_game_with_refits_saves_loads_and_replays_the_same`). What no fact says comes from the line.
- **What a load does not check,** and takes as the save has it.
  Of these the load report has only what this world does not have: the parent of a drop or a
  throw (W7), the body of the player (W6), and a generator or a pack (W1, W3):
  - the parent of a drop or a throw, or whether it exists, not even against other drops at the
    same place.
    So a log with two parents for one place loads, although no new game writes it: a game that
    goes on from a save with a wrong parent writes the right one at its next drop there;
  - whether the world has the item of a take, and whether it is an item there;
  - of a kill, beyond what C8 of [ADR 0022](0022-life-wildlife-and-combat.md) says: whether the
    world has the target, whether it was there, how far from the player and on which body,
    whether the weapon is one and `ranged` as the fact says, how many animals the herd had, and
    whether a resident had the home, work and shift of their `dead` line;
  - whether the world has the body of a place in the log, but for the player's last place;
  - where a throw landed, how far that is from the player, and whether time passed before it;
  - the reach of a take of an item that was not dropped before;
  - the place where the game started. The log says it only with a drop before the first move or
    take-off, or, to within the reach of the ship, with a refit there, and with no move and no
    take-off it is the place in the player's line;
  - the kind of an item, which is in its entity line;
  - whether the world has the site of a landing, where a take-off, a jump or a landing put the ship,
    whether the tank had what a jump or a landing says it has, beyond what this decision says above,
    the hull in the ship's line, and the modules and the fuel there that no fact says;
  - whether the world has the settlement of a refit, whether the packs have its modules or join
    them, whether the ship has so many bays, what the first refit changed, what their tanks hold,
    and what was paid and returned for them, but that the money adds up;
  - whether the world has the line and the stop of a purchase, whether the player was there, what
    the fare was, and what money the player had before the first fact of it, beyond the largest
    that a record can give;
  - whether the world has the line of a boarding, whether the player was at a stop, which vehicle
    left then, how long the ride takes, and where it ends;
  - what an `endured` says, within its range, and whether what harms the player changed where
    there is none;
  - what a use gave, which is in its fact (`a_load_takes_what_a_use_gave_from_its_fact` in
    `crates/core/tests/life.rs`), and how long a sleep was, where waits right before it are one fact
    with its wait;
  - the stock and the price in a fact of the rule `market`, and whether each whole hour of a wait
    has one;
  - whether a fact of the rule `transport` says what the stock of the markets asks for;
  - whether there is a market where a consult asks about one, whether the player was there, and the
    percentage and the text of a fallback, beyond their range and form;
  - whether any world could have the body of the player's place, or a generator or a pack that
    the header names;
  - a generator that the header names twice: the last version counts (run).
- **Of the world, only another setting's ID refuses a save** (D8), and a generator that gives
  an error (below W8). What the header says of the generators and the packs, the ID in the
  player's line, the body of the player's place and what the promoted items are in are
  compared with the world, and a difference is a line of the load report (W1, W3, W6 and W7).
  Of what the player's line shows to be wrong in every world, a load refuses an ID that no
  player can have, a second player, and the centre of a body (D13).
- **D14. The content hash of a pack is over the bytes of its files** (R11): `pack.toml` and the
  record files, each with its name, in the order of the names, through the hasher of ADR 0002,
  D5. So a change in a comment is a change. The loader takes it when it reads the files, and the
  setting keeps it (`Setting::content_hash`). A save reads no file, and names the packs as the
  game has them, whatever happened to the files since. With `Setting::load_with_text` it is the
  hash that the pack will have once that text is in the file. `Setting`'s equality compares the
  hash of each pack, so two loads that differ only in a comment in a file of a pack are not
  equal. A comment in `setting.toml` is in no hash, and makes no difference.
- **D15. The sample save has a setting of its own** (R12), in
  `crates/core/tests/fixtures/saves/v1/`, because the packs of the demo change with the game and
  the hash of a changed pack no longer fits the save. Once on `main`, the files there do not
  change. The content hash (D14) guards `pack/pack.toml` and `pack/records/world.toml`: with one
  changed byte in either, the sample still loads since #30, but its load report has a line for
  the pack, which the tests that load a sample file as it is in its own setting do not expect
  (`crates/core/tests/saves.rs` and, for x86_64 too, `crates/core/tests/determinism.rs`). For a
  generator that the standard set has and the header of a sample file does not name, the tests there
  expect a line of the report, and an entry in the header of a written save that they compare with
  the file (#270). So a PR that adds a generator changes no expectation there.
  A PR that gives a generator a new version can change the expected load report of any test that
  loads a sample save or an edited copy of one, and what a test expects that compares a written
  save with a sample file. The new expectation has the lines that this gives, each with its reason
  in the PR, which is no weakening.
  The comment at the top of `world.toml` still says that the save no longer loads then; the file
  does not change, so the comment stays. `setting.toml` is in no hash: with a changed
  comment there, the sample loads and every test of the core passes. The setting of
  `v1-market.jsonl` is in `crates/core/tests/fixtures/saves/v1-market/`: the pack of `v1`, and a pack
  of its own that adds a market, and a `gm` to one moon. The same holds for its files (#32). That of
  `v1-narrator.jsonl` is in `crates/core/tests/fixtures/saves/v1-narrator/`: the pack of `v1`, and
  one with a `gm`, a market and the texts for the narrator. The same holds for its files (#33), and
  the acceptance tests of A10 play there too ([ADR 0011](0011-narrator-interface.md) and
  [ADR 0013](0013-http-narrator-provider.md), "What A10 relies on"). That of `v1-use.jsonl` is in
  `crates/core/tests/fixtures/saves/v1-use/`: the pack of `v1`, and one with things to use. The same
  holds for its files (#278). That of `v1-throw.jsonl` is in
  `crates/core/tests/fixtures/saves/v1-throw/`: the pack of `v1`, and one that gives a moon a `gm`.
  The same holds for its files (#281). That of `v1-ship.jsonl` is in
  `crates/core/tests/fixtures/saves/v1-ship/`: the pack of `v1`, and one with a ship, a `gm` for both
  moons and a site on the other one. The same holds for its files (#283). That of
  `v1-generated.jsonl` is in `crates/core/tests/fixtures/saves/v1-generated/`: the packs of
  `v1-ship`, and one that gives the realm a `system_grid`. The same holds for its files (#290).
  That of `v1-jump.jsonl` is in `crates/core/tests/fixtures/saves/v1-jump/`: the packs of
  `v1-ship`, and one with a star, a small rough moon, a second system, the motion of the bodies, a
  market and the texts for the narrator. The same holds for its files (#292), and the acceptance
  test of B8 plays there too ([ADR 0020](0020-ships-flight-and-the-drive.md), D29).
  That of `v1-endured.jsonl` is in `crates/core/tests/fixtures/saves/v1-endured/`: the packs of
  `v1-ship`, and one that gives both moons an environment that harms. The same holds for its files
  (#286), and the acceptance test of B18 plays there too
  ([ADR 0022](0022-life-wildlife-and-combat.md), "What the acceptance test of B18 relies on").
  That of `v1-ticket.jsonl` is in `crates/core/tests/fixtures/saves/v1-ticket/`: the pack of
  `v1`, and one with money for the player, a site and a line. The same holds for its files (#285).
  That of `v1-refit.jsonl` is in `crates/core/tests/fixtures/saves/v1-refit/`: the pack of `v1`,
  and one with money for the player, a `gm` for both moons, two settlements, a ship and module
  kinds. The same holds for its files (#299), and the acceptance test of B10 plays there too
  ([ADR 0020](0020-ships-flight-and-the-drive.md), D35).
  That of `v1-kill.jsonl` is in `crates/core/tests/fixtures/saves/v1-kill/`: the pack of `v1`,
  and one with a `gm` and an environment for a moon, a species of grazers and two weapons. The
  same holds for its files (#310), and the acceptance test of B19 plays there too
  ([ADR 0022](0022-life-wildlife-and-combat.md), "What the acceptance test of B19 relies on").
  That of `v1-far.jsonl` is in `crates/core/tests/fixtures/saves/v1-far/`: the packs of
  `v1-generated`, and one that puts Lode on the map and gives the ship a jump drive. The same holds
  for its files (#308), and the acceptance test of B9 plays there too
  ([ADR 0020](0020-ships-flight-and-the-drive.md), D41).
  That of `v1-lines.jsonl` is in `crates/core/tests/fixtures/saves/v1-lines/`: the pack of `v1`,
  and one with a moon without settlements, a market, a line that it supplies, a second line and the
  texts for the narrator. The same holds for its files (#301), and the acceptance test of B15 plays
  there too ([ADR 0021](0021-transport-network-and-fast-travel.md), "What the acceptance test of
  B15 relies on").
  The record file that `v1-market`, `v1-narrator`, `v1-throw` and `v1-use` each add says at its
  top that with a changed byte the load report is no longer empty. Those reports are not empty
  without one either: each has a line for every generator that the header of its sample does not
  name, and there is at least one (`with_added` in `crates/core/tests/saves.rs`). A changed byte
  adds the line of the pack to them. The files do not change, so the comments stay.

## Markets and the facts of a rule

The research team decided this on 2026-12-24 (#32, P13 to P15 and the ruling of 16:48). What a market
and a rule are is in [ADR 0010](0010-macro-tick-and-market.md).

- **The lines** (P13):

  ```json
  {"entity":{"id":"auth:/...","kind":"market","state":{"stock":3997,"price":1501}}}
  {"fact":{"seq":1,"time":216000,"cause":{"rule":"market"},"kind":{"markets":[{"id":"auth:/...","stock":3997,"price":1501}]}}}
  ```

  The cause says which kinds a fact can have. So a line with the cause `player` and a kind of a rule
  is refused, and one the other way round too.
- **Only a market that a tick has changed has a line.** Without one, a market starts from its record
  at the time of the save. So a save from before there were markets loads.
- **A load runs no tick,** and compares no market with the packs. Of a fact of the rule `market` it
  checks what the log alone shows (P14). Those of `narrator-fallback` are
  [below](#the-narrators-facts-and-the-shift):
  - its `seq`, and that its cause is the rule of its kind;
  - its time is a whole hour, inside the `waited` before it, and later than the fact of this rule
    before it, if one is in the same wait;
  - between it and that `waited` there is no fact of the player but one `moved`. Behind a `moved`,
    its time is the last whole hour that the wait reaches, however long before the end of the wait
    that is ([ADR 0010](0010-macro-tick-and-market.md), P4);
  - it names one market at least, in the order of the IDs, each once, and none with the stock and the
    price that the log gave it before.

  Implementer: each of these is "the fact cannot follow those before it", with the line. At the end
  the markets that the facts made are those of the entity lines, or the load gives
  `LoadError::Facts` with `markets`.
- **An item and a market can have one ID** (P15). The packs changed, and the player took an item that
  is now where the market was. Its save has to load again (D13). So the line of a market can come
  after that of an item with the same ID, in that order. The item can be used up: its `used` line
  comes after that of the market (`a_used_item_and_a_stored_market_can_have_one_id` in
  `crates/core/tests/saves.rs`). Which lines can share an ID is under "Lines with one ID"
  ([below](#the-narrators-facts-and-the-shift)).
- **A stored market whose record is gone** stays in the save, and is no line of the load report. The
  line of the pack says what changed.

## Suspended lines and the rule transport

What the rule does is in [ADR 0021](0021-transport-network-and-fast-travel.md), D42 (#301). This is
no new format (D7).

- **The lines:**

  ```json
  {"entity":{"id":"auth:/...","kind":"line","state":{"since":648000}}}
  {"fact":{"seq":6,"time":648000,"cause":{"rule":"transport"},"kind":{"lines":[{"id":"auth:/...","suspended":true}]}}}
  ```

  Only a suspended line has an entity line, with the time of the tick that suspended it.
- **A load** asks of a fact of the rule `transport` what it asks of one of the rule `market`, with
  one difference: it can have the time of the fact of the rule `market` right before it, as the two
  rules of one tick do. It names one line at least, in the order of the IDs, each once, and each
  change is one: no running line runs again, and no suspended one is suspended
  (`a_fact_of_the_rule_transport_that_cannot_be_there_is_named` and
  `a_fact_of_the_rule_transport_can_be_the_only_one_of_its_tick` in
  `crates/core/tests/saves.rs`). It compares no line with the packs.
- **A load refuses a `bought` and a `boarded` of a line that is suspended there,** and takes a
  `bought` over a ticket of a suspended line (ADR 0021, D43 and D44;
  `a_ticket_or_a_ride_of_a_suspended_line_is_refused` there).

## The narrator's facts and the shift

The research team decided this on 2026-12-23 and 2026-12-24 (#33). What a consult, its outcome and a
shift are is in [ADR 0011](0011-narrator-interface.md). This is no new format (D7): a loader that
does not know these kinds, or the cause `narrator`, stops and names them.

- **The lines:**

  ```json
  {"entity":{"id":"auth:/...","kind":"demand","state":{"percent":-7}}}
  {"fact":{"seq":1,"time":0,"cause":"player","kind":{"consulted":{"market":"auth:/..."}}}}
  {"fact":{"seq":2,"time":0,"cause":"narrator","kind":{"narrator_shift":{"market":"auth:/...","percent":-7,"text":"..."}}}}
  {"fact":{"seq":2,"time":0,"cause":{"rule":"narrator-fallback"},"kind":{"fallback_shift":{"market":"auth:/...","percent":3,"text":"..."}}}}
  ```

  The first is the shift that holds for a market, under the ID of the market. It is no field of the
  line `market`, which would be a change to a line. A market without a shift has none.
- **A save has no other sign of an open request.** The last `consulted` has no outcome behind it, and
  the load works out the deadline from its time.
- **Lines with one ID** are in the order of their kinds: `dead`, `demand`, `herd`, `item`,
  `line`, `market`, `player`, `purse`, `ship`, `used`. All but `player` and `purse` can share one ID, no kind twice and never
  `item` with `used`. The line of the player shares its ID with that of the purse, which is behind
  it, and neither of the two shares it with another.
- **A load asks the log alone,** with the validator that the game has. It refuses, as "the fact
  cannot follow those before it" or with the text of the `CommandError` or the `Rejection`:
  - a consult while one is open, at the largest `u64` of time, or about the player's own ID, which
    would give a shift the ID of the player (implementer);
  - an outcome where no consult is open, or about another market;
  - a proposal that the validator refuses, and a fallback outside -10 to 10 or with a text that no
    shift can have;
  - an outcome before the deadline that has not the time of the clock, and one of the narrator at the
    deadline or later;
  - anything else where the clock has reached the deadline and the outcome is missing. Between the
    `waited` that reached it and the outcome only the ticks up to the deadline can be, and, if a step
    reached it, one `moved` right behind the `waited`. Else the game would later make a fact that is
    older than its clock allows, and its next save would not load.

  At the end the shifts that the facts made are those of the entity lines, or the load gives
  `LoadError::Facts` with `demand`. If the clock has reached the deadline and the log ends without the
  outcome, it is `outcome of the last consult`.
- **An outcome inside a wait does not end the claim of the wait on its hours:** ticks later than it
  can follow. A fact of the player ends it, a consult too, but for one `moved` right behind the
  `waited`, which leaves it the last hour.
- **A macro fact right behind a `moved`** is what the last step reached: the last whole hour or the
  deadline, or one after the other. Or it is the outcome that `Core::pump` made of an answer, at the
  time of the clock.
  Implementer: a load takes a deadline there however long before the end of the wait it is, as it
  takes the last whole hour. No game makes a log with one more than 23 units before that end.
- **A shift whose market no pack has** stays in the save, and is no line of the load report, as for a
  stored market.

## A save in a changed world

`VISION.md` wants an older save to load after a generator (A4) or a pack (A5) has changed, with
all that the player touched as they left it. `Core::load` takes the standard generators, and
`Core::load_with` the ones that it is given. Each gives a `LoadReport`, whose `differences` are
a typed list. "Saved" is what the save has, and "here" what the world has that it is loaded into.

- **W1. Another version of a generator is a line of the report and no error:** its name and both
  versions. A generator that only one side has is such a line too, with no version on the other
  side. What was promoted, who was killed and what the `herd` lines have come from the save, and
  all else from the generators that are here, also how many a hunted herd has by now.
- **W2. A promoted item stays where it is.** If what it was dropped in or landed in is gone, it is
  at the same place in the nearest thing around it that is left, and the report says so (W7).
- **W3. The packs are compared by ID, version and content hash** (D14). The report names a pack
  that is missing, added, at another version, or at the same version with other content, and
  the packs that both sides have, if they are in another order than in the save. The order
  decides which pack sets a field. So an edit that forgot the version is seen, and so is one that
  changes only a comment.
- **W4. A load keeps every fact, every promoted entity and what was killed,** whatever became
  of the packs. A fact
  can name a thing that no pack has now.
- **W5. Severity** medium, for the reasons in #30.
- **W6. A missing or changed pack never refuses a load.** So the setting can have another player
  than the save, or none: the game keeps the one of the save. And the player can be on a body
  that the world does not have, of a pack or generated, or, on foot, that has no regions now: they
  stay there. Both are lines of the report. A ship can be at a body without regions
  ([ADR 0020](0020-ships-flight-and-the-drive.md), D27), so aboard such a body is no line, the ship
  flies there, and the table's rows for `step`, `gravity`, `flight`, `sky` and `Teleport` are not
  for it: they answer as D27 says.
  A drop on foot on such a body is refused with `NoSuchBody`, as a step is, and changes nothing
  (run). The table is what each command and each method of the loaded game does there (run, in
  `crates/core/tests/saves.rs`:
  `each_call_has_an_answer_where_the_world_has_no_regions_on_foot_and_aboard` for a pack's body,
  and `each_call_has_an_answer_where_a_generated_body_is_gone_or_has_no_regions` for a generated
  one; `system_position` asks for no body, and neither test calls it). Aboard the
  ship, `Take`, `Drop`, `UseAnomaly`, `BuyTicket`,
  `Board`, `Travel`, `ConsultNarrator`, `TakeOff`, `Refit`, `throw` and `attack` are refused with
  `Aboard` before the world is asked.
  Each other call does aboard what it does on foot, but where its row says otherwise. On a ride
  what ADR 0021, D35, refuses with `Riding` is refused before the world is asked too, and each
  other call does what it does on foot, but where its row says otherwise (run:
  `each_call_has_an_answer_on_a_ride_where_a_generated_body_is_gone_or_has_no_regions`).

  | Call | There |
  | :--- | :--- |
  | `Teleport` | checks only the place it goes to; works to a body with regions, else `NoSuchBody` |
  | `Wait`, `Use` | work |
  | `Sleep` | works; on a ride it ends before the arrival, or is `Riding` (ADR 0021, D35) |
  | `Take` | asks reach only: `NoSuchItem` for an item whose body the world lacks, else as anywhere |
  | `Drop` | `NoSuchBody` for what is carried |
  | `throw` | `NoSuchBody` for what is carried |
  | `attack` | `NoSuchBody`, also without a weapon |
  | `set_move_input`, `set_flight_input`, `jump` | set the input, ask nothing |
  | `step` | `NoSuchBody`, changes nothing and keeps the jump; aboard the ship it works, and the ship holds still; on a ride it works, and the player is where `ride` says |
  | `flight` | `None` on foot; aboard the ship's flight, with no height |
  | `TakeOff` | `NoSuchBody` at a ship that stands there, else as anywhere |
  | `Land` | `NotAboard` on foot; aboard `NoSuchSite` for every site |
  | `JumpTo` | `NotAboard` on foot; aboard it refuses as `jump_plan` does, and else leaves, also from a body of a pack that is gone |
  | `jump_plan` | asks for the goal and for where the ship is, not for the player on foot: `NoSuchBody` for a goal that the world lacks, `AlreadyThere` for the ship's own, the reasons of ADR 0020, D39, for one of another system, else a plan |
  | `jump_goals` | `NoJumpDrive` for a ship without a drive; it asks for no body |
  | `BuyTicket` | `TicketHeld` with a ticket, but for one of a suspended line (ADR 0021, D44); else `NoSuchLine` for a line that the game has not, as a generated one of such a body, `NoSuchStop` for a stop that the line has not, and else `NotAtStop` |
  | `Refit`, `refit_plan` | `Riding` on a ride; else `NotAtSettlement` at a ship that stands there, else as anywhere |
  | `ship` | gives the ship |
  | `Board`, `boarding` | `Riding` on a ride; else `NoTicket` without one; else `LineSuspended` for a suspended line; else `NoSuchLine`, `NoSuchStop` or `NotAtStop`, as for a purchase (`boarding_is_refused_where_the_world_has_no_regions`) |
  | `landing_sites` | none while the ship is at such a body |
  | `region` | `None` |
  | `ground` | `Ok(None)` |
  | `grounds` | `Ok`, with `None` for each place |
  | `gravity` | `Err(NoSuchBody)` |
  | `lines_at`, `landing_place` | ask for the body of the site, not the player's: for a site of such a body `lines_at` gives the lines of the packs that stop there and no generated one, and `landing_place` gives `None` (read; no test calls them here) |
  | `nearby` | empty from the world; the promoted items there that W7 gives, and the ship there where the world has the body |
  | `entity`, `contents` | do not ask the player's place, but for what is carried and a flown ship, which is where the player is. A ship is given only where the world has its body |
  | `market`, `line`, `departures`, `vehicle`, `money`, `ticket` | ask the packs and the game, not the player's place |
  | `ride` | the ride, with where its vehicle is, or where the player boarded if the world has no way for it (ADR 0021, D36) |
  | `environment`, `body`, `system` | ask the world, which has nothing of a body that it lacks |
  | `species`, `biome`, `herds`, `population`, `ports` | none for such a body |
  | `trip` | `NoSuchSite` for a site that the world lacks, else `NoSuchBody` |
  | `Travel` | `Riding` on a ride; else `Trip` with what `trip` gives |
  | `systems_near` | asks for the player's system, not the body: `NotOnMap` for a generated system that the world no longer has, else as anywhere |
  | `ConsultNarrator` | `NoSuchMarket` or `NoPrompt` if the packs lack those, else `NotAtMarket` |
  | `UseAnomaly` | `NoAnomaly` |
  | `pump`, `set_provider`, `system_position` | do not ask the player's place |
  | `sky`, and `sky::sky` with `Core::setting` | its own error |
  | `time`, `player`, `facts`, `state_hash`, `setting`, `condition`, `schedule_evaluations`, `macro_ticks`, `market_visits`, `save` | ask no world |

- **W7. What an item is in now is computed, never stored.** A load changes no state and writes no
  fact, so a save right after it has the lines of the old one after the header (run). The item's
  line and the last `dropped` or `threw` of the log still name the parent that it was dropped in or
  landed in.
  `Entity::parent` and `Core::contents` give the nearest step of that parent's ID that the world
  has. Implementer:
  - A step counts if the world has something with the same ID, layer included: an authored site
    at the path of a generated one is another site. A step that is an item or a resident now
    does not count ([ADR 0009](0009-lazy-resident-schedules.md), S6). A region counts if the
    body's grid has its slot.
  - With no such step it is the body, as long as the world has it, with or without regions. If
    the world does not have the body, no query gives the item. It stays in the save, and the report has it
    with no place here.
  - Of the promoted items, a query works out a parent only for those that pass every test that
    needs no parent (carried, body, distance; for `contents`, whether the ID asked for is a step
    of the saved parent, or the body). So `contents` of a site also works out that of an item in
    a building there, and then leaves it out. Nothing is kept between two queries.
  - **A load or a query makes a site at most once for the items** (#224, D1 and D2), however many
    things in it they name. For them the generator `site` runs at most once for each different
    site, `region` for each different region and `terrain` for each different body, beside what the
    query itself asks of the world. The bound is a count, because no wall-clock time is in the
    core (AGENTS.md, rule 4), and `a_site_is_made_once_however_many_things_in_it_the_items_name` in
    `crates/core/tests/saves.rs` counts. `Parents` in `crates/core/src/lookup.rs` holds one site at
    a time, because a save can name hundreds of thousands ("Limits"), and what is in them would take
    far more memory than the save (worked out, not run).
  - **`Parents::new` keeps its call of the generator `terrain`, though it uses nothing of what that
    makes** (#250, D2; read). Without the call, a replaced `terrain` that fails would no longer stop
    a load whose items it does not concern, against the ruling on #224 of 2026-12-25. The test named
    above counts the call.
  - 20,000 items, in a save of 11 MB. If they lie in one building: 0.06 s for the load, and 3.3 to
    3.7 ms for a `nearby` that gives them all. If each names another missing thing in one site: 0.08
    to 0.09 s, and 10 to 11 ms. If each names another real site: 1.74 to 1.76 s, and 1.68 to 1.69 s
    (three runs of each on 2026-12-25, in a release build on the development host). The worst case
    known is in "Limits".
- **W8. A save of another setting stays an error.** A setting has its own saves.
- **A hunted herd or a dead resident that this world does not have** stays in the save, and is no
  line of the load report (#310): a load compares these lines with the facts alone
  (`the_herd_of_a_species_that_is_gone_stays_in_the_save` in `crates/core/tests/saves.rs`).

Implementer:

- **A generator that fails is no missing body** (#290, [ADR 0019](0019-generated-systems.md),
  D16). `Core::load` gives `LoadError::Generate` where a generator fails for the body of the
  player or of a promoted item
  (`a_failing_system_generator_is_an_error_and_no_missing_body` in
  `crates/core/tests/core_api.rs`).
- **The list has a fixed order:** the generators by name; for each pack of the save, in its
  order, what became of it; the added packs in this world's order; the order of the packs; the
  player; the player's body; and the items by ID.
- **Some lines come back.** Those of the generators and the packs compare the header, and the
  next save has the header of this world, so they are gone when it is loaded here. Those of
  the player, the player's body and the items compare what the game holds, which a load does
  not change (W7). They come back at every load here (run):
  - that of the player, until the setting has that player again. A setting with no player
    gives the line too;
  - that of their body, until the player is on a body with regions;
  - that of an item, until the player takes it, or this world has again what it was dropped in or
    landed in. An item whose body the world lacks cannot be taken (W6), and one on a body without
    regions only by a player on foot who has it in reach already, because no step, teleport or
    landing leads there.
    So the line of an item whose body the world lacks goes only when the world has again what it was
    dropped in or landed in, and so does that of an item on a body without regions, unless it is
    in reach.

  So a report that is not empty does not always say that the world has changed since the save.
- **The report has no text of its own.** What the player is shown of it is the client's part
  ([ADR 0016](0016-client-rendering-and-floating-origin.md), D9). Its names of packs and
  generators can be any text of the save, whole, so whoever shows them has to cut and escape
  them, as "Limits" says of an error.
- **A generator can give an error** while a load looks for what an item is in. Then the save does
  not load (`LoadError::Generate`). The standard ones give none for a setting that loaded (read).
  Which error a load or a query stops with, if several sites would give one, is not promised, only
  that it stops: only a replaced generator gives one, and in milestone 1 only tests replace one
  (`Parents::new` in `crates/core/src/lookup.rs`).

## Limits

A save can come from anyone, so `Core::load` takes any bytes. Implementer:

- **A save has at most 256 MiB, and a line at most 1 MiB** (`MOST_BYTES`, `MOST_LINE` in
  `crates/core/src/save.rs`). A game that would need more cannot be saved (`TooLong`), rather
  than give a save that does not load. In the sample, the lines of the
  item that was taken and dropped have 748 bytes, and 924 with the move there, so that is room
  for more than 280,000 such items.
- **Memory** is in proportion to the size of the save, at most a few bytes for each byte of it.
  A save of 243 MB with 1.2 million carried items under the shortest IDs that tell them apart
  took 1.1 GB beside its own bytes, and 2.2 seconds, in a release build on the development host
  (run).
- **Time** has no limit of its own. The generators run for each different site, region and body
  that the items name, and not for each item (W7). Their number has no limit now, because a limit
  would refuse an honest save or leave lines out of its report: whoever lets the client load the
  save of another person decides on this again (#224, D3). An authored site runs no generator for
  what is in it, and costs two passes over all records of the setting instead, one for the buildings
  and one for the items (`World::in_site` in `crates/core/src/lookup.rs`, which calls
  `Setting::records`).
  The generator `system` runs during a load too (#290), and a view keeps only the system that
  it made last. Where each stored parent is under its body, as a game writes them, the items of
  one system are looked up one after another. Where the parents do not follow the bodies, it
  can run about once for each different pair of parent and body. The lookup of what 20 items
  are in, on bodies of two generated systems by turns, ran it 4 times with each parent under
  its body and 21 times with all parents under one body (run, by counting in a test that is
  not in the repository).
  Two saves just under 256 MiB:
  - 488,265 items that each name another missing thing in one site of the demo,
    `gen:/corrowan/dassery/pellerby/r4-2-4/site-1`: 1.9 s, and 55 s with the code before #224.
  - 488,412 items that each name another real site of Tannerow, each in another region: 39 s. This
    is the worst save known, and not much better than the first one was. The sites are the ones with
    the most in them that we found there.

  All run on 2026-12-25, in a release build on the development host (aarch64). A program that is not
  in the repository made the saves and timed `Core::load`. A shift of the narrator looks up the last
  one of its market, and does not read the log.
- **Nesting.** No type of a line holds itself, and what a first pass over a line skips, it skips
  without recursion. A line with 131,072 open brackets is an error and not a stack overflow
  (run, in a test).
- **Counts** have no limit but the size of the save.
- **Why a line has a limit of its own** (#121, D4). It bounds what one line makes a load hold
  beyond the bytes of the save: the line as parsed, and the message of an error, which escaping
  can make six times as long as the line. A seed of 1,047,576 bytes of U+007F gives a message of
  6.3 MB (run, in a test).
- **Text.** An ID has to be a path ID and an item kind a plain name, so both are short. The fields
  of an error can hold text of the save as it is. What is shown of it, the `Display` of
  `LoadError`, is bounded (#121, D3), and so is that of a `Problem` of a pack or a setting:
  - It has at most 1,024 bytes of each line of a message, and of each name or value beside it,
    with the characters that rule 4 of D3 in [ADR 0011](0011-narrator-interface.md) refuses
    escaped (#253; `an_error_escapes_what_can_turn_break_or_hide_its_line` in
    `crates/core/tests/packs.rs`). U+200C and U+200D are not in that rule and are not escaped.
    A longer text is cut between two characters and ends with
    `... [cut]`, which is part of the 1,024 bytes. If a save differs from the game only in what
    is cut, the two texts shown are the same.
  - Implementer: a `Problem` shows at most 8 lines of its message, and then the mark, because a
    value in a pack can have any number of line ends. So a report, which has at most 100
    problems, has at most 1.24 MB.
  - Outside tests these errors are shown by `Display`, never with `{:?}`, and never unwrapped,
    because the fields are whole (read: a search of `crates/*/src` for `{:?}`, `unwrap` and
    `expect`, and the places that load a setting, a pack or a save).

## Considered options

- **Only the facts, and a replay to load (rejected).** `VISION.md` wants what the player touched
  to stay as it is when a generator changes. A replay would ask the new generator what the item
  was.
- **Only the state, without the facts (rejected).** The fact log is part of the save
  (`VISION.md`, State).
- **No check that the facts lead to the state (rejected).** It costs one pass over the facts,
  and without it a broken save gives a game whose history is not its own.
- **A save without its last line end (refused).** The core writes none, so it was cut off.

## Consequences

- The names of the facts and their fields in `crates/core/src/fact.rs` are the names in the save.
  Renaming one is a new format. So is renaming a field or a variant of `Cause`, `Position`,
  `StoredItem`, `UsedItem`, `Place`, `StoredMarket`, `ChangedMarket`, `StoredDemand`, `StoredShip`,
  `StoredPurse`, `StoredHerd`, `StoredResident`, `StoredLine`, `ChangedLine` or `ShipPlace` there, of `Ticket` in `transport.rs`
  or of `ShiftDemand` in `narrator.rs`, or the rules `market`, `transport` and `narrator-fallback`, or a field or
  a variant of the types of the lines in `crates/core/src/save.rs`, or a kind of entity there
  (`dead`, `demand`, `herd`, `item`, `line`, `market`, `player`, `purse`, `ship` and `used`), and so is
  another way to write an `AcceptedShift`, a `GameTime`, a `PathId` or a `Version`. The name of a
  Rust type is in no line.
- A new field of `State` goes into the save, the load, and `State::hash`. Four do not, because they
  follow from the facts: the open consult, when the narrator last changed each market, what the
  condition of the player follows from ([ADR 0022](0022-life-wildlife-and-combat.md), D6), and the
  time from which the tank of the ship fills ([ADR 0020](0020-ships-flight-and-the-drive.md), D38).
  The ride follows from them too and has no line, but the hash has it while there is one
  ([ADR 0021](0021-transport-network-and-fast-travel.md), D33), and so the numbers of the killed
  animals ([ADR 0022](0022-life-wildlife-and-combat.md), C6 and C9).
- `nearby` and `contents` look at every promoted item that is not used up. With hundreds of
  thousands of them that needs an index.
- Since #30 a new version of a generator makes no older save an error: the load report names the
  generator and both versions, and what was not promoted is generated again, but for what was
  killed.

## Not verified

- Loads on x86_64 beyond those of the core's test targets `determinism` and `acceptance`, which the
  gate runs there under qemu (`scripts/gate.sh`). Neither target compares the header line of a
  save that it writes with that of a sample save.
- The first ID counts between a generated and an authored place (D1): no test. With
  `.next()` in place of `.min()` for sites in `World::building_or_site`, every test of
  `saves` stayed green (a reviewer of PR #144, in a scratch clone).
- That `Parents::new` in `crates/core/src/lookup.rs` empties `things` between two sites: no test.
  It bounds memory, which no test of the core sees, and changes no answer (#250, D3; read).
- Loads into a changed world on x86_64 beyond those of `determinism` and `acceptance`: those of
  `crates/core/tests/saves.rs`, among others, run on aarch64 only.
- The memory of a load into a changed world was measured once, by a reviewer of PR #163: at
  most 1.03 GB at the greatest size, with the 264 MB held before the load.
- A saved player under another `terrain` generator: no test. The load leaves their place as it
  was, and for a player on foot the first live step is the one of any player off the ground
  ([ADR 0008](0008-live-level-and-gravity.md); read).
