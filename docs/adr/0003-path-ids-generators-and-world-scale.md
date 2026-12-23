# Path IDs, the first four generators, and the scale of the world

Facts and saves refer to entities by ID for ever, and the untouched world is
never saved (`VISION.md`, State model). So an ID must not depend on the order
in which things were made, and a generator must give the same output for the
same seed until its version changes. We make every ID from slots, give every
slot its own random stream, build the world at true scale, and pin each
generator's output with stored hashes.

The research team made decisions D1 to D11 on 2026-12-22 under AGENTS.md rule 12
(#24), and the two in Consequences marked #48 the same day. The points marked
"implementer" were left open in #24 and settled while building it. "Run" and
"read" mean what they mean in
[ADR 0002](0002-rust-workspace-determinism-and-ci-installs.md).

## Decisions

- **D1. Path ID text.** `<layer>:/<segment>(/<segment>)*`. A segment matches
  `[a-z0-9]+(-[a-z0-9]+)*`, and the first one is the realm. The layer is `gen`
  (made by a generator) or `auth` (made by a content pack). It names what made
  the entity, so the ID stays the same after promotion and after a move. IDs
  are ordered as their text is.
- **D2. Rule 5 as a type.** `PathId` has private fields and one constructor,
  which takes a layer and a slot path. `child(slot)` and parsing go through it.
  Implementer: `child` always gives a `gen` ID, also under an `auth` parent,
  because only generators name things by slot; a pack writes its IDs in full.
  Keeping the parent's layer would have said that a pack made the regions of
  every authored body.
  - Invariant: **in one world, only one entity at a path has generated
    children.** `child` gives `gen:/a/b` and `auth:/a/b` the same child IDs, and
    their content differs, because the parent's full ID is in the seed. Both can
    be named, but they are never both in the world: an authored entity replaces
    the generated one at its path, with everything under it. #25 (D6) decides
    this for sites; this ADR makes it the rule for every entity. So code
    that generates what is under a path first finds which layer the parent comes
    from, and runs the generator for that one only. Under an authored site
    nothing is generated in milestone 1. Nothing in the code enforces this yet:
    the layered lookup of #25 and #26 has to.
  - A pack that is added to or removed from a game can change which of the two is
    in the world, and so what is generated under it. For a save this is the same
    as a new generator version: a touched entity was promoted with its full
    state, and only the untouched ones change.
- **D3. A generator** is a pure function of the world seed, the parent's path
  ID and the parameters, with a `name` and a `version`. Each slot in the parent
  draws from its own child seed (ADR 0002, D4), never from a stream shared with
  its siblings, so a slot that comes or goes changes no other.
  - Implementer: #24 lists the parent and the slot as two inputs. The code takes
    them as one path ID: to generate region `r0-1-2` of a body, the parent is
    `<body>/r0-1-2`. Two of the four generators have no slot of their own to
    pass, and every generated ID is then `parent` plus a slot.
  - Implementer: where a generator picks from a list (an item's kind, a
    resident's home and work), it takes the option with the highest child seed
    for that ID, not the n-th option. A mod that adds an item kind then changes
    only the items that become that kind, and the order of the list does not
    matter.
- **D4. `GeneratorSet`** holds the generators in a `BTreeMap` by name.
  `standard()` has the four below, and `insert` replaces the one with the same
  name.
- **D5. Scale.** SI units, metres in `f64`, 1:1: a planet has its true radius.
  `VISION.md` already decides on 64-bit coordinates, which make a scaled-down
  world unnecessary.
- **D6. Regions.** A body's surface is a cube-sphere: six faces, each a grid of
  `region_grid` by `region_grid` regions. A region's slot is
  `r<face>-<i>-<j>`. The mapping between a direction and a region uses only
  `+ - * /`, `sqrt` and `libm`. Implementer: the grid has equal steps of angle
  (`tan` and `atan`), so that the widest region is less than 1.5 times as wide
  as the narrowest (run: a unit test). Equal steps on the flat cube need neither
  function, but regions at a face's corner would have about a fifth of the area
  of those in its middle, and region IDs cannot be changed later.
- **D7. Noise.** Hand-written gradient noise in three dimensions, with Perlin's
  fade curve and gradients of 2002 and a hash of the seed and the lattice point
  in place of his table. It is sampled in space on the sphere, so there is no
  seam and no pole. Implementer: each octave has its own child seed
  (`octave-<k>`), so another octave only adds detail.
- **D8. The four generators,** each at version 1:

  | Generator | Parent | Makes |
  | --- | --- | --- |
  | `terrain` | a body | the height of the ground above the reference radius in any direction |
  | `region` | a region | which of `site-0` to `site-3` exist, the kind of each and where it is |
  | `site` | a site | its buildings, their containers and all items |
  | `resident` | a settlement | its residents: home, work and shift |

  `resident` gets the settlement's buildings as a parameter. It does not run
  `site` itself, because a new version of `site` would then change its output
  without a new version of its own.
- **D9. Hashes.** Every output has a content hash (ADR 0002, D5). Implementer:
  terrain has a height everywhere, so its hash takes the heights in the middle
  of the 384 regions of a grid of 8.
- **D10. Golden data.** `golden/generator-hashes.txt` has a line per generator,
  version and seed, with at least three seeds for each current version. The A1
  acceptance test compares them, and the target `determinism` includes that
  test, so it also runs for x86_64.
  - Implementer: a golden hash covers the content hash of D9, the parameters it
    was made with, and the generator's default parameters. It is therefore not
    the content hash itself. With the content alone, a changed chance passed
    when no golden seed drew near it: `wild` from 0.2 to 0.3 did (run, in
    review). More seeds make that less likely and cannot rule it out.
  - Implementer: what the A1 test catches without a new version (run, one change
    at a time):
    - a change to the default of each parameter tried: the four chances of
      `region`, the three chances and the `item_kinds` of `site`, `residents`,
      and terrain's `amplitude`;
    - a changed default where the golden input was edited to keep the old value:
      `wild`, `item_chance`, `residents` and `octaves`;
    - 12 changes to constants in the code, such as the size of a lot, the number
      of slots and the name of a kind.
  - Implementer: what it cannot promise. A constant in the code is seen only
    through the content of the golden seeds, so a change that none of them
    reaches passes. And an edit to `crates/core/tests/support/golden_inputs.rs`
    can hide a change, because the base gate does not put that file back: review
    reads an edit to an input or to the hash there like an edit to a golden line.
  - Implementer: the inputs are in `golden_inputs.rs` and not in the acceptance
    test. An acceptance test on main does not change (rule 10), and milestone 2
    adds generators that need an input. What counts as a failure is in the
    acceptance test, which includes the file by path. That path,
    `crates/core/tests/support/golden_inputs.rs`, is as permanent as the
    acceptance test.
  - Implementer: a line whose generator is not in the standard set fails too, so
    a mistyped name does not take a line out of the comparison. To retire a
    generator, its name goes into `RETIRED` in `golden_inputs.rs`, and its lines
    stay.
  - Implementer: the inputs use the default parameters, except `item_kinds`,
    whose default is empty. For `site`, the seed picks the kind of site, so that
    the lines cover all four kinds. A wild site is empty for every seed, so it
    has one line.
- **D11. Severity** medium, for the reasons in #24.

## First values

The implementer chose these. A content pack will be able to set all but the two
rows "in the code". A change to any of them here needs a new generator version.

| Value | Default | Why |
| --- | --- | --- |
| terrain: `amplitude`, `wavelength`, `octaves` | 2,000 m, 200 km, 12 | On a body of 4,200 km the ground stays within 2.5 km of the reference radius and rises a median of 1.4% and at most 8% over a metre (run, one seed, 540,000 heights and 10,000 slopes): it can be walked. The smallest features are about 100 m wide. |
| region: chance of a settlement, ruin, cave and wild site per slot | 0.1, 0.15, 0.15, 0.2 | On average 2.4 sites in a region, and a settlement in about every third region |
| site: chance of a building, container and item per slot | 0.7, 0.6, 0.5 | Sites differ, and few are bare. The first building of each kind always stands, so that a settlement has a home and work. |
| site: `item_kinds` | none | Packs define items. Without a kind there are no items. |
| resident: `residents` | 12 | For its maximum, see Consequences |
| in the code: building slots | settlement: 8 houses, 3 workshops, 1 store; ruin: 4 ruins; cave: 1 shelter; wild: none | |
| in the code: other slots and sizes | 2 containers in a building; 3 items in a building and in a container; footprints of 6 to 12 m on lots of 24 m, in rows of four around the site's centre, at least 4 m apart; shifts of 6 to 10 hours that start from 5 to 14 | Each building slot has its own lot, so buildings never overlap although no slot knows of another |

## Considered options

- **The `noise` crate (rejected).** It calls std's `powi`, `powf` and `clamp`,
  which rule 4 forbids (read).
- **Generated names (left out).** Nothing here needs one, and rule 13 is easiest
  to keep with none.

## Consequences

- To change a generator's output: bump its version and add at least three lines.
  The A1 test prints the new hashes. The old lines stay and are no longer
  compared.
- A new generator adds its input to `golden_inputs.rs` and its lines. The A1 test fails
  until both are there.
- A new parameter is part of the golden hash, so it needs a new version, also when
  its default changes no content.
- A site's position is a direction from the body's centre. What is in a site has
  a position in metres on the plane at the site's centre, without a height: the
  ground comes from `terrain`.
- The size of a region follows from the body: `region_grid` = 2,048 on a radius
  of 4,200 km gives regions of about 3 km. A settlement is about 90 m wide, so
  in regions narrower than about 700 m (worked out, not run) sites can overlap.
- A generator refuses parameters outside its range with an error, because packs
  will set them.
- `resident` refuses more than 1,000 residents (#62), because each one takes
  memory and a pack will set the count. The default is 12 and a settlement has at
  most 8 houses, so 1,000 leaves wide room. A higher maximum later breaks no pack
  that loads; a lower one could.
- A generator that starts to refuse an input keeps its version and gets no golden
  line, if no pack, save or golden line holds that input (#48, D6). What it still
  accepts gives the same content and the same golden hash, so its output has not
  changed in the sense of rule 6. If one of them holds the input, this does not
  apply. Two generators stayed at version 1 this way: `site` when it began to
  refuse an item kind that holds a NUL (#48), and `resident` with its maximum
  (#62). There were no packs and no saves yet, and no golden line holds either
  input.
- `site` keeps that check also once the pack loader checks the names of item
  kinds (#48, D5). The loader's error can name the pack, file and record, but the
  generator's API is public and the editors will call it too. Without the check,
  the NUL would reach `child_seed`, which panics (ADR 0002, D4). `site` checks for
  a NUL only: what else a valid name is belongs to the pack format (#25).

## Not verified

- Real x86_64 hardware: the x86_64 result comes from qemu, as in ADR 0002.
- How the terrain looks. Nothing shows it before the client exists.
