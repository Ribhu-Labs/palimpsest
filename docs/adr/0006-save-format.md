# Taking and dropping, promotion, and the save format

`VISION.md` wants a dropped item to stay where it is for good (A2), a save that visits do
not grow (A3), and saves that every later version can read. So an item that the player
takes is copied into the saved layer, and a save is a text file of what is stored: the
header, the promoted entities, and the fact log.

The research team made decisions D1 to D10 on 2026-12-22 under AGENTS.md rule 12 (#27), and
D11 to D15 on 2026-12-23 (R8 to R12 in its comments, where R14 and R15 changed D9 and D7). The points marked "implementer" were left
open there and settled while building it. "Run" and "read" mean what they mean in
[ADR 0002](0002-rust-workspace-determinism-and-ci-installs.md).

This adds to [ADR 0005](0005-core-api-facts-and-state.md). Its D7 has two commands, and there
are now four. Its "An entity is on the ground" holds for every entity but a promoted item.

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
  - On a body with very small regions, where 60 m reach more than 1,000 of them, a drop fails
    with the error of `nearby`, `TooWide`.
- **D2. Where an item is, is state of the item:** carried, or a parent and a position. What is
  in a container or a building follows from that: what the generator or the packs put there,
  without the items that are elsewhere now, and with those that are there now. So taking an
  item out of a container changes the item and not the container. Implementer: `Core::contents`
  gives what is directly in a region, site, building or container, `Entity` has a `parent`, and
  `nearby` leaves out what the player carries.
- **D3. Promotion.** The first fact that changes an entity copies its whole state into the
  saved layer, and from then on the layers below do not count for it. For an item that is its
  kind and its place. A query promotes nothing. Implementer: only a take can be the first fact,
  because a drop needs an item that was taken. An authored item is promoted like a generated
  one.
- **D4. Format 1 is JSON Lines:** one JSON value on each line, written with `serde_json` and
  its `float_roundtrip`.
  - Golden data is append-only by line, and the base gate compares it by line. A binary format
    cannot be compared like that.
  - Without `float_roundtrip`, 20% of 5,000,000 `f64` values came back different (run by the
    research team, #27), and a save of a loaded game would not have the same bytes.
- **D5. The lines.** `golden/saves/v1.jsonl` has one of each kind.
  1. The header: `format`, the ID of the `setting`, the `seed`, the `time`, the version of each
     of the `generators`, and of each of the `packs` in load order its `id`, `version` and
     content `hash` (D14).
  2. An `entity` line for the player and for each promoted item, in the order of their IDs,
     with `id`, `kind` and `state`. The state of the player is the position. What they carry is
     in the lines of the items.
  3. A `fact` line for each fact, in the order of the log, with `seq`, `time`, `cause` and
     `kind`.

  For a player who touches nothing, the fact lines are the moves and waits of ADR 0005, D13: at
  most a `waited`, a `moved` and a `waited`, however many places the player visited.
- **D6. The same game gives the same bytes.** Lines are written from structs and sorted maps,
  never from `serde_json::Value`, whose order of keys another crate can change with a feature.
  Seeds and hashes are text, because JavaScript, and so an editor, reads a number above 2^53
  wrong. Times, durations and `seq` are numbers. They pass 2^53 only after 4.7 million years of
  game time, which one long wait can reach. A coordinate that is not finite is an error, because
  `serde_json` would write `null`.
- **D7. What a new format is.** A change to the lines, or to what an existing field means, is a
  new format, with a migration (AGENTS.md, rule 7). A new kind of entity or fact is not. A
  loader that does not know a kind, or a field, stops and names it. There is no code for a
  migration while there is one format. A PR that adds a kind of entity line or of fact to
  format 1 adds a new sample file under `golden/saves/` that holds it, with a test that loads it,
  and never adds a line to `v1.jsonl` (R15).
- **D8. `Core::save()` gives bytes,** and `Core::load(setting, bytes)` gives the game and a load
  report. The caller decides where the bytes live. Neither calls the narrator. Implementer:
  - The report is empty for now. A save whose setting, generators or packs are not the same
    here does not load, and the error has both. #30 decides what becomes of that.
  - `load` applies the facts again, with the code that applied them in the game
    (`State::act`), and the time, the place of the player and the items have to end as the
    header and the entity lines say. A save that contradicts itself does not load.
- **D9. The sample save,** `golden/saves/v1.jsonl`, comes from a session in
  `crates/core/tests/saves.rs`: a new game, a teleport into a generated building, two takes from
  one container, a teleport within the building, a drop, a wait of 30 standard days, and a
  teleport to another body (R14). So it has a carried item and one that lies somewhere, the
  player, the item and the first move are in three places, and one fact has a time after 0. A
  loader that takes one for the other does not get the state that the tests expect. No test
  writes the file.
- **D10. Severity** medium, for the reasons in #27.
- **D11. A replay checks a take and a drop as the game does** (R8). `Core::replay` turns every
  fact into its command and sends it through `Core::command`.
- **D12. The state hash covers the promoted items** (R9): the ID, the kind and the place of
  each. What the player carries follows from the places.
- **D13. A load refuses a log that no game can have, as far as the log alone shows it** (R10): a
  `seq` that is not the place of the fact, a time that is not that of the clock at that point,
  or moves and waits that ADR 0005, D13 would have joined or taken out. The error names the
  line. Implementer: a take of an item that the player carries, or that has no entity line, and
  a drop of one that they do not carry, are refused too.
  - It does not ask whether a fact fits the world: whether an item or a parent exists, whether a
    take was within reach, or whether a building was where an item was dropped. That is for #30.
  - The one thing of the world that it does check is that the player is at a place on a body of
    the setting, because every query starts there.
- **D14. The content hash of a pack is over the bytes of its files** (R11): `pack.toml` and the
  record files, each with its name, in the order of the names, through the hasher of ADR 0002,
  D5. So a change in a comment is a change. The loader takes it when it reads the files, and the
  setting keeps it (`Setting::content_hash`). A save reads no file, and names the packs as the
  game has them, whatever happened to the files since. With `Setting::load_with_text` it is the
  hash that the file will have once that text is in it.
- **D15. The sample save has a setting of its own** (R12), in
  `crates/core/tests/fixtures/saves/v1/`, because the packs of the demo change with the game and
  the hash of a changed pack no longer fits the save. Once on `main`, the files there do not
  change. If one of them does, the sample no longer loads and two tests fail.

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
- **Nesting.** No type of a line holds itself, and what a first pass over a line skips, it skips
  without recursion. A line with 131,072 open brackets is an error and not a stack overflow
  (run, in a test).
- **Counts** have no limit but the size of the save.
- **Text.** An ID has to be a path ID and an item kind a plain name, so both are short. An error
  can quote text of the save, and its control characters are escaped when it is shown.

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

- The names of the facts and their fields in `crates/core/src/fact.rs` are the names in the
  save. Renaming one is a new format.
- A new field of `State` goes into the save, the load, and `State::hash`.
- `nearby` and `contents` look at every promoted item. With hundreds of thousands of them that
  needs an index.
- Until #30, a new version of a generator makes every older save an error, the sample save
  included.

## Not verified

- That a save loads on x86_64 is checked for the sample save only, in the test target
  `determinism`. Writing one is checked on aarch64 only.
