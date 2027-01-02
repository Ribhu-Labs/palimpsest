# How the new kinds of milestone 2 become assets

Milestone 2 shows what no piece of milestone 1 is like: ships made of modules, vehicles, drones and
animals. Before the first of them is built, this document says for each kind whether it is made in code
or as a file, in which form, what the core has to report, and what is shown until a file exists.

The research team made the decisions under AGENTS.md rule 12, on 2026-12-26 (#204, and #265 with the
ruling in its comment of that day), on 2026-12-29 (#343), D10 with #303, D11 with #319 and D12 with
#318. D2, D3 and the work orders of D9 are the
owner's decisions: the plan of milestone 2 put them to the owner (#331, section 1, points 1 to 3), who
agreed on 2026-12-26 (the comment of that day on #265 that records it). The others are not the owner's
decisions, and the owner can overrule each.

These are decisions about what is to be built, and no description of the client. The Issue that shows a
kind builds its row, and adds here what it decides itself. What the client shows today is in
`godot/kit.gd` and `godot/pieces.gd`, and why is in
[ADR 0016](0016-client-rendering-and-floating-origin.md).

## Decisions

- **D1. The kinds.** A file where somebody designs the shape, code where the shape follows from the
  numbers or the texts of the world. The core reports what it knows of a thing and never which piece
  shows it (AGENTS.md, rules 2 and 3).

  | Kind | Code or file | Form and limits | The core reports | Until a file exists |
  | --- | --- | --- | --- | --- |
  | Module of a ship | file | a rigid `.glb`, inside the box of its record | kind, place, direction; the box of each module kind | a box of the record's size, with its name (D2) |
  | Vehicle of the transport network | file | one rigid piece per kind | kind, place, direction | boxes, with the kind of its line over them (#318) |
  | Drone | file | one rigid piece per kind, like a vehicle | kind, place, direction (#316, R2) | the kit's box (#327) |
  | Stop of the transport network, and landing place | code | a flat mark made by the client | the place, and for a stop the names of its lines | the same |
  | Wildlife | a file for each part of an animal, moved by code | rigid parts, scaled and coloured from the numbers of the species | the animal with its place and direction, and the numbers of its species | a box for each part |
  | Hand weapons, the suit and survival items | file | the limits of an `item` | as for every item | the kit's box for an item |
  | Labels and hazard stripes | code | text and boxes made by the client | the text | the same |
  | Shots and engine glow | code | made by the client | shots and thrust | the same |

  - *Vehicles and drones* are seen from outside and move as a whole, so one rigid piece does.
  - *The drone* has no way to a file yet. The client reads a file only for a kind that the kit has
    (`make` in `godot/pieces.gd`). By the ruling on #265 no Issue of the plan makes the drone such a kind,
    and the plan orders no piece for it (#331, section 6). The Issue that makes it one comes before any
    work order.
  - *Stops and landing places* are marks made by code (#318, D12), and the plan orders no file for
    either.
  - *Wildlife:* species are generated, so no file can exist for each. A part is made for a body plan and
    not for a species, and code turns the limbs (#319).
  - *Hand weapons, the suit and survival items* are item kinds (#310, #286), and an item kind has an ID
    for a piece already. The weapon of a ship is a module (#316).
  - *Labels and stripes:* a text differs from thing to thing, and a piece has no image (D5).
  - *Shots and engine glow* last for a moment and follow from what the core reports then. The row is the
    decision for when one is drawn, and claims no Issue that draws it.
  - *What is made in code as a mark, a text or a light of the client* (stops and landing places, labels
    and stripes, shots and glow) is no piece and has no ID, because its shape follows from the numbers or
    the texts of the world; a later Issue can make one of these a piece and so give it an ID.
- **D2. Modules of ships are pieces from the start.** The shape of a module is what the player buys and
  builds, so it is worth a design. Nothing waits for it, because a labelled box stands in (#312).
  `godot/tests/session_ship_pieces.gd` holds the places, the sizes, the boxes, their names and the files
  of modules.
  - A module's place and size come from the records of #272 through the core (`ShipState::layout`), and
    the client holds no table of modules.
  - The ID of a module's piece follows the scheme of
    [pieces.md](../pieces.md#modules-of-ships), with the module kind after the slash.
  - A box carries the module's name, so a person can tell an engine from a tank without an asset. A file
    has no name on it.
  - The whole ship turns as one (D10; `godot/tests/session_ship_turn.gd` for the ship's node, and
    `godot/tests/session_ship_pieces.gd` for the modules with it). It is one node, whose
    children are its modules, and it is made anew when the modules that the core gives are others.
  - Implementer: the origin of a module is the middle of its base, as for every other piece
    (`ModulePlace` in `crates/core/src/ship.rs`).
  - Implementer: a box of the kit is shorter than its module along the ship by `SEAM` of `godot/kit.gd`,
    so that two in a row can be told apart.
  - Implementer: the name of a box is `NAME_OVER` of `godot/kit.gd` over it. The box still hides it from
    a player who stands near its side.
  - Implementer: no name is seen aboard, where the camera looks along the row and the names would lie
    on each other. On foot and on a ride they are seen.
  - Implementer: a module whose kind no pack has now has no box, and a ship with no module to show is
    the plain box.
- **D3. No ship has an inside to walk in during milestone 2.** Aboard means flying there (#283), so
  nobody would stand inside.
- **D4. A file stays rigid, and the check stays as it is.** No skin, no animation, no image, no extension
  of glTF and no `extras`. What is refused, and how a file from outside is checked before Godot's parser
  gets it, is in `godot/pieces.gd` and in ADR 0016,
  "[Pieces from a pack](0016-client-rendering-and-floating-origin.md#pieces-from-a-pack)". Whatever else
  the check let through would need rules of its own, and no kind above needs it: what moves is moved by
  code.
  - The joints, sizes and roles of modules are fields of pack records (#272), never data inside a `.glb`.
    The check refuses `extras` and extensions, where such data would go, and the core, which needs it,
    reads records and no pieces.
  - Nothing collides with a piece in milestone 2, neither a module nor a vehicle:
    [pieces.md](../pieces.md#the-rules-of-a-piece), "Size", has it for today's pieces, #303 prohibits it
    for its work, and what holds a flown ship off the ground is the floor of
    [ADR 0020](0020-ships-flight-and-the-drive.md), D7.
- **D5. No image comes back in milestone 2.** Labels and stripes are made in code, and the colour of a
  species is a number, so no pieces need to share one. What an image needs first is under
  [What stays undecided](#what-stays-undecided).
- **D6. The limits.** Those of a file stay ([pieces.md](../pieces.md#the-rules-of-a-piece), "Limits of a
  file", and `godot/pieces.gd`). The box and the triangles of a new kind are set by the Issue that makes
  the kind replaceable by a file (#312, #318, #319; for the drone see D1), in one PR: in `LIMITS` and
  `TABLE` of `godot/tests/session_pieces.gd`, and in the table of `docs/pieces.md`. The numbers are first
  values, which the owner can change. None is given here, because that Issue is the first to see the kind
  in the client.
  - *Modules.* The box of a module is that of its record. So the row for modules in those tables gives the
    most triangles and says that the box is the `size` of the kind's record, and the session of the pieces
    takes the box from the core; how it does that is #312's. One fixed box for a group of IDs, as `LIMITS`
    has it, cannot do this, because #272 gives each module kind a `size` of its own.
    Implementer (#312): the session takes the box of `module/<kind>` from `module_boxes` of the binding.
    The box of the row is one cell, for `module.glb`, which is for every module kind: a record gives at
    least one cell each way (`Kind::Cells` in `crates/core/src/record.rs`).
  - No work order for a kind before its row is on `main`: whoever makes the file could not know its limits.
- **D7. The core reports the kinds that a setting can have,** so that a file for a kind that does not exist
  can be refused, and no misspelt name is merged and never seen. #280 builds it.
  - Implementer (#295): the vehicles of the kinds that the generator `line` makes are listed for every
    setting ([ADR 0021](0021-transport-network-and-fast-travel.md), D22), also for one whose world
    can have no generated line. The binding calls each `vehicle/<kind of line>` (#318), and a file
    of a pack can be the piece of one (`godot/tests/session_pieces.gd`).
  - Implementer (#312): a module is no entity of the core. The binding adds `module/<kind>` for each
    module kind of the setting (`godot/tests/session_pieces.gd` holds it).
- **D8. 64 MiB for all pieces, and scripts as their source, stay.**
  - On 2026-12-26 `main` at `e161406` had no `.glb` (`git ls-tree -r --name-only`). The one made so far, the
    locker of the open PR #205, has 52,932 bytes at `a5282d1` (`git cat-file -s`). More than a thousand
    files of that size fit.
  - Nothing above needs a binary source: no skeleton, no animation in a file, no image. So none is kept,
    and [pieces.md](../pieces.md#the-script), "The script", holds as it is. If a later kind needs one, the
    owner decides where it is kept (#204, R3).
- **D9. No Issue of the run waits for a file.** The last column of D1 stands in, also in the headless run,
  because the files come from the owner's Mac, which is no part of the run. A file is made as
  [pieces.md](../pieces.md) has it, and code by the Issue that shows the kind.
  - *Work orders.* The run may file them itself for the Mac, one for each set of pieces, each when the
    Issue that shows its kind has merged, and only once D6 allows it
    ([pieces.md](../pieces.md#order-a-piece), "Order a piece").

- **D10. The direction of an entity** (#303). An entity that faces somewhere has a direction in the
  core, a unit quaternion in the axes of its body (`Entity::direction` in `crates/core/src/lookup.rs`).
  The binding gives it as `turn`, in the axes of the view, and the client gives that to the node and
  keeps none. An entity without one is shown as before. The ship and the animals have one
  (`an_animal_faces_level_along_the_way_that_it_goes` in `crates/core/tests/wildlife.rs`), and so
  has a vehicle (#318): it is level and faces the way that it goes on the great circle of its leg,
  by the formula of the timetable, and while it waits the way that it will leave
  (`a_vehicle_faces_the_way_that_it_goes_and_turns_round_at_the_end_of_its_line` and
  `between_any_two_stops_a_vehicle_faces_the_way_that_it_goes` in `crates/core/tests/transport.rs`).
  Buildings, lockers and residents get none in milestone 2
  (`of_what_is_near_on_the_demos_planet_only_the_ship_and_the_vehicles_have_a_direction` in
  `crates/core/tests/ship.rs`).
  - The ship's is its attitude while it is flown. Landed, it stands upright on the plane of its site.
  - Implementer: the site gives its top, and where it stands gives the rule for its nose: that of a
    ship that is level there ([ADR 0020](0020-ships-flight-and-the-drive.md), D20), which it is
    after a take-off. So a take-off turns it only from the up of the site to the up of its place,
    also where the equator, at which that rule changes, runs between the two. Where the world no
    longer has the site, it is level where it stands. The tests are in `crates/core/tests/ship.rs`.
  - Implementer: a piece has its front at +Z, and the binding puts north at -Z, so a ship turned as
    its places are converted would fly tail first. The binding adds a half turn: +Z of the node is
    the forward of the ship and +Y its up, and so +X is its left (`rotation` in
    `crates/godot/src/shared.rs`). `godot/tests/session_ship_turn.gd` holds it.

- **D11. Wildlife** (#319). `godot/tests/session_wildlife.gd` holds it, in the setting
  `godot/tests/fixtures/wildlife/`, but for what is marked read.
  - An animal is put together by code from rigid parts (a trunk, a head, limbs, wings) in the numbers
    and proportions of its species, which the core gives. A part is the piece for that part and body
    plan if a pack has one, and a box of the kit otherwise.
  - Pieces stay rigid (D4): a walk is the limbs turned by code about the joints that the species'
    proportions give, from the animal's speed in the frame. No skeleton, no skin, no animation in a
    file.
  - The colour is a material made by code from the species' colour number; no image.
  - An animal is shown where the core puts it each frame, turned by the key `turn` (D10). The client
    keeps no animal between frames beyond its node, but for the ID of the one that is white
    (ADR 0016, D17).
  - At most the number of animals that the core gives are shown; the client adds none (read,
    `show_animals` in `godot/wildlife.gd`).
  - Implementer: the IDs of the parts, their sizes and their joints are in
    [pieces.md](../pieces.md#parts-of-animals). The binding adds the IDs to the kinds of D7, for a
    setting in which something can live; the core is unchanged.
  - Implementer: a limb swings by how far its animal has gone, so a drawn frame with no live step in
    between leaves it as it is, and a frame in which the origin moves adds nothing.
  - Implementer: a limb goes through a bounded number of swings to and fro in a second
    (`SWINGS_A_SECOND` in `godot/wildlife.gd`). A roaming animal goes by game time, which runs 24 times
    as fast as the player's motion ([ADR 0008](0008-live-level-and-gravity.md)), so by its way
    alone its limbs would flicker. The time of the drawn frames between two live steps counts toward the
    bound, up to one live step, so an animal that stood for a while does not leap when it goes on.
  - Implementer: the binding names the species of an animal. The client asks for the species of the
    body only in a frame that brings a new animal, once, and shows the reason of a refusal in the
    line `Near` (read, `show_animals` in `godot/wildlife.gd`).
  - Implementer: the colour of the species takes the place of every material of a part, that of a
    file too.
  - Implementer: a file `animal.glb` is for every part that has none of its own, as the file of any
    other group is.
  - Implementer: a `winged` animal stands on its legs where the core has it, and flaps its wings as
    it goes.

- **D12. Vehicles, and the marks of stops and landing places** (#318).
  `godot/tests/session_transport_view.gd` holds it, in the setting `godot/tests/fixtures/ride/`, but
  for what is marked read.
  - A vehicle is the piece for its kind if a pack has one (read, `make` in `godot/pieces.gd`), and
    else a box of the kit with the kind of its line over it, as a module is (D2).
  - It is shown where the core puts it in each frame, turned by `turn` (D10). The client moves it by
    no rule of its own (read, `_hydrate` in `godot/main.gd`).
  - A stop and a landing place are marks: flat frames that the client makes, about a site where
    `Core::lines_at` gives a line and about the place that `Core::landing_place` gives. That the
    frames are flat, and that the marks are no entities and no game truth (AGENTS.md, rule 2), is
    read (`godot/marks.gd`). Each site near the player has a landing mark, as `Land` takes any site of
    the body (read, `arrival` in `crates/core/src/ship.rs`). A site where lines stop has a stop mark
    too, with the names of all of them, also those of a hub.
  - The frame of a stop is 8 m wide (`STOP` in `godot/marks.gd`), so that it shows on both sides of a
    vehicle that waits there, turned any way: it leaves at least 2 m of ground free beside either
    side of the widest vehicle, which is that of `docs/pieces.md` or a wider one of the kit.
  - Implementer: the frame of a mark, of a stop or of a landing place, is turned to lie along the
    ground that the core has under its corners. A bar of any frame goes more than 0.22 m over its
    place and under it, as the ground that is drawn was up to that far off that of the core where
    ADR 0016, D4 measured it.
  - A mark is made and freed by the two distances of D3 of
    [ADR 0016](0016-client-rendering-and-floating-origin.md) (read, `show_marks` in `godot/marks.gd`),
    and made anew for another game or another origin.
  - The names of stops and vehicles are drawn aboard too (the manager's ruling of 2027-01-01 on
    #318), unlike those of modules (`godot/tests/session_ship_pieces.gd` holds that). Implementer: a
    flight step leaves a ship no lower than 2 percent of the radius over the ground under it
    ([ADR 0020](0020-ships-flight-and-the-drive.md), D7), and ADR 0016 frees a node at 250 m. A
    generated body with regions has a radius of 200 km or more (`SMALLEST_RADIUS` in
    `crates/core/src/generators/system.rs`), so over one that floor is 4 km or more over the ground,
    and no mark and no vehicle of the ground is there for a pilot to see (worked out). A body of a
    pack can be smaller: under 12.5 km of radius the floor is less than 250 m over the ground.

## What stays undecided

Named and not designed (AGENTS.md, rule 1). #204, R5, asks for an Issue on the kinds of milestones 3 and 4
at the end of the run of milestone 2, and that Issue starts from here.

- **Stations and asteroid fields,** which are bodies, and no kinds of milestone 2.
- **Buildings with a direction and a size of their own,** and with them **where lockers and items stand in
  a building**. #204, second comment of 2026-12-24, has the question, and says that the answer is a new
  version of the generator `site`.
- **Residents that move and wear clothes** (milestone 3).
- **Sounds and music, interface art and type** (milestone 4).
- **Images in a piece.** Before one comes back, whoever brings it decides the check on what it unpacks to,
  the check for a wrong byte in it, where images lie that many pieces share, and their mipmaps. The numbers
  behind this are in #204, first comment of 2026-12-24.
- **The kinds of a setting** (D7) in milestones 3 and 4: which there are is decided when they are built.

## Not verified

- When D1 to D9 were decided, nothing was built or run for them but the two `git` commands of D8.
  Modules (D2) and vehicles (D12) have been built since. No pack has a file of a new kind (read,
  `packs/*/pieces`).
- A `Label3D` in the headless Godot of CI, which draws nothing: `godot/tests/session_ship_pieces.gd`
  checks its text, its height and that the camera sees it on foot and on a ride, and not aboard. That it is drawn was
  seen in frames of a software renderer (#312), and not on a display. The same holds of the names of
  stops and vehicles (#318), whose texts `godot/tests/session_transport_view.gd` checks, and that the
  camera draws their layer aboard.
- How the vehicles and the marks look on a display (#318).
