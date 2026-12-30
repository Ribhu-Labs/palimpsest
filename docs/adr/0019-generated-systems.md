# Generated systems: the places of the galaxy and their bodies

`VISION.md` has a galaxy of star systems in each realm. A jump needs somewhere to go and a
distance to cover, so a realm can hold generated systems, each with a place. A system holds
bodies, and what works on an authored body has to work on a generated one.

The research team made decisions D1 to D6 (#276) and D8 to D15 (#282) under AGENTS.md rule
12. The points marked "implementer" were left open there and settled while building them.

## Decisions

- **D1. Two generators:** `galaxy` for where a system is, and `system` for what is in it. So a
  change to planets gives the map no new version.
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

## The bodies of a system

The generator is `crates/core/src/generators/system.rs`, and the tests named here without a
file are there. `system.rs` directly under `crates/core/src/` is another thing: the resolver of
bodies ([ADR 0005](0005-core-api-facts-and-state.md), D12).

- **D8. Version 1 makes a star, planets and moons.** No stations and no asteroid fields:
  `VISION.md` lists both as bodies and its line for milestone 2 names neither. They come with
  the economy of milestone 3, as a version 2 with new golden lines.
- **D9. Slots.** `star`, `planet-<k>` for up to 8 planets and `planet-<k>-moon-<m>`, all
  directly under their system, as the loader has it for authored moons (`wrong_parent` in
  `crates/core/src/setting.rs`). A planet goes round the star, a moon round its planet
  (`every_body_is_in_its_slot_directly_under_the_system`). Each slot draws from its own child
  seed (the same test), so no slot changes its siblings
  (`a_slot_does_not_depend_on_its_siblings`). It does depend on what it goes round, and a moon
  on the star too (`generate`).
  - Implementer: the numbers start at 1, and a planet has at most 4 moons.
  - Implementer: a slot is filled by a chance, not by a count, so that any slot can be empty.
    The parameters are `planet_chance` and `moon_chance`, first 0.6 and 0.5
    (`a_chance_is_that_of_each_slot`, and `packs_set_the_chances_of_the_system_generator` in
    `crates/core/tests/packs.rs`).
- **D10. One star, at the origin of the system**
  (`every_body_is_in_its_slot_directly_under_the_system`). Its mass gives its `gm`, radius and
  luminosity.
  - Implementer: a mass of 0.5 to 1.5 Suns, a radius of mass^0.75 solar radii and a
    luminosity of mass^3.5 solar ones (`a_star_has_the_size_gravity_and_heat_of_its_mass`).
- **D11. Size and gravity.** `gm` follows from radius and density, which bounds gravity, and
  `region_grid` from the radius, for regions of about 3 km
  (`a_region_is_about_three_kilometres_across`). The star has no regions.
  - Implementer: the first ranges (`size_and_gravity_are_in_their_ranges`). Every planet and
    moon has ground: there is no gas giant (`a_region_is_about_three_kilometres_across`).

    | | Radius | Density, kg/m^3 | Gravity at the radius, m/s^2 (arithmetic) |
    | --- | --- | --- | --- |
    | planet | 2,500 to 8,000 km | 3,500 to 6,000 | 2.4 to 13.4 |
    | moon | 200 to 2,000 km | 1,500 to 4,000 | 0.08 to 2.2 |

- **D12. Orbits do not cross, and a moon is well inside its planet's Hill radius and outside
  its shell,** the ten radii in which a ship is flown by hand
  ([ADR 0020](0020-ships-flight-and-the-drive.md), D7). Planet orbits are spaced by a fixed
  ratio, with bounded jitter and eccentricity
  (`planet_orbits_are_spaced_by_a_fixed_ratio_and_none_cross`,
  `a_moon_is_outside_ten_radii_of_its_planet_and_well_inside_its_hill_radius`).
  - Implementer: the first values. A semi-major axis is that of its slot, 5 % more or less.

    | | Slot 1 | Each next slot | Eccentricity | Inclination, rad |
    | --- | --- | --- | --- | --- |
    | planet | 0.3 AU | 1.7 times as far | up to 0.08 | up to 0.05 |
    | moon | 15 radii of its planet | 1.7 times as far | up to 0.05 | up to 0.1 |

  - Implementer: "well inside" is that a moon at its farthest is at most a third of the Hill
    radius from its planet, the Hill radius taken where the planet is nearest to the star. A
    moon slot whose orbit is wider stays empty, so an inner planet can have fewer moons
    (`a_planet_has_every_moon_that_fits_and_an_inner_one_has_fewer`).
  - Implementer: a turn takes 1e6 to 3e6 s for a star, 4e4 to 2e5 s for a planet and 1e5 to
    6e5 s for a moon, with an axial tilt of up to 0.2, 0.5 and 0.1 rad
    (`a_body_turns_and_goes_round_within_its_ranges`).
- **D13. Every body has an environment** of the type of
  [ADR 0022](0022-life-wildlife-and-combat.md), D4. Temperature and radiation follow from the
  star and the orbit (`heat_and_radiation_follow_the_star_and_the_orbit`); a moon is taken to
  be as far from the star as its planet.
  - Implementer: temperature is that of a body without greenhouse or albedo, 278.6 K at 1 AU
    from a star as bright as the Sun. The dose without air is 6e-5 Sv/h there, and air thins
    it: 1,000 Pa halve it. A star has 5,772 K times the root of its mass, and the dose of the
    same rule at its own surface (`a_star_has_the_size_gravity_and_heat_of_its_mass`).
  - Implementer: only a planet can have air. 3 in 10 have none, and the rest a pressure up to
    2e5 Pa, oxygen up to 0.3 and toxicity up to 1 (`only_a_planet_can_have_air`).
- **D14. The loader tries `terrain` at the smallest and the largest radius** that `system` can
  give, if a realm has `system_grid`, so that a pack's amplitude or wavelength cannot fail in
  the middle of a game. The test is
  `a_terrain_that_cannot_stand_on_a_generated_body_is_refused_at_load` in
  `crates/core/tests/packs.rs`.
- **D15. The preview computes one system** (implementer), which the slots bound:
  `a_preview_of_a_system_has_at_most_41_bodies` in `crates/editors/tests/http.rs`. Its form
  takes any path ID as the system and does not look it up (`"system"` in
  `crates/editors/src/preview.rs`).

A save from before one of these generators gets a line in its load report and needs no
migration ([ADR 0006](0006-save-format.md), W1; `added_generators` in
`crates/core/tests/saves.rs`).

## What the acceptance test of B2 relies on

`crates/core/tests/acceptance/b2_sound_systems.rs` relies on this. A change that breaks one of
these means a change to that test, which needs the owner's decision (AGENTS.md, rule 10):

- `GeneratorSet::generate` with `Params::System { params: SystemParams::default() }` gives
  `Content::System`, a list of `SystemBody`, whose public fields it reads, and `BodyKind`.
- The default chances give its 1,000 systems more than 1,000 planets and more than 500 moons.
- The shell of a planet is ten of its radii.
- `Setting::load_with_text` takes a `body` record in the layer `auth` that is directly under
  its system, with the values of a `SystemBody` in the fields of
  `crates/core/src/record.rs`, beside a `realm` and a `system` record that have a `name`.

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
- **A number of planets and moons as the parameters (rejected by the implementer).** Then the
  last slots alone could be empty.

## Not verified

- How the distances feel: nothing flies them yet.
- How the sizes, the gravity and the environments of D11 and D13 feel: nothing lands on a
  generated body yet.
- Terrain on the smallest generated moons: it is not looked at.
- What running `system` costs in a frame. The Issue that puts systems into the world measures
  it.
