# Generated systems: the places of the galaxy and their bodies

`VISION.md` has a galaxy of star systems in each realm. A jump needs somewhere to go and a
distance to cover, so a realm can hold generated systems, each with a place. A system holds
bodies, and what works on an authored body has to work on a generated one.

The research team made decisions D1 to D6 (#276), D8 to D15 (#282), D16 (#290), D18 to
D20 (#297) and D21 (#298) under AGENTS.md rule 12. The points marked "implementer" were left open there and settled while building them.

## Decisions

- **D1. Two generators:** `galaxy` for where a system is, and `system` for what is in it. So a
  change to planets gives the map no new version.
- **D2. A flat lattice.** A `realm` record with `system_grid` has that many cells along each
  side, and every cell holds one system. A realm without it has no generated systems, so a
  setting from before keeps its world. The field is in `crates/core/src/record.rs`, and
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
    D3), so the game gives the same one (D17).
- **D4. A place** is in metres in a frame of the realm, and a distance is a straight line. A
  system is in the middle of its cell, as a site is in its region, with a small height; the
  numbers are in `galaxy.rs`, and
  `a_system_is_in_the_middle_of_its_cell_and_near_the_plane` there holds them. The size of a
  cell is the parameter `cell_size`, first 5e16 m.
  - Implementer: `cell_size` is at most `MOST_CELL`, 1e18 m, twenty times the first value. So
    every generated place is a finite number.
  - Implementer: a `position` that a pack gives a `system` is any three finite floats, as the
    position of the player is, but at a slot, see D18.
- **D5. Neighbours.** Two systems in cells that share a side or a corner are never farther
  apart than 2.28 times `cell_size`: with the first value, about 12 light years. The test is
  `systems_in_neighbouring_cells_are_never_far_apart` in `galaxy.rs`.
  - Implementer: the number is arithmetic on D4, the root of 1.6^2 + 1.6^2 + 0.2^2, which is
    2.2716, rounded up to leave room for the rounding of `f64`.
- **D6. Names and the map.** A system's name is a catalogue designation worked out from its ID:
  it is not generated and is in no hash. A `system` record without a `position` is not on the
  map, but at a slot, see D18.
  - Implementer (#297): the designation is the realm's segment in capitals and the indices of the
    cell, and a body adds its slot: `RIM 0-1 planet-1`. `Body::name` has it, and for a body of a
    pack the name of its record. The test is
    `the_bodies_of_a_system_have_a_name_a_kind_and_whether_they_have_regions` in
    `crates/core/tests/galaxy.rs`.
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
  `a_preview_of_a_system_has_at_most_41_bodies` in `crates/editors/tests/http.rs`.
  - Implementer (#290): the parent is a path ID in the layer `gen`, as for the other
    generators ([ADR 0014](0014-editors-front-end-and-browser-test.md), "The parent is in the
    layer in which the game has it"), because an authored system never gets generated bodies.
    The form does not look the system up, and the page says so. When that was settled, the demo
    had no `system_grid`, so a lookup would have refused every ID there. The test is
    `the_parent_of_a_system_is_in_the_layer_gen` in `tests/http.rs`.
  - Implementer (#290): the form starts at `gen:/<realm>/s0-0` of the first realm with a
    `system_grid`, or else of the first realm (the test above, and
    `a_preview_of_the_system_shows_its_bodies` there).
  - Implementer (#290): a generated body can be the parent of `terrain` and `region`, and a
    site on one that of `site` and `resident`
    (`the_preview_takes_a_generated_body_as_the_parent` there). Its size is that of the seed
    in the form.
  - Implementer (#379): so can a generated body be the parent of `species`, which takes its
    environment from the seed in the form too (the same test).
  - Implementer (#289): so can a generated body be the parent of `port` (the same test).
  - Ruled by the manager (#441), in place of the ruling of #298 that the preview stays: with a
    generated body as the parent, the form of `region` starts with the chances of D21, which it
    asks the core for (`Setting::region_chances_in_game`), so that its first picture is what the
    player finds there. The test is
    `a_preview_of_a_region_of_a_generated_body_has_the_sites_of_the_game` in
    `crates/editors/tests/http.rs`.
  - Ruled by the manager (#441): the browser sends every field, so the form also sends, hidden, the
    chances that it would fill in by itself, and a chance counts as typed only if its text differs
    from the hidden one. Rejected: taking every sent chance as typed, by which the setting's
    chances, filled in on the body of a pack that the form opens on, would stay when only the parent
    is changed; and a script in the page ([ADR 0014](0014-editors-front-end-and-browser-test.md),
    D1). Known limit: a chance written exactly as the form would fill it in counts as not typed,
    also one that was typed. The tests are
    `the_sent_form_shows_the_sites_of_the_game_when_only_the_seed_and_the_parent_are_changed` and
    `a_typed_chance_wins_on_a_generated_body_and_stays_when_the_form_is_sent_again` there.

A save from before one of these generators gets a line in its load report and needs no
migration ([ADR 0006](0006-save-format.md), W1; `added_generators` in
`crates/core/tests/saves.rs`).

## Generated systems in the game

`crates/core/tests/core_api.rs` has the tests that are named here without a file.

- **D16. Generated systems and bodies never become records** (#290, decided by the research
  team). The resolver of bodies computes them when it is asked.
  - Implementer: each view of the world that the core builds keeps the system that it made
    last, for as long as the view is there
    (`a_view_of_the_world_makes_a_generated_system_once_and_keeps_it_for_no_other`, and
    `one_view_gives_the_bodies_of_two_generated_systems_in_any_order` in
    `crates/core/src/system.rs`). One call can build more than one view, and then makes a
    system more than once (run).
  - **An authored system is whole:** only its authored bodies exist. It replaces the generated
    system at its path, and at another path it is beside the generated ones
    (`crates/core/tests/acceptance/b3_authored_and_generated.rs`). A pack cannot author one body
    or site inside a generated system, because the loader asks for a record above it
    ([ADR 0004](0004-content-pack-format.md), "Under").
  - A position names its body by path ID, so a player or an item on a `gen:` body fits save
    format 1. A body that a new version of `system` no longer makes is as one that a pack no
    longer has ([ADR 0006](0006-save-format.md), W1 and W6;
    `a_save_on_a_generated_body_that_is_gone_loads_with_a_report`).
  - Implementer: an error of a generator is not a body that is gone. Where they run the
    generator that fails, `Core::load`, `Teleport`, `Land`, `Core::ground`, `system_position`,
    `entity`, `species`, `biome`, `trip`, and `contents` of a region or a site give its error.
    `Core::body`, `system`, `environment` and `region` have no error to give: there they give
    what they give for a body that is not there (all run;
    `a_failing_system_generator_is_an_error_and_no_missing_body` holds the load, the teleport,
    the ground, `system_position`, `system`, `species`, `biome` and a trip to a site there, and
    `a_trip_from_a_generated_body_to_a_site_of_a_pack_has_no_way` a trip from there).
  - `Core::species`, `Core::biome` and `Core::trip` answer for a generated body too (#379;
    `a_generated_body_has_species_and_a_biome_on_land`,
    `a_trip_between_two_sites_of_a_generated_body_is_a_walk` and
    `a_generated_body_is_there_only_in_a_system_that_the_realm_has`).
  - The Godot binding reads the shape of the player's body, the ground and the sky through this
    resolver (#302; `_answer_on_a_generated_body` in `godot/tests/session_ship_binding.gd`). Its
    list of places has none of a generated body.
- **D17. The place of one system** (implementer): `Core::system_position` gives that of a
  generated system, from `galaxy` with the realm's `auth:` record as the parent (D3;
  `a_generated_system_is_where_the_galaxy_generator_puts_it_under_its_realm`). It gives none
  for a system of a pack. `Core::systems_near` (D19) gives the places of those in reach.

## The map

The research team decided this for #297. The tests that are named here without a file are in
`crates/core/tests/galaxy.rs`.

- **D18. An authored system at a slot stays in its cell.** Without a `position` it has the
  generated place of its cell. A `position` that the generator could not give to that cell is
  refused at load. So every cell has a system on the map, and the bound of D5 holds whoever made
  the two systems. The tests are
  `an_authored_system_at_a_slot_without_a_position_has_the_place_of_its_cell`,
  `a_position_that_the_cell_of_a_system_cannot_have_is_refused_at_load` in
  `crates/core/tests/packs.rs` and `a_cell_can_have_every_place_that_the_generator_gives_it` in
  `crates/core/src/generators/galaxy.rs`. The bound is on places: an authored system without a
  body is on the map, and nobody can jump to it. Rejected: refusing a missing position; accepting
  a cell without a system; ignoring a position that is far off.
  - The loader holds the first jump of the starting ship against D5 and against these places
    ([ADR 0020](0020-ships-flight-and-the-drive.md), D40).
  - Implementer: the loader looks at these positions only when it has found nothing else that
    cannot be used, so that the size of a cell is one that `galaxy` takes (the same test in
    `packs.rs`).
- **D19. The systems in reach.** `Core::systems_near(range)` gives the systems of the player's
  realm within that range of the player's system, the generated ones and those of packs that are
  on the map, each with its ID, name, place and distance. A range and a distance are in light
  years, and a place is in metres (D4)
  (`systems_near_gives_the_systems_whose_place_is_within_the_range`). It reads a bounded number of
  cells, `MOST_CELLS` in `crates/core/src/galaxy_map.rs`, and refuses a range that needs more,
  because an answer that leaves systems out looks like a right one
  (`a_range_that_needs_too_many_cells_is_refused`). Where the player's own system is not on the
  map it says so and gives no list
  (`a_player_whose_system_is_not_on_the_map_gets_that_reason_and_no_list`). It writes nothing
  (`asking_for_the_systems_in_reach_writes_no_fact_and_does_not_grow_the_save`).
  - Implementer: a range that is negative or NaN gives an empty list, as such a radius of
    `nearby` does. The cells that it reads are those of a square around the player's system,
    which relies on a generated system being inside its cell.
- **D20. The demo keeps its home system.** Its first realm gets a `system_grid` and Dassery a
  `position` in the lattice, in `packs/demo/records/places.toml`, and no parameter of `galaxy`
  is set. The second realm gets no galaxy, and no `body` record is added
  (`the_home_system_of_the_demo_is_in_reach_at_the_place_of_its_record`,
  `the_second_realm_of_the_demo_has_no_generated_systems`).

## How settled a generated body is

The tests that are named here without a file are in `crates/core/tests/core_api.rs`.

- **D21. A generated body is settled by its environment** (#298). For it the core gives the
  generator `region` other chances than the setting's: settlements are rarer the more the
  environment harms, and where nobody could live there are none. A body of a pack keeps the
  setting's chances, whatever its environment
  (`the_harshest_generated_body_has_no_settlement_and_a_harmless_one_the_settings_share`,
  `a_body_of_a_pack_keeps_the_settings_chances_however_it_harms`). The chances are an input of
  `region`, so it keeps version 1.
  - Implementer: the measure is the harm of
    [ADR 0022](0022-life-wildlife-and-combat.md), E1, the health that an hour takes from somebody
    whom nothing protects: it is there already, and it is whole numbers. The function is `settled`
    in `crates/core/src/system.rs` (its test there is
    `settlements_lose_a_500th_of_their_chance_for_each_point_of_harm_and_ruins_take_it`, and
    `every_generated_body_has_the_sites_that_its_environment_gives` holds the core to it). The number that it takes as
    unlivable is held from below too: the recorded games and the sample save on a generated planet
    (`determinism`, `saves`, both the setting of `saves/v1-generated` at seed 7) have a settlement
    on one that is hot and toxic.
  - Ruled by the manager: what settlements lose goes to ruins, and caves and wilds are not scaled
    down. `region` picks the kind of a site by a running total, settlements first and ruins second,
    so every site keeps its ID and place, and only some settlements turn into ruins
    (`every_generated_body_has_the_sites_that_its_environment_gives`).
  - A site is asked for by its region and by its ID, and both take the chances from one place
    (`a_site_of_a_harsh_generated_body_is_the_same_by_its_id_as_in_its_region` in
    `crates/core/src/lookup.rs`).
  - So a later change of the harm values of E1 can also change which generated places are
    settlements.
  - Rejected: no settlement without air. No generated moon has any (D13), and generated moons
    have ports (`a_generated_body_has_ports` in `crates/core/tests/transport.rs`).

## What the acceptance tests of B3, B4 and B5 of milestone 2 rely on

A change that breaks one of these means a change to such a test, which needs the owner's
decision (AGENTS.md, rule 10):

- `b3_authored_and_generated` and `b4_persistence_across_systems` use the files of the packs in
  `crates/core/tests/fixtures/saves/v1`, `v1-ship` and `v1-generated`: the realm `auth:/rim`
  with a `system_grid` of 16, the player, and the lamp
  `auth:/rim/lode/pebble/r0-3-3/site-1/lamp`. B3 expects the system `auth:/rim/lode` to have
  `pebble` and `pebble-2` alone, with radius 1500, `region_grid` 5, `gm` 2.25e6 and 4.5e6, and
  no parent, rotation, orbit or environment.
- `Core::system`, `body`, `system_position`, `environment`, `nearby`, `entity`, `contents` and
  `sky` answer for generated systems, and `Teleport` to a body that is not there gives
  `NoSuchBody`. `Body` has the fields `parent`, `radius`, `region_grid`, `gm`, `rotation` and
  `orbit`, and a planet's `parent` is the slot `star` (D9). What the player took has the
  player as its `Entity::parent`.
- At seed 7, B3 expects more than one body in `s3-4`, something within 3 km of the point
  [radius, 0, 0] on `pebble`, the lamp among it, and something of its own within 3 km of that
  point on the first body with regions of more than ten generated systems.
- B4 names no generated system. It goes through the cells `s0-0` to `s15-15`, those of the grid
  of 16. At seed 7 it expects a generated planet, of any system of the realm, with a building
  that has an item directly in it near the equator of its first face.
  Taking the systems in the order of their cells, it expects 100 with a body that has regions,
  and more than 100 entities in all near one point of the first such body of each. It visits them
  from the last to the first and expects the save after a hundred visits to be that after the
  last ten of them.
- B4 waits 30 days on `pebble`, which has no environment, and expects the wait not to be cut and
  the game to go on after it.
- An authored system at a slot replaces the generated one, without a `position`.
- `b5_old_saves` loads `golden/saves/v1.jsonl`, `v1-market.jsonl` and `v1-narrator.jsonl`, each
  in the fixture setting of its name, takes `Difference::Generator` with no `saved` as the only
  difference, and expects the game to write each line after the header as it was.

Implementer: "does not grow the save" in B4 is read as this: the save after visits to a
hundred systems is the save after the visits to the last ten of them. The comparison is not
with one visit, because a player who enters or leaves a harm writes a fact
([ADR 0022](0022-life-wildlife-and-combat.md), E3). So growth that stops within ten visits passes B4. Today the save is also that
after one visit, which
`a_hundred_visits_to_generated_systems_leave_the_save_that_one_leaves` in
`crates/core/tests/saves.rs` holds.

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
- How the sizes, the gravity and the environments of D11 and D13 feel: no client shows a
  generated body yet.
- Terrain on the smallest generated moons: it is not looked at.
- How settled the generated bodies of D21 feel in play.
- What `system` costs in a frame of the client. In the core a system of 17 bodies took about
  6 us to make, and a sky query on one of its bodies about 31 us, on one core of the
  development host in a release build (run, #290).
