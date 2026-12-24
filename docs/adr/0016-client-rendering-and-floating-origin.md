# How the client shows the world around a floating origin

`VISION.md` wants a client that shows the core's world in 3D around a floating origin, with the
standard Godot build, and that holds no game truth. The core has 64-bit coordinates from the
centre of a body, and Godot's vectors have 32 bits. So the client keeps one place near the
player, the origin, and asks the binding again on every frame for what is around it.

The research team made decisions D2 to D8 and P1 to P2 on 2026-12-22 to 2026-12-24 under
AGENTS.md rule 12 (#40 and #158, with their comments). They keep the numbers that they have
there. The points marked "implementer" were left open and settled while building it. The research
team read them before the PR and let them stand (#158, comment of 2026-12-24). "Run" means
run by the implementer of #158 on 2026-12-24, on the aarch64 development host, "seen" means
looked at in a frame of such a run, and "read" means read, not run. D1, K1 to K4 and the keys of
D8 came with #159, for which "run", "seen" and "read" are its implementer's. Saving and loading
(#40) are not in it.

## Decisions

- **D1. The loop.** On every physics frame, 60 a second, the client moves the origin if it has
  to, turns the view, gives the commands of the keys that were pressed, gives the core the move
  input, and asks for one live step ([ADR 0008](0008-live-level-and-gravity.md)). Godot's
  physics moves nothing. The scene is read on every drawn frame, as before.
  - Nothing measures how long a frame took. When one is late, Godot runs at most 8 physics
    frames before the next and drops the rest (read). So the game falls behind the clock on
    the wall and loses no state. The stop when the origin moves (D4) is such a frame.
  - A step that the core refuses changed nothing. The line `Step` has the reason, and the game
    goes on.
- **D2. The origin** is a place on the player's body: the body's path ID (`String`) and three
  coordinates (`PackedFloat64Array`), in `godot/main.gd`. The binding keeps none (`CONTEXT.md`,
  "binding"), so each method that gives places takes the coordinates as an argument. The body is
  always the player's.
  - The binding takes the difference to the origin in `f64` and only then makes the 32-bit
    numbers. The axes are those of the surface frame of the region that the origin is in
    (`Frame::surface`). Implementer: it brings both places into that frame, which starts at the
    region's centre, and subtracts there. The core has no public way to turn a difference alone,
    and this loses nothing that a 32-bit number shows: at the radius of the demo's planet
    neighbouring `f64` are 4.7e-10 m apart, and at 1,024 m neighbouring 32-bit numbers are
    1.2e-4 m apart (worked out).
  - Implementer: +X is east, +Y is up and -Z is north. These are right-handed as Godot's axes
    are, and a camera that nobody turned looks along -Z, which is north.
  - Implementer: the camera is 1.7 m above the player's place.
  - The origin moves to the player when the player is on another body, in another region, or more
    than 1,024 m from it. Implementer: the first two are one comparison, of the path IDs that
    `region` gives, because the path in the ID of a region, after its layer, starts with that of
    its body, and every body is in the `auth` layer. That needs a player who is in a region,
    because `region` gives the same empty text for every place in none. Here every player is in
    one: a game starts, and a teleport or a step ends, only on a body with regions and not at its
    centre. A load can give another one (#40).
  - The hydrated nodes and the camera get their places on every frame, so they follow a move of
    the origin with no code for it. The terrain is built when the origin moves, and only then.
  - An origin is no state that a save needs: any place near the player will do.
- **D3. Hydrate and dehydrate.** The client makes a node for each entity that
  `Core.nearby(200.0, origin)` gives, and frees a node whose entity is not in
  `Core.nearby(250.0, origin)`: it is farther away, carried by the player, or no longer in the
  world. The two distances keep a player who walks at the edge from making and freeing nodes. A
  node has the visuals, and its key in `nodes` is the path ID. So freeing it writes nothing back:
  the core has all of it already.
  - If only the wider query has no answer, because it would read more than 1,000 regions, the
    narrower one stands for both, and the overlay has the reason.
  - Every entity gets a node, also one of a kind that the client does not know. `EntityKind` can
    gain kinds. The binding calls such a kind `other`, and it is shown as a plain box. Today that
    is a resident ([ADR 0009](0009-lazy-resident-schedules.md)); a piece for them comes with #41.
- **D4. The terrain** is one mesh of the ground on a grid around the origin (`Core.ground`).
  Implementer:
  - The grid has 89 lines each way, so 7,921 places. They are 32 m apart up to 1,056 m from the
    origin, farther than the player gets from it, and then each gap is 1.5 times the one before,
    up to 9,264 m. From eyes at 1.7 m the horizon of the demo's planet is at 3.6 km
    (worked out, without hills).
  - Between its lines the mesh is flat where the ground is not. The table has the largest
    difference of height in the middle of a square, over 512 m by 512 m at the start and at one
    place of the moon, for the seeds 1, 7 and 42 (run):

    | Gap | Largest difference |
    | --- | --- |
    | 8 m | 0.02 m |
    | 16 m | 0.06 m |
    | 32 m | 0.22 m |
    | 64 m | 0.70 m |
    | 128 m | 1.20 m |

    So an item, which is 0.4 m high, can be half buried in the middle of a square, however near
    the origin that is. The origin itself is on the grid.
  - One patch took about 260 ms in the debug build, which is the one that the client opens with
    today, and 9.5 ms in a release build, with 3.3 ms and 3.1 ms more for the mesh (run, one
    patch each). So a move of the origin stops the debug client for a quarter of a second.
    Nearly all of it is one call of `Core::ground` for each place, and each makes the terrain of
    the body again. A query of the core for many places would save that; it is not made here.
  - Where one place of the grid has no ground that a number of Godot reaches, there is no patch.
- **D5. The sky,** on every frame, from `Core.sky`.
  - A `DirectionalLight3D` shines along the way from the star. Implementer: it fades out while
    the star is less than about 6 degrees up, and is off below the horizon, or it would light the
    underside of things through the ground. The star is the first body of the kind `star`. A
    system with two has one light, until a pack needs more.
  - Each body is an unshaded ball, 20 km from the camera and as large there as its angular radius
    makes it, which is seen as a disc. For a player near the ground, the ground is in front of it.
    A size below 1e-6 radians is drawn as 1e-6, and one above a quarter turn as a quarter turn.
    From the demo's planet the star and the moon are discs a few pixels wide (seen), and the outer
    planet, at 4e-5 to 1.1e-4 radians, is smaller than a pixel. The discs have no phases. The balls
    are all equally far away, so where two discs overlap, as in an eclipse, the edge between them
    is not exact and depends on the renderer. The light does not dim. The camera sees 30 km far,
    past the discs.
  - The background goes from space black, where the sine of the star's elevation is -0.1, to deep
    blue at 0.3. There is no lighter blue in D7. It is the same on every body, also on the demo's
    moon: no record says whether a body has air. A weak light from everywhere goes along with it,
    so that a night is not wholly black.
  - Without a sky (the error of the query, ADR 0007, Consequences) there is no light from a star,
    no disc and a black background, and the overlay has the reason.
- **D6. The kit** (`godot/kit.gd`): each piece is a list of boxes, with a colour, a size and a
  place. Its ID is the `kind` of an entity, such as `building/house`, or the part before the
  slash, for every kind with that part. Today there are `site`, `building`, `container` and
  `item`. So a later piece for one kind is one more entry. Implementer: a building is open at the
  sides, because the items in it are entities of their own and would be hidden. Its size is the
  same for every building: the core reports no footprint and no direction of a building.
- **D7. The palette** is `godot/palette.gd`: warm white `#F2EFE6`, light grey `#C9CCCF`, graphite
  `#2E3033`, bare metal `#8A8D91`, safety orange `#F26A1B`, signal yellow `#F5C400`, deep blue
  `#123A6B`, space black `#050608`.
- **D8. The overlay** (`godot/overlay.gd`) has a line for each readout, with a thin rule under it:
  the time, the body, the gravity and the position, as the core gives them. A line that has
  nothing to say is not there. The reasons why a query has no answer are such lines: `Sky`,
  `Near` and `Ground`; those of `Gravity`, `Carried` and `In reach` stand in these lines
  themselves. The time is in standard days. The face is the operating system's monospaced one
  (`SystemFont`), because agents add no font.
  - The keys are actions in `godot/project.godot`, by physical key: W, A, S and D walk, the
    arrow keys look, Space jumps, E takes, Q drops, and T waits one game hour. There is no
    mouse look, and no key for a teleport, a save or a load.
  - More lines: `Carried`, with the kinds of all items that the player carries, and `In reach`,
    with that of the item that E would take; `Step` and `Refused`, with the core's reason why the
    last step or the last command was refused.
- **P1.** The scene gives a command only for a key (K2).
- **P2.** With no game the scene shows the reason that `Core.new_game` gave, and words of its own
  if that was `null` (ADR 0015, D8), over a black background, and asks the core nothing more. It
  takes no step either.
- **K1. The heading** is an angle from north to east along the axes of the origin's region, as
  the core takes it. It is the client's own number and no state that a save needs, and so is
  the pitch, which the core never gets. When the origin goes to another region of the body, the
  client adds `turn`, the angle between the north of the two, so that the view and the walk go
  straight on. The origin moves before the step, so its region is the player's at every step.
- **K2. A command is given only for the player's input.** Another one would log a fact that
  names the player as its cause (AGENTS.md rule 8).
- **K3. Take and drop.** The key takes the nearest of the items that the core reports within its
  own reach, and drops the first of those carried, in the order of the IDs. With none the key
  gives no command.
- **K4. An empty answer** means that a call failed inside the binding (ADR 0015, D8). The client
  stops the game and says so. The sky goes, and the other lines, the pieces and the ground stay
  as they were last shown.

## The binding's read side

What a script writes for each method that this part added. ADR 0015, D8, has the rule: each
argument is given as exactly that type.

| Method | Arguments | Answer |
| --- | --- | --- |
| `region` | `body: String`, `position: PackedFloat64Array` | a `String`: the path ID, or empty if the place is in no region or the arguments are no place |
| `player_place` | `origin: PackedFloat64Array` | a `Vector3` |
| `nearby` | `radius: float`, `origin: PackedFloat64Array` | an `Array[Dictionary]`: `id` (`String`), `kind` (`String`), `place` (`Vector3`) |
| `ground` | `origin: PackedFloat64Array`, `offsets: PackedFloat64Array` | a `PackedVector3Array`, empty if a place has no ground |
| `sky` | none | an `Array[Dictionary]`: `id` (`String`), `kind` (`String`), `direction` (`Vector3`), `angular_radius` (`float`) |
| `gravity` | none | a `float` |

- Implementer: all but `region` are declared to give a `Variant`, because they give a `String`
  with the reason where there is no answer. That is the form of `Core.new_game`. The core says
  why for `nearby`, `ground`, `sky` and `gravity`; the binding does for an origin that is in no
  region of the player's body. A script asks for the type that it wants (`is Array`, `is float`)
  and shows a `String` as the reason.
- `nearby` has the binding's first `float` argument. A script gives it a `float`, not an `int`
  variable (ADR 0015, D8). Godot loads and runs a script that gives the `int` variable (run by a
  reviewer of PR #165).
- What `player_place` gives may go straight into a `Vector3`, because the client asks only with
  an origin that is in the player's region: `_move_origin` compares the regions first, and moves
  the origin if they differ. That too needs a player who is in a region (D2).
- After a panic such a query gives `null`. That is no answer of the right type, so the client
  goes on without one, and only the log has the panic. With a panic in `nearby`, `sky` and
  `gravity`, not committed, the entities, the discs and the light went, and the line of the
  gravity had `<null>` (run). With one in `player_place`, not committed, the client did not go
  on: it puts the answer straight into a `Vector3`, which a `null` does not fit. So
  `_move_origin` and `_process` each ended there with a `SCRIPT ERROR:`, on every frame, and the
  scene stood still (run). The keys and the steps went on behind that picture (run for #159).
- Implementer: the entities and the bodies are dictionaries, though ADR 0015, D8, rejected one
  for the answer of a command. There it would have held one word. Here each has three or four
  parts, and another Godot class for them would end "one class, `Core`" (`CONTEXT.md`).

## The binding's acting side

| Method | Arguments | Answer |
| --- | --- | --- |
| `set_move_input` | `direction: Vector2`, `heading: float` | none |
| `jump` | none | none |
| `step` | none | a `String`: `ok`, or the reason |
| `take`, `drop` | `item: String` | a `String`: `ok`, or the reason |
| `in_reach` | `origin: PackedFloat64Array` | as `nearby` |
| `carried` | none | an `Array[Dictionary]`: `id` and `kind` (`String`), in the order of the IDs |
| `turn` | `from: PackedFloat64Array`, `to: PackedFloat64Array` | a `float`, in radians |

- `set_move_input` and `jump` are input and no commands: nothing refuses them, so they give no
  answer, and only the log shows a panic in them.
- `in_reach`, `carried` and `turn` are declared to give a `Variant`, as the queries of the read
  side are, with a `String` for the reason.
- With a panic in `step`, `wait` or `take`, not committed, the game stopped as K4 says, and no
  step followed in that frame. With one in `carried` or `in_reach` the game went on, and the line
  had `<null>`. With one in `set_move_input` the player stood still, and the game went on (run).

## How it is tested

`godot/tests/session_world.gd` plays the player with `wait` and `teleport` on the scene's own
game. It compares the scene with the binding, and the binding with places that the session works
out itself in GDScript from the axes of [ADR 0007](0007-frames-and-celestial-motion.md), D1. A
headless Godot gives back the arrays of a mesh that a script built (run), so the session compares
the vertices themselves, where their node puts them. It also checks that the camera draws the
ground, each piece and each disc: they are visible in the tree and on a layer of the camera. What
only a frame shows is written with `.claude/skills/verify/SKILL.md`.

`godot/tests/session_play.gd` presses the keys and checks what the core then says.
`session_world.gd` stops the scene's live steps, so that it can compare exactly.

## Considered options

- **A Godot build with 64-bit vectors (rejected).** `VISION.md` wants the standard build.
- **The origin in the binding (rejected).** It would be a second state beside the game.
- **Fewer calls of `nearby` and `sky` (not needed).** One frame of the scene, without the drawing,
  took 2.1 ms in the debug build and 0.13 ms in a release build (run, the mean of 200 frames at
  the start). Two calls of `nearby` at 1.0 ms are nearly all of the 2.1 ms. A frame at 60 a second
  has 16.7 ms. With `in_reach`, `carried` and the new lines a frame took 3.1 ms in the debug build,
  and a physics frame less than 0.1 ms (run for #159, in the same way).
- **A shader for the sky (rejected).** Balls and one colour do it, and a wrong shader fails only
  when it is loaded.

## Consequences

- The camera's up is that of the middle of the region, not of the player's own place. ADR 0007,
  D4, has how much that can be.
- `VISION.md` says that the client dehydrates objects back into the core when they leave. Here
  nothing is written back, because a node holds nothing that the core does not have. The research
  team reads the two as one (#158): by the same section of `VISION.md` the client changes game
  state only by commands, so what goes back into the core is nothing new.
- A pack cannot replace a piece yet: the kit is in the client's code.
- The camera moves 60 times a second, also on a display that draws more often.
- A piece stands along the axes of the origin's region, because the core reports no direction for
  it. So when the origin goes to another region each piece turns on its place by the angle that
  the heading turns by (K1): about 27 degrees at one edge next to a pole of the demo's planet
  (seen), more than 1 degree only within about 200 km of a pole, and at most 4.5e-5 radians at
  the edges of the region of the start (worked out). The core lays the buildings of a site out
  along axes of the site's own. A query that reports them would end this; none does yet, because
  nothing in the demo brings the player near a pole.

## Not verified

- The client with a graphics card, and on a machine with a display: every frame was drawn by a
  software renderer in a container.
- How long a frame takes with many entities near.
- That the scene gives no command that changes nothing, such as a wait of 0: the binding does not
  give the fact log, so no session sees one. The scripts give a command only for a key (read).
- How the keys, the walk and the stop at a move of the origin feel to a person (A15).
