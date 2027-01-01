# The content pack format, how packs merge, and what the loader reports

The base game, a GM's setting and a mod use one format and one loader
(`VISION.md`, Mods and editors), and saves will name packs and their records. We
write packs as TOML files of typed records, merge them field by field in load
order, remember which pack set each field, and refuse a setting in which the loader
finds a mistake.

The research team made decisions D1 to D13 on 2026-12-22 under AGENTS.md rule 12
(#25; D13 came from #48). The points marked "implementer" were left open there and
settled while building it. "Run" and "read" mean what they mean in
[ADR 0002](0002-rust-workspace-determinism-and-ci-installs.md).

## Decisions

- **D1. TOML,** parsed with the `toml` crate. It has comments, a duplicate key is
  an error, and `toml_edit` lets the editors change one field. By itself it leaves the
  rest of some files as it is, byte for byte, but not of every file (run by the
  implementer of #116). What it writes in another way, and what the editors do about
  that, is in [ADR 0014](0014-editors-front-end-and-browser-test.md), Changing a field,
  D1.
- **D2. A pack is a directory:** the manifest `pack.toml`, and record files
  `records/*.toml`, read in the order of their names. The manifest has an `id`, a
  `version` (`major.minor.patch`) and `[[dependencies]]`, each with an `id` and the
  lowest `version` that will do.
  - Implementer: a pack without a `records` directory has no records. Other files
    are ignored.
  - `pieces/` in a pack is the client's, and the core ignores it
    ([ADR 0016](0016-client-rendering-and-floating-origin.md), "Pieces from a pack") (#190). The
    client checks each file there before Godot reads it, and starts no script from it. That lowers
    the risk and does not remove it: a fault in Godot's reader that we do not know could still be
    used. So install a pack only from somebody you trust.
  - Implementer: a pack may come from anyone. Its `records` must be a directory, and
    its manifest and record files must be regular files. A link is refused, because it
    can lead out of the pack, and so is a FIFO, because opening one can wait for ever.
    A record file whose name is not UTF-8 is an error, because two such names can look
    the same.
  - Implementer: packs and the setting's file are parsed on a thread with a stack of
    128 MiB. `toml` limits how deep values are nested and how many parts a key has, but
    not both together. So a file of a few KB can hold thousands of tables in each other,
    and with the 2 MiB that Rust gives a thread, parsing it ended the process.
  - Implementer: a pack has at most 1 MiB of text, all its files together, and the
    setting's file has at most 1 MiB. `toml` can need more than 500 bytes of memory for a
    byte of text: 1 MB of the worst text we tried took 566 MB. The demo pack has a few KB. We
    start low, because a higher limit later refuses no pack that loads today. `Pack::parse`
    gets its text from its caller and has no such limit.
- **D3. A record** is one `[[<type>]]` table with an `id`. Its key is the type and
  the `id`. The same key twice in one pack is an error, also in two files. The `id`
  of an entity is a path ID in the `auth` layer, written in full; that of a
  definition is a plain name (D13).
- **D4. Records are typed.** An unknown type or field, or a wrong value, is an
  error that names the pack, file, record and field, as far as the mistake has them (an
  unknown type has no field). The types and fields are in
  `crates/core/src/record.rs`, and below.
  - Implementer: a TOML integer is not a float: `radius = 3000000` is an error, and
    `3000000.0` is right.
  - Implementer: a pack may set any part of a record. Which fields a record must
    have is checked after the merge.
- **D5. Merge.** Packs apply in load order. A later record with the same key
  overrides the earlier one field by field. Tables merge key by key; scalars and
  arrays are replaced whole.
  - Implementer: so a record is kept as its values by path, `params.octaves` for a
    field in a table, and the merge sets one path after the other. A key with a dot
    in it is not a path, and no field has one.
- **D6. Authored over generated.** A `site` record whose ID is the path of a
  generated site's slot, in the `auth` layer, replaces that site with everything
  under it. What is in it is what packs author under it; nothing is generated there.
  `Setting::sites` gives the sites of a region by this rule. A `system` record at the path of a
  generated system replaces it too, and stays in its cell
  ([ADR 0019](0019-generated-systems.md), D16 and D18).
  - Implementer: an authored site at a path where no site was generated is added to the
    region. One that is not in a region of a body with a `region_grid` is an error,
    because nothing could ever show it.
  - Implementer: a site's `position` is how far across its region it is, along the
    region's `i` and `j`, and not a direction from the body's centre. An author
    cannot then put it in another region than its ID says. It goes from 0.001 to
    0.999, where a property test shows that the direction leads back to the region, for
    grids of less than 2^24 regions along a side.
  - Implementer: a setting has no seed (a game has), so `Setting::sites` takes the
    world seed as well as the generator set and the region.
- **D7. Load order.** Dependencies come before dependents, and packs that do not
  depend on each other keep the order of the setting's file, as far as the next point
  allows. A missing dependency,
  one whose version is too low, and a cycle are reported by name, and the setting
  does not load.
  - Implementer: the next pack is always the first one of the file whose
    dependencies are all loaded. The rule needs to be that exact: with the list
    `addon, other, base`, where `addon` needs `base`, no order keeps every
    independent pair as listed. This gives `other, base, addon`.
- **D8. Conflict report.** For every field of every record: the pack that set the
  final value, and in order the packs it overrode. Implementer: the `id` is the key
  and not a field, so it is not in the report. A pack that sets a field to the value
  it had already is in it.
- **D9. A setting** is a file with an `id` and `packs`, a list of pack directories
  relative to that file. Implementer: an absolute path is an error; `..` is not.
  - The path of the setting's file is the caller's choice and nothing confines it, so it
    can name any file, and therefore the error for one that does not parse as a setting
    gives the reason, the line and the column, and of the file's text only the name of one
    key that a setting does not have (#121); a file that does parse as a setting has its
    `id` and its pack paths quoted in a problem, bounded when shown
    ([ADR 0006](0006-save-format.md), Limits).
  - The setting's file has to be a regular file or a link to one, because opening a FIFO can
    wait for ever (#392). A link is taken here, unlike in a pack (D2), as the caller chose the
    path (`a_setting_file_that_is_a_fifo_is_refused_and_so_is_a_link_to_one` and
    `a_link_to_a_setting_file_loads` in `crates/core/tests/packs.rs`). The check comes before
    the open, so it does not stop a FIFO that takes the file's place in between (read).
- **D10. Numbers.** A float that is not finite is an error. An integer above
  `i64::MAX` is written as a string. No field is one yet.
- **D11. Demo content.** `packs/demo`, `packs/demo-addon` and
  `settings/demo/setting.toml`. The setting has both packs.
- **D12. Severity** medium, for the reasons in #25.
- **D13. A plain name** is one segment of a path ID (ADR 0003, D1):
  `[a-z0-9]+(-[a-z0-9]+)*`, at most 64 bytes (ADR 0003, D12). The ID of an item kind
  is one, and so is any other string of a pack that a generator uses as a name. Such a
  name has no NUL, which `child_seed` refuses, no `/` and no space, and is never empty.
  Implementer: the IDs of packs and settings are plain names too.

## The first record types

The table lists the types of milestone 1: the list of types is `RecordType::ALL`, with the doc
comments in `crates/core/src/record.rs`, and later record Issues do not extend this table.

| Type | ID | Fields (* can be left out) |
| --- | --- | --- |
| `realm` | one segment | `name` |
| `system` | under a realm | `name` |
| `body` | under a system, also for a moon | `name`; `kind`: star, planet or moon; `parent`*: the body it goes round; `radius` in metres; `region_grid`*: an integer from 1 to 4294967295 (a body without it has no regions); `gm`*; `rotation_period`* and `axial_tilt`*, together; `orbit`*: a table with `semi_major_axis`, `eccentricity`, `inclination`, `ascending_node`, `argument_of_periapsis` and `mean_anomaly_at_epoch`, together, and with a `parent` that has a `gm`. What they mean, their units and their ranges are in [ADR 0007](0007-frames-and-celestial-motion.md), D2 and D10 |
| `site` | under a region of a body | `name`; `kind`: settlement, ruin, cave, wild or anomaly; `position` (D6); `leads_to`*: another site of the kind anomaly, which some pack of the setting has. An anomaly needs it, and a site of another kind cannot have it; both are checked after the merge ([ADR 0012](0012-realms-and-anomalies.md)) |
| `building` | under a site | `kind`: house, workshop, store, ruin or shelter; `position` in metres from the site's centre, as in ADR 0003; `footprint`: its size in metres along the two axes of `position`, whose directions are in [ADR 0005](0005-core-api-facts-and-state.md), "What a query gives"; each in the range of a `radius` ([ADR 0007](0007-frames-and-celestial-motion.md), D10) |
| `item` | under a site or a building | `kind`: an item kind; `position` as for a building |
| `market` | under a site | `good`: a plain name, which is compared with nothing in milestone 1; `stock` at the start, `target_stock` and `capacity`; `production_per_tick` and `consumption_per_tick`; `base_price`, `min_price` and `max_price`. All but `good` are integers from 0 to 4294967295, prices in the smallest unit of money. `stock` is not above `capacity`, and `min_price` not above `max_price`. What they mean is in [ADR 0010](0010-macro-tick-and-market.md) |
| `narrator_prompt` | `market-news`, the one use of the narrator so far | `system` and `request`: any text; `fallback_more`, `fallback_less` and `fallback_same`: a text that a shift can have ([ADR 0011](0011-narrator-interface.md), D3, rule 4) with the longest good and percentage filled in. What each is for, and what can stand in braces in them, is in [ADR 0011](0011-narrator-interface.md), D7 |
| `player` | under a realm | `body`: a body with a `region_grid`; `position`: three floats, not all zero, in metres from the centre of the body, which turn with it. Where the player is when a game starts: [ADR 0005](0005-core-api-facts-and-state.md), D6. `money`*: an integer from 0 to 4294967295, what the player has when a game starts, in the smallest unit of money ([ADR 0021](0021-transport-network-and-fast-travel.md), D26) |
| `item_kind` | a plain name | `name` |
| `generator_params` | a generator's name | `params`*: a table with fields of the generator's parameters. For `galaxy`: `cell_size`. For `line`: `seats` and `fare`. For `port`: `ports`. For `region`: `settlement`, `ruin`, `cave` and `wild`. For `resident`: `residents`. For `site`: `building_chance`, `container_chance` and `item_chance`. For `species`: `species`. For `system`: `planet_chance` and `moon_chance`. For `terrain`: `amplitude`, `wavelength` and `octaves`. `fare`, `octaves`, `ports`, `residents`, `seats` and `species` are integers, the others floats. What is left out keeps the generator's default. The defaults of `region`, `resident`, `site` and `terrain` are in [ADR 0003](0003-path-ids-generators-and-world-scale.md), First values, and what their parameters mean is in `crates/core/src/generators.rs`. The default of `galaxy` is in [ADR 0019](0019-generated-systems.md), D4, those of `system` in D9 there, that of `species` in [ADR 0022](0022-life-wildlife-and-combat.md), W4, and those of `port` and `line` in [ADR 0021](0021-transport-network-and-fast-travel.md), D20 and D22. What the parameters of these five mean is in the file of the generator's name in `crates/core/src/generators/` |

**A `name` has at most 64 characters, and none that rule 4 of D3 in
[ADR 0011](0011-narrator-interface.md) refuses; it can be empty** (#250, D1). A pack can come from
anyone, and a bound in the loader holds for every reader of a setting: the client, the editors and
later ones. 64 is the length of a segment of an ID, and a low start refuses no pack later (D2).
`Kind::Name` in `crates/core/src/record.rs` is the check, and
`a_name_that_is_too_long_or_has_a_refused_character_is_reported` in `crates/core/tests/packs.rs` its
test.

"Under" means directly under it, and some pack of the setting must have that record; a
region has no record, so for a site it is the body. This is checked after the merge, and
so are the fields that name another record, such as `parent` and `leads_to`: see
`Setting::incomplete` in `crates/core/src/setting.rs`.

## What the implementer added

- **Every `item_kind` record that protects against nothing and has no `damage` is a kind that
  generated sites can have.** A list in the parameters of `site` would be replaced whole (D5), so of
  two mods that each add a kind only the last would work. An item kind that is only for authored
  items is therefore possible only as one that protects or as a weapon
  ([ADR 0022](0022-life-wildlife-and-combat.md), E7 and C2).
- **The loader runs the standard generators with the setting's parameters,** terrain for
  each body with regions, and reports what they refuse. A generator refuses parameters
  outside its range (ADR 0003), but without this only when it runs, in the middle of a
  game, and without the name of a pack. The limits stay in the generators; the loader has
  no copy of them. They are the limits of the standard generators, also in a game that
  uses another one with the same name.
- **The report is not promised to be complete.** A mistake can hide others, found at the
  same step of loading or a later one, so an author may find more after a fix. A report
  has at most 100 problems, and does not say when it left some out: each one repeats the
  names of its place, and a pack can make those long. 100 is more than an author fixes at
  a time. A table that does not belong is one problem, not one for each value in it.
- **What a person reads of a problem has the characters that rule 4 of D3 in
  [ADR 0011](0011-narrator-interface.md) refuses escaped** (#253), control characters among
  them, and the lines after the first of a problem are indented. A pack can come from anyone,
  so it is not to start a line of the report with a newline of its own, send a terminal an
  escape sequence, or turn or hide a line with a character of that rule. U+200C and U+200D are
  not in the rule, so they are not escaped, and the rule does not promise that nothing in a
  text is unseen. The test is `an_error_escapes_what_can_turn_break_or_hide_its_line` in
  `crates/core/tests/packs.rs`. The fields of a `Problem` can hold any character, so a program
  that shows them escapes them itself.
- **A setting has at most one player (#26).** A second `player` record is a problem, also
  when another pack has it. To move the start, a pack sets the fields of the record that
  is there. A setting without a player loads, so that a mod can be checked without the
  pack that has the player, but no game can start in it.
- **`Pack::write` gives the text of a pack's files** and touches no disk. It drops
  comments. An editor that changes a file of an author uses `toml_edit` (D1), and checks
  the new text with `Setting::load_with_text` before it writes it: see the next section.

## What the editors use (#76, 2026-12-22)

Pack editing (#37) needs three things that the loader knew and did not give. The research
team made D1 to D8 of #76 on 2026-12-22 under AGENTS.md rule 12, and D9 to D11 on
2026-12-23. The last three are the points marked "implementer" under D4, which it accepted
as they were built. The D-numbers in this section are those of #76, unless it says
otherwise.

- **D1. They are in the core,** in an Issue of their own, and #37 changes no file of the
  core. #37 is reviewed for writing files from a web form; the loader is reviewed here,
  with tests through its public API.
- **D2. The fields of a record: `RecordType::field_paths`.** It takes the record's ID and
  gives the path of each field in the order that `record.rs` declares them, such as
  `params.octaves`. The ID decides the fields of a `generator_params` record, and an
  unknown generator has none. The kind of value and whether a field is required stay
  private: what is typed into a form is TOML text, which the loader judges. If a value is
  not of its field's kind, the problem is on that field, and the message says what a field
  of that kind takes.
  - A generator can refuse a value that is of its field's kind, and a public kind would
    not help: that of `params.octaves` takes any integer from 0 to 4294967295, far more
    than the terrain does. The problem is then on `params` as a whole and not on a field
    in it. The one exception: if the terrain is refused and no pack has a
    `generator_params` record for `terrain`, the problem is on the body's `radius`.
  - The message is the generator's. Those of `region`, `site` and `resident` state the
    rule that is broken. One about chances lists all the chances of the generator, but
    not the names of their fields. That of the terrain gives all its parameters and the
    body's radius, but not which of them is wrong, nor a rule or a limit. Its limits are
    in [ADR 0003](0003-path-ids-generators-and-world-scale.md), Ranges of the terrain
    parameters.
- **D3. The check: `Setting::load_with_text`.** It takes the setting's file, a pack's ID,
  the path of a record file in that pack as `PackRecord::file` has it, and a text. It
  gives what `Setting::load` would give if that file had that text, a `Setting` or the
  `Problems`, and writes nothing. It is the same code as `load`, and a property test
  compares the two. Rejected:
  - a public `Setting` from a list of packs: the editors would have to read the pack's
    other files by the rules of D2 of this ADR themselves, or put records into a parsed
    pack;
  - a copy of the setting in a temporary directory: the path of a pack can hold `..`, so
    the copy needs the list in the setting's file, which the editors would have to parse;
  - write, load, and put the old text back if it fails: a refused save must write nothing,
    and a crash in between leaves a pack that does not load.
- **D4. One file, and one that exists.** The pack must be in the setting, and the file must
  be one of the record files that the loader finds in it. Anything else, `pack.toml`
  included, is a problem that names the pack and the file that were asked for. The name is
  compared with the names that the loader found and never joined to a path. New files,
  manifests and changes to two files at once are not possible, because milestone 1 has no
  use for them.
  - Implementer, D9: this problem is the first of the report, before those that the setting
    has anyway, so that a full report has it too. A pack whose manifest cannot be read has
    no ID, so it is not found, and the report has the manifest's problem as well. The
    exception: if the setting's own file cannot be read or parsed, no pack is known, and the
    report is that of `Setting::load` alone.
  - Implementer, D10: the file must still be a regular file that opens, as for a load. What
    is in it is not read, so a file that is not UTF-8 or too long can be replaced.
  - Implementer, D11: a setting in which two entries give the pack's ID does not load. The
    text then stands for the file in both, so that a pack that is listed twice is checked as
    it would be loaded. If the entries are two different directories that both have the
    file, the text is in both, which no single write does. The setting does not load then
    either.
- **D5. The limits hold.** The text counts towards the 1 MiB of its pack in place of what is
  in the file, and it is parsed on the large stack (D2 of this ADR).
- **D6. The directory of a pack: `Setting::directory`.** It takes a pack's ID and gives the
  directory that the pack was read from: the parent of the setting's file joined with the
  entry of `packs`. It is not canonicalized: who writes there does that first (#37). It is
  in `Setting` and not in `Pack`, because a `Pack` is what its text says, and
  `Pack::parse` knows no directory. It is no game truth (AGENTS.md rule 2): no save needs
  it.
  - So `==` compares these directories too, as paths. Two settings whose packs were read
    from directories that were formed differently, such as with another `..` or from an
    absolute path, are not equal, even when these are the same files. Only a `/` too many,
    or a `.` that is not at the start, makes no difference.
  - The path of the setting's file is not kept. So two setting files with the same `id`
    and `packs` in one directory are equal, if both are loaded by the same path to that
    directory.
- **D7. The core writes no file.** The editors do.

## Considered options

- **JSON (rejected).** No comments, and the last of two duplicate keys silently wins.
- **RON (rejected).** No tools for it in a browser.
- **A `serde` struct for each record type (rejected by the implementer).** Every field
  would be optional, because a pack sets only some, and the merge works on paths
  anyway. An error of `toml` has the field only in its text. A table of fields
  gives each wrong field its own problem, up to the limit of a report. The manifest and
  the setting's file, which do not merge, are structs.

## Consequences

- A mistake that `toml` itself finds has a file, a line and a column, but no record
  and no field: a syntax error, a duplicate key, and an integer above `i64::MAX`.
- Where the problem is put when a generator refuses its parameters is in What the editors
  use, D2. If it is on `params`, it is at the last pack that has the record. That may not
  be the pack that set the wrong value. The message has the values.
- A body that is too small for its terrain is refused in the same way. If the problem is
  on `params`, it does not have the name of the body.
- `record.rs` is where a field or a type is declared, and often not the only place to
  change. A generator's parameter must also be copied in `generator_params` in
  `setting.rs`: without that a pack that sets it loads, and the value is dropped without
  a word. A field that names another record is checked only if `Setting::incomplete` does
  it, and what a new type is under is decided there too.
- The loader refuses a `parent` that is the body itself, that is in another system, that
  closes a cycle, or that is too many steps from a body without one
  ([ADR 0007](0007-frames-and-celestial-motion.md), D10). It does not refuse a system with
  several bodies without a `parent`, or a `parent` without an `orbit`: there a query of
  where a body is can fail.
