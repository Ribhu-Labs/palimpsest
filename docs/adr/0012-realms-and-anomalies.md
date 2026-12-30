# Realms, and the anomalies between them

`VISION.md` wants realms: separate universes in one setting, with one timeline and one save. A11
asks for the proof, a trip to a second realm and back with a save and a load on each side. So a
pack can have a kind of site, the anomaly, that leads to another one, and the player has a command
to go through it.

The research team made decisions D1 to D5 under AGENTS.md rule 12 (#34), and settled the details in
comments there on 2026-12-23, 2026-12-24 and 2026-12-25. The words "realm", "site"
and "anomaly" are in [CONTEXT.md](../../CONTEXT.md), and the fields of the record are in
[ADR 0004](0004-content-pack-format.md), "The first record types". The command is `UseAnomaly` in
`crates/core/src/command.rs`, and what the loader refuses is in `Setting::incomplete` in
`setting.rs` beside it.

## Decisions

- **D1. One game holds every realm of its setting,** with one clock, one fact log and one save. A
  realm is the first segment of a path ID ([ADR 0003](0003-path-ids-generators-and-world-scale.md)),
  so neither the state nor the save needs a part for each realm.
- **D2. An anomaly is a site that a pack has,** with the field `leads_to`. A site already has an ID,
  a place on the ground and an entity, so nothing else had to be made. Where an anomaly leads is a
  choice of the author, so generators make none.
  - **Nothing ties the far side to the near one.** An anomaly can lead one way. That can be meant,
    and an author who wants the way back writes it.
  - **A later pack can change where an anomaly leads, but not make it another kind of site:** a merge
    has no way to take out a field. A way to do that would be a new part of the pack format, which
    nothing needs yet.
    - **When a site with `leads_to` is no anomaly, the loader blames the pack that made the
      mistake:** if some pack had left the site a whole anomaly, that is the pack that changed
      `kind`, at `kind`, and else the one that set `leads_to`, at `leads_to`. Rejected: to ask only
      whether any pack ever gave the site the kind anomaly, which is shorter, but names the wrong
      pack when the kind is changed before a third pack adds `leads_to`. That is the second case of
      `of_three_packs_the_one_that_broke_the_anomaly_is_reported` in `crates/core/tests/packs.rs`.
- **D3. The use of an anomaly is a teleport to the ground at the far side,** from at most 5 m away. It
  is logged as the same fact, `Moved`. So the format of the save, the rules of the log
  ([ADR 0005](0005-core-api-facts-and-state.md), D13) and the replay stay as they were. The price: the
  log does not say that the player used an anomaly. A later milestone can add a kind of fact if
  something needs to know.
  - 5 m is a first value.
  - Of several anomalies in reach it is the first by ID, as a drop does with sites that overlap
    ([ADR 0006](0006-save-format.md), D1).
  - Without ground at the far side the command gives `NoSuchPlace` and changes nothing of its own,
    as a teleport there does.
  - An open consult stays open on the way, because its deadline is a time of the one clock (D1)
    (`a_consult_ends_at_its_deadline_in_the_other_realm_too` in `crates/core/tests/anomalies.rs`).
  - The ID of the player does not change. An ID says where an entity was made, not where it is.
  - Where an anomaly is comes from the packs, and no save can move it. A save can have an item under
    the ID of an anomaly. A load does not refuse it, because what a load refuses does not depend on the
    packs ([ADR 0006](0006-save-format.md), W4 and W6). So the command asks the world, without what is
    saved.
- **D4. The macro tick runs in every realm,** wherever the player is, because the realms share one
  timeline. It did so before ([ADR 0010](0010-macro-tick-and-market.md), D1).
- **D5. The demo has a second realm, Ullendry,** in `packs/demo/records/ullendry.toml`. Its system has
  a single body, without a sun. The acceptance test of A7 counts the bodies of the demo that go round
  another, and such a test changes only by the owner's decision. So the world has no body to go round.
  The first realm's anomaly is far from the start, so that what is there stays as it was.
  - The one body of the second realm, Stennick, is itself the origin of its system, so
    [ADR 0009](0009-lazy-resident-schedules.md), S1, decides the hour there.
  - **The name of the second realm sorts after `corrowan`.** The acceptance test of A3,
    `crates/core/tests/acceptance/a3_bounded_saves.rs`, goes to the first two bodies with regions, in
    the order of the IDs. So it goes to Pellerby and Tannerow, as it did before. With the realm named
    `aullendry` it went to Stennick and Pellerby, and passed (run).
  - In the ADRs before this one and in ADR 0016, "the demo's planet" is Tannerow, and "its moon" is
    Pellerby.
  - An authored site of the demo is on one of the faces 0 to 3, so its region starts with `r0` to `r3`.
    The poles are in the middle of the faces 4 and 5. Near a pole the pieces turn by more than elsewhere
    when the origin goes to another region
    ([ADR 0016](0016-client-rendering-and-floating-origin.md), Consequences).

## Where it is tested

- `crates/core/tests/acceptance/a11_realms.rs` is the test of A11. It plays in a setting of its own,
  `crates/core/tests/fixtures/realms/`, because the demo grows and that test is the owner's once it is
  on `main`.
- `crates/core/tests/anomalies.rs` has the rules of the command, and the demo's own pair of
  anomalies.
- `crates/core/tests/packs.rs` has what the loader refuses, and the rule on the faces.
