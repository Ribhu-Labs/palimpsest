# Generated systems: the places of the galaxy

`VISION.md` has a galaxy of star systems in each realm. A jump needs somewhere to go and a
distance to cover, so a realm can hold generated systems, each with a place.

The research team made decisions D1 to D6 under AGENTS.md rule 12 (#276). The points marked
"implementer" were left open there and settled while building it.

## Decisions

- **D1. Two generators:** `galaxy` for where a system is, and `system`, which a later Issue
  adds, for what is in it. So a change to planets gives the map no new version.
- **D2. A flat lattice.** A `realm` record with `system_grid` has that many cells along each
  side, and every cell holds one system. A realm without it has no generated systems, so the
  fixtures and sample saves keep their world. The field is in `crates/core/src/record.rs`, and
  its test is `every_field_takes_its_values_and_refuses_others` in
  `crates/core/tests/packs.rs`.
- **D3. A slot is `s<i>-<j>`**, with unsigned indices, because a segment of a path ID holds no
  minus sign. Nothing is listed: a cell is computed when asked for, and what it gives depends
  on no other (the test `the_system_of_a_cell_depends_on_no_other_cell` in
  `crates/core/src/generators/galaxy.rs`).
  - Implementer: the parent is the realm and the cell is a parameter (`Params::Galaxy` in
    `crates/core/src/generators.rs`), because what a generator makes has the ID of its parent
    plus a slot. The preview gives it the ID of the realm as its record has it, in the layer
    `auth`. The seed comes from the whole ID ([ADR 0003](0003-path-ids-generators-and-world-scale.md),
    D3), so what brings systems into the world has to give the same one.
- **D4. A place** is in metres in a frame of the realm, and a distance is a straight line. A
  system is in the middle of its cell, as a site is in its region, with a small height; the
  numbers are in `galaxy.rs`, and
  `a_system_is_in_the_middle_of_its_cell_and_near_the_plane` there holds them. The size of a
  cell is the parameter `cell_size`, first 5e16 m.
  - Implementer: `cell_size` is at most `MOST_CELL`, 1e18 m, twenty times the first value. So
    every generated place is a finite number.
  - Implementer: a `position` that a pack gives a `system` is any three finite floats, as the
    position of the player is.
- **D5. Neighbours.** Two systems in cells that share a side or a corner are never farther
  apart than 2.28 times `cell_size`: with the first value, about 12 light years. The test is
  `systems_in_neighbouring_cells_are_never_far_apart` in `galaxy.rs`.
  - Implementer: the number is arithmetic on D4, the root of 1.6^2 + 1.6^2 + 0.2^2, which is
    2.2716, rounded up to leave room for the rounding of `f64`.
- **D6. Names and the map.** A system's name is a catalogue designation worked out from its ID:
  it is not generated and is in no hash. A `system` record without a `position` is not on the
  map. No code reads the `position` of a system or makes a designation yet, and no generated
  system is in the world.
- **D7. The preview computes one cell** (implementer), so what one request computes does not
  grow with `system_grid` or with anything typed. A preview is a GET that any web page can
  trigger ([ADR 0014](0014-editors-front-end-and-browser-test.md), D3). The test is
  `a_preview_of_the_galaxy_shows_the_system_of_one_cell` in `crates/editors/tests/http.rs`.

A save from before this generator gets a line in its load report and needs no migration
([ADR 0006](0006-save-format.md), W1).

## Considered options

- **A count of systems with free places (rejected).** It leaves isolated systems, and finding
  neighbours scans them all.
- **A chance per cell (rejected).** It can strand the player.
- **A lattice in three dimensions (rejected).**
- **Systems made into records at load (rejected).** The loader and the lookup scan all records.
- **Generated syllable names (rejected).** [ADR 0003](0003-path-ids-generators-and-world-scale.md)
  left names out, because of rule 13.
- **A preview of a block of cells (rejected by the implementer).** It needs a bound of its own,
  and one cell is what the generator makes.

## Not verified

- How the distances feel: nothing flies them yet.
