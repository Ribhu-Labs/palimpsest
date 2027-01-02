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
D8 but for saving and loading came with #159, and D9 with #40. For each of these "run", "seen" and
"read" are the implementer's of that Issue. The pad of D8 came with #191, and its rule for the focus
with #206, where "read" is the research team's. [Pieces from a pack](#pieces-from-a-pack) came with
#190, and says there whose "run" is meant. [The rest of milestone 1](#the-rest-of-milestone-1), M1 to
M8, came with #41, with the number of differences in D9 and the new keys of D8. The table of the
controls by mode in D8 and its rules are the research team's decision in #279. D10 is the
research team's decision in #296, but for the points marked "implementer" there and its last one,
which is #412's. D11 is the research team's decision in #311, but for the points marked
"implementer" there, which are that Issue's. D12 is the research team's decision in #317, D13
that in #320, D14 that in #306 and the manager's notes there, D15 that in #321 and the manager's
notes in #306, and D17 that in #323, but for the limit on the flash, which is the manager's ruling
in a comment there (2027-01-02), each with the same mark for the points of that Issue's
implementer. A point that names another Issue is from that one.

## Decisions

- **D1. The loop.** On every physics frame, 60 a second, the client moves the origin if it has
  to, loads or saves if one of these keys was pressed, turns the view, gives the commands of the
  other keys and, aboard, the flight input (D12), gives the core the move input, and asks for one
  live step
  ([ADR 0008](0008-live-level-and-gravity.md)). A load that works ends the frame (D9), and so do a
  take-off and a landing, under whose cover the loop stands still (D13), as it does under that of a
  jump of the ship (D15). Godot's
  physics moves nothing. After the player's death a frame of play ends after the load and the save
  (D10). The scene is read on every drawn frame, as before. Before the step the
  client asks once for an answer of the narrator (M3), and while the panel is open the frame
  has no key of play (M4).
  - Nothing measures how long a frame took. When one is late, Godot runs at most 8 physics
    frames before the next and drops the rest (read). So the game falls behind the clock on
    the wall and loses no state. The stop when the origin moves (D4) is such a frame.
  - A step that the core refuses changed nothing. The line `Step` has the reason, and the game
    goes on.
  - **A feature of the client is a script and one node under `Features`** (#274), each with the
    same two functions, and the order of the nodes is the order of their commands. The walk's input,
    and the attack and the throw (D17), come by the signal `stepping`, right before the live step:
    they have to follow the commands of every feature, because a use of an anomaly can turn the
    heading that they take, and a command that passes time or moves the player, such as a wait,
    drops an attack that came before it. Take, drop and wait stay before those of the consult and
    the anomaly. See the class `Feature` in `godot/main.gd`.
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
  - Aboard the ship at a body without regions, such as a star, the axes are those over the ship's
    place (`Frame::over`, #302), whatever the origin, so they turn as the ship moves.
  - Implementer: +X is east, +Y is up and -Z is north. These are right-handed as Godot's axes
    are, and a camera that nobody turned looks along -Z, which is north.
  - Implementer: the camera is 1.7 m above the player's place on foot. Aboard it is behind the
    ship (D11).
  - The origin moves to the player when the player is on another body, in another region, or more
    than 1,024 m from it, and when the globe takes the place of the ground or gives it back (D11).
    Implementer: the first two are one comparison, of the path IDs that
    `region` gives, because the path in the ID of a region, after its layer, starts with that of
    its body, and no two bodies of a game have the same path, as there is no generated system at
    the path of a pack's system. It cannot see a player in no region, because
    `region` gives the same empty text for every place in none. A game starts, and a teleport or a
    step ends, on foot only on a body with regions and not at its centre, but a load can give such
    a player, and a player aboard can be at a body without regions, such as a star
    ([ADR 0020](0020-ships-flight-and-the-drive.md), D27). So the origin stays only if
    `player_place` also gives a `Vector3` for it, and else it
    moves to the player (D9).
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
  - The node of an entity that has a `turn` gets it as its rotation, with its place
    ([ADR 0018](0018-assets-of-milestone-2.md), D10).
  - Every entity gets a node, also one of a kind that the client does not know. `EntityKind` can
    gain kinds. The binding calls such a kind `other`, and it is shown as a plain box. A vehicle
    of a line ([ADR 0021](0021-transport-network-and-fast-travel.md), D8) has the kind
    `vehicle/<kind of line>` (#318). The ship has the kind `ship` (#302), and its node is made of its modules
    ([ADR 0018](0018-assets-of-milestone-2.md), D2).
  - The nodes of animals are not among these: `godot/wildlife.gd` makes, moves and frees them, from
    the same two answers and so by the same two distances
    ([ADR 0018](0018-assets-of-milestone-2.md), D11).
  - The marks of stops and landing places are no nodes of entities: `godot/marks.gd` makes and frees
    them, by the same two answers (ADR 0018, D12; read, `show_marks`).
- **D4. The terrain** is one mesh of the ground on a grid around the origin (`Core.ground`). High
  above the ground there is none (D11).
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

    So an item of the kit, which is 0.4 m high, can be half buried in the middle of a square,
    however near the origin that is. The origin itself is on the grid.
  - The binding asks the core for the whole patch in one call, `Core::grounds`, which makes a
    generated system and the terrain once (#302). On the demo's planet one patch takes about
    145 ms in the debug build, which is the one that the client opens with today, and 3.6 ms in a
    release build. With one call for each place it was about 250 ms and 9.1 ms (medians of 20
    calls of `Core.ground`, run for #302 on the development host, pinned to one core). So a move of
    the origin still stops the debug client for more than a tenth of a second. The mesh is built on
    top of that: 3.3 ms in the debug build and 3.1 ms in a release build (run before #302, one
    patch each).
  - Where one place of the grid has no ground that a number of Godot reaches, there is no patch.
- **D5. The sky,** on every frame, from `Core.sky`. Aboard, the light, the lamp, the background and
  the size of a disc differ (D11).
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
  - **A lamp** at the camera is on while the star is below the horizon, or there is none: at night,
    and in a system without a star (#287; the research team's decision there). It has no key and no
    control, and it is no game truth: it follows from what `Core.sky` gives in the frame. By day it
    is off.
    Implementer: it is also on where `Core.sky` has no answer, because the client then knows of no
    star. It is the node `Lamp` under `Sky` in `godot/main.tscn`, which `godot/sky.gd` switches.
    `_look_at_the_sky`, `_show_another_sky`, `_go_to_the_second_realm` and `_expect_no_sky` in
    `godot/tests/session_world.gd` hold it.
  - The demo's second realm has a sky without a star ([ADR 0012](0012-realms-and-anomalies.md), D5).
    `godot/tests/session_travel_realms.gd` goes there. It keeps its one body and no star (#287):
    ADR 0012, D5, has what the A7 acceptance test counts.
- **D6. The kit** (`godot/kit.gd`): each piece is a list of boxes, with a colour, a size and a
  place. Its ID is the `kind` of an entity, such as `building/house`, or the part before the
  slash, for every kind with that part. Today there are `site`, `building`, `container`,
  `item`, `resident`, `animal`, which is for a part of an animal
  ([ADR 0018](0018-assets-of-milestone-2.md), D11), `module`, which is for a module of a ship
  (ADR 0018, D2), and `vehicle`, whose box has the kind of its line over it (ADR 0018, D1). So a later piece for one kind is one more entry. A file of a pack goes before the boxes:
  [Pieces from a pack](#pieces-from-a-pack). Implementer: a building is open at the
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
  (`SystemFont`), so the client has no font of its own.
  - **The controls** of milestone 2 (#279). The same control belongs to different actions in
    different modes, and only the script of the current mode reads its own. Keys are in brackets.

    | Control | On foot | Flying | Panel open |
    | --- | --- | --- | --- |
    | Left stick | walk [W A S D] | thrust and strafe [W A S D] | move the mark |
    | Right stick | look [arrows] | turn [arrows] | none |
    | A | jump [Space] | up [Space] | choose [Enter, keypad Enter, Space] |
    | B | drop [Q]; throw while aiming [G] | down [C] | close [Escape] |
    | X | take [E] | flight assistance [X] | none |
    | Y | wait one game hour [T] | none | none |
    | LB | consult [N] | none | none |
    | RB | open the panel [M] | open the panel [M] | close [M] |
    | RT | attack [F] | fire [F] | none |
    | LT | aim, held [R] | next target [R] | none |
    | D-pad up | take off, when at the ship [B] | land [B] | move the mark [Up] |
    | D-pad down | use what is in hand [V] | none | move the mark [Down] |
    | D-pad left, right | what is in hand [Z, X] | roll [Q, E] | page [Left, Right] |
    | Right stick press | anomaly [U] | none | none |
    | Start, Back | save [F5], load [F9] | save [F5], load [F9] | none |

  - **The rules** of the table:
    - Within one mode no control belongs to two actions. The one exception is B on foot, which
      drops, and throws while the player aims.
    - A press that changes the mode does nothing else in that frame, and a held action counts only
      after it was released once since the change.
    - Which mode the player is in is asked of the core: flying while the player is aboard (D12 has
      the one exception), riding while they are on a ride (D14), and else on foot. While the panel
      is open it is that of the panel.
    - Riding, the client reads only the right stick, Y, RB, Start and Back, and their keys, each for
      what it does on foot, but that Y skips the ride.
    - New readouts are small panels in the lower right, dressed like the overlay; the overlay gets
      no new line.
  - The keys are actions in `godot/project.godot`, by physical key, but for those of Godot's own
    `ui_` actions. `godot/controls.gd` says which mode reads which action, and the scripts of the
    client read the input through it. All actions of the table are there, so that a later Issue
    reads its own and leaves the input map alone. Those of combat on foot act (D17); nothing acts
    yet on `fire` and `next_target`. There is no mouse look.
  - Each action also has a control on a game controller, a pad (#191; "run" in the point on the
    sticks is by its implementer). `"device":-1` is every pad. Where this document says what a key
    does, the control of the same action does it too. Godot names the buttons by their place,
    whatever is printed on them: A is the lower one, B the right one, X the left one and Y the upper
    one. No real pad was tried: a session makes the events.
  - In the panel the client reads Godot's own `ui_up` and `ui_down`, its `ui_accept` and
    `ui_cancel`, which Godot 4.8 gives no button of its own (run by the research team), so
    `godot/project.godot` has them again with the keys that Godot gives them, and its own
    `page_left` and `page_right`. Godot's `ui_left` and `ui_right` are not used for the page,
    because they hear the left stick too (run for #279), which only moves the mark.
  - Save and load are away from the thumbs, as F5 and F9 are away from the keys of play (D9). The
    overlay names no button, as it names no key: `README.md` has those of milestone 1.
  - The sticks have a dead zone of 0.2. At 0.2 the player stands and the view stays. At 0.5 the
    player walks 1.5 m in a second, at 0.6 2.0 m, and at 1.0 4.0 m, also between two ways. The view
    turns 0.59 radians a second at 0.5, and 1.57 at 1.0 (run).
    There is no curve, no setting for the speed and no inverted axis.
  - A pad plays only while the window has the focus (#206), but for the case that ends this point:
    `input_devices/joypads/ignore_joypad_on_unfocused_application` is on. Godot has it off, and
    hears a pad also while another program is in front (read), so Start, pressed there, would write
    over the save. When the focus goes, the client lets go of what is held. The exception: a client
    that starts behind another program and never had the focus counts as focused until the first
    change of focus, so Start can still write over the save there, until the window is clicked once
    (read).
  - Left for later: a menu to change the controls, names of buttons on the screen, vibration, and a
    dead zone or a speed that the player sets.
  - More lines: `Carried`, with the number of items that the player carries and then their kinds, and
    `In reach`, with that of the item that E would take; `Step` and `Refused`, with the reason why
    the last step was refused, or the last command, attack, throw, save or load; `Saved`, with the
    game time of the last save of this run, in the form of `Time`; and `Pieces`, with the first
    file of a pack that was refused as a piece, and why. `Market` and `News` (M2, M3), `Anomaly`
    (M5), `Narrator` (M6) and `Loaded` (D9) came with #41.
  - **The height** (#41). The overlay stays in the window of 1152 by 648 with all the lines of a game and
    one file with a mistake, `narrator.toml` or a piece. So `Carried` has one row, and `Pieces` and
    `Narrator` have at most 3; the rest is cut (`ROWS` in `godot/overlay.gd`, `_show_all_lines` in
    `godot/tests/session_market_narrator.gd`). Nothing limits what a player carries, and a take and a
    drop still show in the number. The first kind is that of the item that the drop key takes (K3).
    The other lines for a fault have no bound, nor has a long reason in `Refused` (D9), and nothing
    clips the overlay: a clipped line is as unseen as one below the window.
  - **The loader bounds a name from a pack, and the overlay does not** (#250, D1), because a bound in
    the loader holds for every reader of a setting ([ADR 0004](0004-content-pack-format.md), "The first
    record types"; `a_name_that_is_too_long_or_has_a_refused_character_is_reported` in
    `crates/core/tests/packs.rs`). `_show_all_lines` shows the fit with the demo's names,
    `Gantry Nine Depot` in `News` and `The Far Margin` in `Anomaly`. `Market` has the scene's own line
    there and is only checked for being there; `_look_at_the_market` checks that it has the name.
    Nothing shows the fit for a longer name that still loads.
- **D9. Saving and loading.** F5 and F9 are away from the keys of play, so that nobody loads by a
  slip. Each press counts once, and they are read in the physics frame, before the commands.
  Neither is a command (`CONTEXT.md`): a save changes nothing in the game, and a load puts
  another game in its place.
  - The file is `user://saves/demo.jsonl` (`save_file` in `godot/main.gd`). It has a directory of
    its own, because the editors list a directory of saves
    ([ADR 0014](0014-editors-front-end-and-browser-test.md), Previews and saves). `VISION.md` gives
    each setting its own saves, and the client opens one setting. Whoever adds a choice of setting
    makes the file go with it.
  - **The save before the last one** (#288; the research team's decisions there). A save is still
    overwritten without a question, but it is kept first, as `<path>.earlier`: a player who saves in
    a fight, or with no oxygen left, has a way back. One earlier save, and no history. No question
    before a save, because the A12 session saves with one press and "with no question to the player"
    ([ADR 0015](0015-godot-binding-and-headless-tests.md), D8). It is loaded from the line of the
    page `Saves` of the panel (`godot/saves.gd`), so it needs no new key and no new button of the
    pad, and that load goes the way of F9 (`take_load` in `godot/main.gd`). Both files are in the
    directory, so the editors list both (read, `names` in `crates/editors/src/inspector.rs`).
    `_load_no_earlier_save` and `_load_the_earlier_save` in `godot/tests/session_save.gd`.
  - **The order** of `write` in `crates/godot/src/save.rs`: the new save goes to `<path>.new`, then
    the old one is copied to `<path>.earlier`, by way of `<path>.earlier.new`, and only then is the
    new one renamed over `path`. The old one is copied and not moved, so that it stays at `path`
    until the new one takes its place. A save whose new file cannot be written, or whose old one
    cannot be kept, fails, and both saves stay (`_refuse_a_save` in `session_save.gd`, with a
    directory at `<path>.new` and at `<path>.earlier.new`, and with a link to itself and a directory
    at `<path>`). The old file is kept without a check that it loads, so a damaged save takes the
    place of a good earlier one at the next save (read). A crash, or a failure of the last rename,
    after the copy is in place leaves the old save under both names, and the one before it is gone
    (read).
  - **Only a regular file is opened, or a link to one** (#392), because opening a FIFO can wait
    for ever. A load refuses anything else at its file, and a save at `path`, at `<path>.new` and
    at `<path>.earlier.new`; the tests are at the end of `crates/godot/src/save.rs`. The check
    comes before the open, so it does not stop a FIFO that is put there in between (read).
  - `Core.load` reads at most one byte more than a save can have, because the bytes can be anyone's
    ([ADR 0006](0006-save-format.md), Limits).
  - A failed save or load has its reason in `Refused`, and the game goes on unchanged. The core
    bounds and escapes its own reasons (ADR 0006, Limits). A long one can push the lines below it
    out of the window. We accept that.
  - A load while a game runs replaces it without a question, and only if the result `is Core`. The
    physics frame ends there, so the first step of the loaded game is that of the next frame.
    Implementer: the load comes before the commands. So if it works, the other keys that were
    pressed in the same frame do nothing, F5 too (read).
  - What a load clears: `start` frees all nodes, empties the origin, sets the heading and the pitch
    to 0, and clears `Refused`, for every game that it takes. It also drops the pieces that were
    read, and with them the line `Pieces`, so the next game reads the files anew. The angles go
    because they are the client's own, and the axes at the loaded place are others. The ground, the
    sky and the other lines follow from the first `_process(0)` and the next step. The core starts
    the player at rest, so a player who was saved in a fall falls anew from there
    ([ADR 0008](0008-live-level-and-gravity.md), Consequences).
  - With no game (P2), or after a stop (K4), the two keys do nothing, because the scene takes no
    frames then. A game after a failed call is not saved: the player starts the client again and
    loads.
  - Of the load report the binding keeps the number of differences (`Core.differences`), and the line
    `Loaded` shows it if it is not 0. `VISION.md` wants a load to report a changed pack. The game that
    the core gives is the right one to play all the same: what the player dropped stays at its place
    (ADR 0006, W2). Only the number, because the names in a report are whole texts of the save, which
    whoever shows them has to cut and escape; the editors show the report itself. The line does not
    say "changed since", because some differences come back at every load
    ([ADR 0006](0006-save-format.md), "A save in a changed world").
  - A load can give a player in no region: the world no longer has their body, or the body has no
    regions now (ADR 0006, W6). It can also give one too far away for a number: at 1.7e308 on each
    axis the binding refuses the origin. The client treats the two alike. `ground` and `nearby`
    give their reason, so there is no patch and no node, and the camera stays where it was. The
    lines `Ground`, `Near`, `In reach`, `Sky` and, for a player on foot, `Step` say why, and so
    does `Gravity` where the player is in no region. The player can still wait, save and load (run, for both). At 1.7e308
    the line `Position` has 939 characters, and pushes `Near`, `Ground` and `Sky` out of the
    window (run), and `Pieces` with them if it is there (read).
  - A ship at a body without regions is in no region either, and has a gravity (ADR 0020, D27).
    While the player is aboard there, the binding answers (#302): its view stands over the ship
    (D2), its ground is empty and its sky is that of `Core::sky`. The client's lines `Ground`,
    `Near`, `Sky` and `Step` are then empty (`_answer_at_a_star` in
    `godot/tests/session_ship_binding.gd`). D11 has what else it shows there.
- **D10. The condition of the player** (#296) is on a small panel in the lower right
  (`godot/vitals.gd`), dressed like the overlay. The condition and what is carried are what the
  core gives in the frame ([ADR 0022](0022-life-wildlife-and-combat.md)): the client keeps no
  timer and no value of the game (AGENTS.md, rule 2). `godot/tests/session_health.gd` holds the points below, in the
  setting `godot/tests/fixtures/health/`.
  - Health, oxygen, temperature, fatigue, hunger and thirst always have a line, and radiation and
    toxins only while they take something. The research team named injuries too: the core has
    none yet, so there is no line for them. Implementer: the line of a harm says what it takes in
    an hour, or `ok`, and that of health has the ceiling beside it.
  - **What is in hand** is which carried item the next use takes, and an attack and a throw
    (D17). It is input, as the heading of the camera is, and no game truth: a load resets it.
    Implementer: it is an item and not a row,
    so a take that sorts before it leaves it in hand; where it is no longer carried, the first one
    is. Left and right stop at the ends, as the mark of a page does. The panel has a line for it.
  - **Sleeping** is the line of a page of the paged panel (`godot/sleep.gd`), before that of the
    trips (D14).
    Implementer: it asks for 8 hours, and the core says whether that can be. On a ride a sleep
    can be shorter than asked ([ADR 0021](0021-transport-network-and-fast-travel.md), D35).
  - **After a death** the panel says so, and names the key and the button that load. Implementer:
    the node of `vitals.gd` is the first under `Features`, so its `act` ends the frame before any
    key of play, and before the step. The paged panel still opens, for the earlier save (D9), and
    the core refuses a sleep there. Its frames ask for a step all the same, which the core
    refuses, so the line `Step` is taken away.
  - **A dead game is not saved** (#412): two saves of one would take the place of the save and of
    the one before it (D9). The binding refuses (`save` in `crates/godot/src/save.rs`), so that
    every way to save in the client goes through it, and `_save_no_more` in `session_health.gd`
    holds it.
    `Core::save` still writes a dead game (`a_dead_player_can_only_load` in
    `crates/core/tests/life.rs`).
- **D11. Aboard the ship** (#311). `godot/space.gd` is the feature (D1) that shows it, and shows
  nothing on foot. The origin is a place on the body as on foot (D2): the core's place of the ship is
  the player's ([ADR 0020](0020-ships-flight-and-the-drive.md)). The client asks the core where the
  ship is on every frame and computes no orbit and no motion. `godot/tests/session_space.gd` holds
  what follows, but where a point says otherwise. Of the depth, the camera and how round the sphere
  is it holds bounds, not the numbers.
  - **The globe and the ground.** The body below is one sphere of its radius where the ship is more
    than 6,000 m above both the ground under it and the radius (`HIGH` in `godot/space.gd`), and at
    any height at a body without regions, such as a star, which has no ground. There the terrain has
    no mesh and the core is not asked for it (read, `_move_origin` in `godot/main.gd`). Below, the
    ground is drawn as on foot. Both change in the same frame.
    - Implementer: from 6,000 m a region of 3 km, which the generator `system` makes, is seen under
      less than 0.5 radians. A take-off puts the ship at least a tenth of the radius above the
      radius ([ADR 0020](0020-ships-flight-and-the-drive.md), D8), which is 20 km on the smallest
      generated body. So with the hills of the demo a take-off from a generated body shows the globe.
    - Implementer: also above the radius, because a pack can give hills that go deeper than 6,000 m,
      and a sphere of the radius would then have the camera inside it.
    - The floor of a flown ship is 2 percent of the radius above the ground (ADR 0020, D7). So on a
      body of more than 300 km in radius a flown ship stays above 6,000 m over ground that is not
      below the radius, and shows the globe there. Over ground that lies below the radius that bound
      is larger, by 50 times the depth. The demo's Tannerow has its floor at 78 km (worked out).
    - The pieces of the ground need no rule. A node is made within 200 m and freed beyond 250 m
      (D3), so none of the ground has one from 6,000 m up.
    - shortcut: one height both ways, so a ship that cruises at it over hills makes the patch again
      at each crossing (D4 has what a patch takes). A second height would end that.
  - **Depth** (implementer). The globe is not drawn where the body is. It is made smaller and nearer
    in one measure about the camera, which leaves the picture the same, so that the farthest point
    of it that is seen is 15,000 m from the camera (`FARTHEST`): nearer than the discs, at any
    height and for a body of any radius. Only a disc of more than 14 degrees in radius reaches as
    near (worked out). So the camera keeps its depth settings, near 0.05 m, which is Godot's own,
    and far 30 km (D5). The largest radii that the generator `system` gives are 8,000 km for a
    planet (`LARGEST_RADIUS`) and 943,000 km for a star (1.5 Suns). The nearest point is then at
    15,000 m times the square root of h / (h + 2R), for the radius R and the camera h above the
    sphere: about 1,500 m for a ship at its floor, 2 percent of R above the ground (ADR 0020, D7),
    and 290 m at 6,000 m over the largest planet, where no ship flies, and only a teleport puts one
    (worked out). A second camera with a depth of its own, and a far end beyond the body, were not
    tried.
    - Frames of authored bodies of those two radii were drawn by the software renderer llvmpipe of
      Mesa 25.2.8 (LLVM 20.1.2), with the compatibility renderer. Over the planet they are on foot,
      at 200 m and at 5,990 m, where the patch is drawn, and at 6,010 m and the arrival radius,
      where the globe is; at the star, at its arrival radius. The three lower heights are under the
      floor there, 160 km, and the frames were made with the live steps stopped. In each frame that
      shows the globe, only the edge of the picture cuts it off, its outline is smooth and nothing
      shows through it, and where the ship and the globe overlap, the ship is in front (seen, by the
      implementer of #311).
    - Some kilometres up, below the height of the globe, the patch of D4 ends before the horizon and
      is seen as a square (seen, at 5,990 m).
  - The sphere has 256 segments and 128 rings. Its poles are on the up of the view, so one is at or
    near the point under the ship, and the rings are what is near. It is lit as the ground is, in its
    colour; a star is not lit and is warm white. It casts no shadow and takes none. Its centre is
    what `player_place` gives from twice the origin less what it gives from the origin, so no method
    of the binding was added. It is placed anew on every frame, also because at a body without
    regions the axes turn as the ship moves (D2).
  - **The other bodies** are the discs of D5, never less than 3 pixels of the window across
    (`LEAST_PIXELS` in `godot/sky.gd`; implementer). The globe hides a disc behind it, being drawn
    nearer than the discs (worked out; Depth has the limit).
  - **The sky.** The lamp is off. The light of the star fades by its elevation above the horizon as
    it is seen from the height of the ship, which is below the level: what that horizon hides of the
    star, it hides of the ground in sight too (implementer; worked out for a sphere). At a star,
    which `Core.sky` leaves out, the light comes from straight below. Where the globe stands for the
    ground, the background is space black (implementer). So by day the sky changes at the switch
    from blue to black in one frame, together with the ground (read). That is accepted
    (implementer): only a ship on a small body flies through that height (the point on the floor,
    above, says how small), and on a larger one the change comes with a take-off, a landing or a
    jump of the drive (D15), which is a break in the view anyway. How it looks is the owner's to judge (#311, A5).
  - **The camera** is behind the ship and above it along the way that it looks, which is that of the
    ship (D12). Implementer (#312): it is farther back by half the length of the ship and higher by the
    height of its tallest module (`BEHIND` in `godot/space.gd` has the rest;
    `godot/tests/session_ship_pieces.gd` holds both), or it would be at the end of a long ship or in it.
- **D12. Flying** (#317). `godot/flight.gd` reads the thrust, turning, rolling and assistance of
  the flying column of D8 and gives the core the flight input on every physics frame of play
  aboard. It computes no motion: how the ship moves and turns,
  and whether the assistance is on, are the core's live state
  ([ADR 0020](0020-ships-flight-and-the-drive.md), D20). `godot/tests/session_flight.gd` holds what
  follows, but for what is marked read, in the setting `godot/tests/fixtures/flight/`.
  - **The mode** (D8) follows the flight that `godot/space.gd` asks of the core on every physics
    frame. Implementer: one question serves both. So aboard over a body that no pack has any more,
    which a load can give and where the binding has no readout, the mode is that of foot (read); the
    core holds the ship still there.
  - Implementer: a press of the key of assistance gives the core the opposite of what the readout
    of the flight has, so the client keeps nothing of it, and a load needs no rule of its own.
  - **While the panel is open** the ship gets no thrust and no turn, and keeps its assistance.
  - **The camera turns with the ship:** it looks along the nose, with the top of the ship up. The
    keys of looking turn no view aboard (D8). Implementer: they leave the heading and the pitch of
    K1 alone, and the view on foot is by those two again.
  - **The panel** of the flight has the speed, the height above the ground, the body by its path ID
    and whether assistance is on, all from the core's readout in the frame. Implementer: it is left
    of that of the condition (D10).
- **D13. Take-off and landing** (#320). On foot the ship action of the table (D8) takes off. Aboard
  it opens the page "Landing" of the paged panel, and choosing a site there lands. What the core
  refuses of either is [ADR 0020](0020-ships-flight-and-the-drive.md), "Take-off and landing", and on a
  ride [ADR 0021](0021-transport-network-and-fast-travel.md), D35, and the client shows the reason in
  `Refused`. `godot/take_off.gd` is the feature (D1), `godot/landing.gd`
  the page, and `godot/tests/session_take_off.gd` holds what follows, in the setting
  `godot/tests/fixtures/take_off/`, but for what is marked read.
  - **The page** is among those of the panel just while the player is aboard, after the others, so
    that on foot the pages are as before. It lists what `Core::landing_sites` gives, the nearest
    first, by a distance that the binding gives, in a straight line from the ship. Implementer: a
    site that no pack names has its kind and the last part of its ID in its row, because the ID of a
    generated site is long, and those of one region differ at its end only (read). Where there is no
    site, a line says so.
  - **The cover** is a plain `ColorRect` with a line of text over the whole window, and no animation
    of the manoeuvre in milestone 2. It is up for a stated number of drawn frames (`FRAMES` in
    `godot/take_off.gd`), and the scene is made anew under it, so that no half-built frame is seen.
    Implementer: the main script takes no physics frame meanwhile. So no key of play is read, and no
    live step runs: a take-off or a landing passes its own 30 game minutes and no more. What is held
    as it lifts counts only after it was let go of, by the rule of a change of mode (D8), and a game
    that stopped (K4) stays stopped.
  - **The mark** says, while the player is not aboard and on no ride (that it says nothing on a
    ride, `godot/tests/session_ride.gd` holds), that they are near enough to the ship to take off
    in it. The binding answers that, by the core's `SHIP_REACH` (`at_ship` in
    `crates/godot/src/ship.rs`), and the client measures nothing. Whether they can take off there, only
    the take-off says (read): the mark does not look at the weight of the ship.
    Implementer: the mark stands where the panel of the flight is aboard (D12), and names no key
    (read).
- **D14. Trips and rides** (#306). The paged panel has a page "Trips" (`godot/trips_page.gd`),
  after that of sleeping. `godot/ride.gd` is the feature (D1) of a ride, and
  `godot/tests/session_ride.gd` holds what follows, in the setting `godot/tests/fixtures/ride/` and
  on the generated lines of the demo and, for a suspended line, on its authored one, but for what is
  marked read.
  - **A stop** of the player is a site within 5 m that a line stops at: the core's `STOP_REACH`, as
    no query says at which stop the player is. Where no vehicle leaves it, as with a suspended line
    (ADR 0021, D43), the page says so and not that no stop is there (`_see_a_suspended_line` in
    `godot/tests/session_ride.gd`).
  - **The page** has the money of the player and the next 4 departures at the stop, each with its
    time, line, next stop and fare. For each other stop of the lines that leave there it has the trip of
    `Core::trip`: fare and risk, and each walk and ride with when it starts and ends, or the reason
    why the core has no plan. A line that leaves too rarely to be among a stop's 1,000 next
    departures gets none (read, `crates/godot/src/transport.rs`). The client computes none of it
    (read). That the risk shown is the core's is read too, as the core gives 0 for every trip
    (`godot/trips_page.gd`). Implementer: a stop that no pack names has its region and slot in its
    row, and a text longer than a row takes more rows.
  - **Buying.** Choosing a departure buys the ticket to that next stop on its line. Choosing any row
    of a trip buys the ticket of its first ride: a walk before it is not bought.
  - **Boarding.** With a ticket the first row says when the vehicle would leave and arrive
    (`Core::boarding`), or why the player cannot board. Choosing it boards: time passes to the
    departure, and nothing is boarded where a tick on the way suspends the line (ADR 0021, D43).
  - **A refusal.** Implementer: no row is greyed (read). Where the core refuses a choice, the panel
    opens again on this page with the reason in its first rows, and the line `Refused` has it too.
  - **On a ride** a panel in the place of that of the flight (D12) has the line, the stop that the
    ride goes to and the time left, all as the core gives them on every drawn frame. The client
    keeps nothing of how far the ride is (read, `godot/ride.gd`). Implementer: the names are asked
    once a ride (read, `godot/ride.gd`).
  - **The mode** of a ride (D8, whose actions `godot/tests/session_controls.gd` holds) sends no
    command of play but the wait, which asks for the time that is left, so the ride is skipped to
    its arrival. The core refuses a wait of more than 30 standard days, so a ride with more than
    that left is not skipped (read, `godot/walk.gd`). The pages of the panel send what they send
    anywhere, and the core says what a ride refuses (read).
  - **What a ride costs a frame** (run at eabf4e1: headless, nothing rendered, one aarch64 core):
    on a generated line of the demo the origin moves (D2) 69 times in 1,500 frames, and each of
    those frames makes new ground. It takes 152 to 164 ms with the debug library, which the client
    opens with today, and 7.3 to 8.0 ms with a release one. Nothing here changes how the ground is
    made.
- **D15. Jumps** (#321). The paged panel has a page "Jump" (`godot/jump_page.gd`), after that of
  the trips (D14). What the core refuses of a jump, and what one takes, is
  [ADR 0020](0020-ships-flight-and-the-drive.md), D28 and D36 to D39. `godot/tests/session_jump.gd`
  holds what follows, in the setting `godot/tests/fixtures/jump/`, in that of the ship and on the
  demo, but for what is marked read.
  - **The page** is there on foot too, where it says that the player is not aboard. Aboard it has
    the fuel, each body of the player's system, and each other system in range that has a body with a
    `gm`, nearest first, with its distance in light years. That the binding leaves out no generated
    system of those is read. Beside each is the time and the fuel of
    `Core::jump_plan`, or the core's reason. The client computes none of it (read). Implementer: the
    row of a system has what the jump to a body of it with a `gm` takes; it is the first such body,
    and time and fuel go by the distance of the systems, so they are those of each of its bodies
    (both read).
  - **Farther.** A system up to 1.25 times the jump range away is listed too (`FARTHER` in
    `crates/godot/src/jump.rs`), so that a person sees what is just out of reach, with why.
    Implementer: where the map does not read so far, because that is more cells than it reads at
    once, the page lists the systems in range alone.
    With no system to list, the heading of the systems stands alone.
  - **No list.** Where the core gives no systems, as for a ship without a drive, its reason stands
    in their place. The bodies of the player's system are still listed, and a jump to one takes no
    fuel and needs no drive.
  - **Choosing** a system lists its bodies, after a row that goes back; choosing a body jumps to it.
    Implementer: no row is greyed (read). A system that the core refuses a jump to cannot be chosen:
    choosing it, as choosing a body that the core refuses, opens the page again on its first list
    with the reason in its first rows, and the line `Refused` has it too.
  - **Too little fuel.** The core's reason says what the jump takes and what the tank has. Where the
    tank will have enough, the binding adds how long a wait brings it to what the jump needs, up
    to the next minute. Aboard
    the client has no control for `wait` (D8); the page of sleeping passes time there too (both
    read).
  - **A jump** that was done puts up the cover of D13, by the same code (read), and passes the
    game time that it takes.
  - **Out of date.** Implementer: the page asks when the panel opens and when a row with a choice is
    chosen, and not on a frame, and game time goes on while the panel is open. So the line of the
    fuel, a stated wait and a refusal for too little fuel can be out of date. The time and the fuel
    of a jump are not, as they go by the places of the systems (read). A choice asks the core anew:
    a system that is still refused shows the reason as it is by then, one that is allowed lists its
    bodies, and a body is jumped to with the time and the fuel that its row said. While the panel is
    open nothing of play moves the player to another body (read).
- **D16. The modules of the ship** (#326). The paged panel has a page "Ship" (`godot/ship_page.gd`),
  after that of the jumps (D15). What a refit is, and what refuses one, is
  [ADR 0020](0020-ships-flight-and-the-drive.md), D30 to D34. The lists of page titles in
  `godot/tests/session_ride.gd`, `session_take_off.gd` and `session_jump.gd` hold its place.
  `godot/tests/session_refit.gd` holds the points below, in the setting
  `godot/tests/fixtures/refit/` and on the demo, but for what is marked read.
  - **The page** has the money, the mass, thrust, fuel capacity and jump range of the ship, and a row
    for each filled bay and for the first empty one, as only that one takes a module (D30).
    Choosing a bay lists each module kind of the setting for it, and for a filled bay a line that
    takes the module out, each with what `Core::refit_plan` gives or why it refuses. The client
    computes none of it (read). The plan's reach (ADR 0020, D34) is not shown (read).
  - **Too heavy.** Where the ship could not take off from here after a refit, the line warns. It does
    not stop the choice (D32).
  - **A line that the core refuses cannot be chosen**, as on the page of the jumps (D15): it has the
    core's reason, no row is greyed (read), and choosing it changes nothing and opens the same bay again
    with the reason in its first rows and in the line `Refused`.
  - **After a change** the page opens on the bays, with the mark on the bay that was changed, which
    has what moved into it if a module was taken out. A bay that the page then lists no more, as can
    be where no pack has the record of the ship, leaves the mark on the first row (read).
  - **The ship's node** follows the change as it does any other
    ([ADR 0018](0018-assets-of-milestone-2.md), D2).
- **D17. Fighting on the ground** (#323). `godot/combat.gd` is the feature (D1). It attacks with
  what is in hand, or unarmed with nothing in hand, and throws what is in hand. The core decides
  every hit ([ADR 0022](0022-life-wildlife-and-combat.md); read: no assertion shows that the client
  decides none); the client shows what it tells.
  - The aim is the way that the camera looks. While a living player holds `aim`, a mark shows the
    middle of the window, and what drops throws (D8). An attack without it goes the same way.
  - The camera looks along the axes of the view (D2), and the core aims from the horizon under
    the player. So the binding turns the heading and the pitch of an attack into the core's
    (`from_the_horizon_at` in `crates/godot/src/combat.rs`). Implementer: without that, at the
    start of the setting of `godot/tests/session_combat.gd`, a corner of 1.6 km regions on a body
    of 100 km radius, the two are 0.635 degrees apart (measured by throws of the core), and an
    arrow that the mark is on can miss (`_strike_far_from_the_middle` there).
  - A throw is not turned. It starts at the player's feet and falls, so it does not go where the
    mark points (read: no test holds either sentence).
  - The binding keeps what the steps tell of a hit, a kill or a bite until the client takes it,
    and no more than `MOST_OUTCOMES`. A line in the lower right names the last one, until the next,
    a new game or a load.
  - An outcome makes whom it names white, until the first frame that is drawn `FLASH` live steps
    later. No flash begins sooner than `APART` live steps (half a second) after the last one began,
    whomever it is on. An outcome in between has no flash, then or later, and does not prolong the
    one that runs. Of the outcomes that one drawn frame takes, the last whose target has a node
    counts; one that was killed has none, so it uses up no flash. A new game or a load ends the
    white and not the count (the session holds it for a load; a new game goes the same way, read).
    Why (read): at a bite a hunter can fill half of the window, which goes from its colour to near
    white and back, several hunters can bite within a second, and such a flash can harm people who
    are sensitive to flashes (the manager's ruling in a comment on #323).
  - Implementer: the steps are counted as the physics frames of the engine. `main.gd` takes a live
    step in each but those that it ends early, as at a load (read). Under the cover of a take-off,
    a landing or a jump (D13) its `_physics_process` does not run, and the count goes on (read).
    It goes on while the panel is open too, and does not depend on how often a frame is drawn.
  - Implementer: neither a species nor a resident has a name (read), so the line names an animal
    by its body plan, and says "resident".
  - But for what is marked read, `godot/tests/session_combat.gd` holds this (`_limit_the_flash` and
    `_two_bites_close_together` the flash), the test at the end of `combat.rs` the turning of
    the aim, and `_read_while_aiming` in `godot/tests/session_controls.gd` what aim does to `drop`
    and `throw`.
- **P1.** The scene gives a command only for a key or its control on a pad (K2).
- **P2.** With no game the scene shows the reason that `Core.new_game` gave, and words of its own
  if that was `null` (ADR 0015, D8), over a black background, and asks the core nothing more. It
  takes no step either.
- **K1. The heading** is an angle from north to east along the axes of the origin's region, as
  the core takes it. It is the client's own number and no state that a save needs, and so is
  the pitch. The core gets the heading with the move input, and both with an attack and a throw
  (D17). When the origin goes to another region of the body, the
  client adds `turn`, the angle between the north of the two, so that the view and the walk go
  straight on. On another body it stays the same number. Where `turn` has no answer, on foot in no
  region or after a panic, the heading stays. Aboard at a body without regions both places have the
  ship's axes (D2), so `turn` gives 0 there, to within rounding, although those axes turn as the
  ship moves (read). The origin moves before the step, so its region is the player's at every step.
  On foot the arrow keys turn the view by a quarter turn a second, and the pitch
  stops straight up and straight down.
- **K2. A command is given only for the player's input.** Another one would log a fact that
  names the player as its cause (AGENTS.md rule 8).
- **K3. Take and drop.** The key takes the nearest of the items that the core reports within its
  own reach. Of two equally near it is the first by ID. The other key drops the first of those
  carried, in the order of the IDs. With none the key gives no command. While the player aims it
  throws instead (D17).
- **K4. An empty answer** means that a call failed inside the binding (ADR 0015, D8). The client
  stops the game and says so. The sky goes, and the other lines, the pieces and the ground stay
  as they were last shown.

## The rest of milestone 1

What a person needs in the client to check A15. The research team decided M1 to M8 on 2026-12-22 to
2026-12-25 (#41, D1 to D6 there, and its comments). What the client does is in the scripts directly under `godot/`.

- **M1. A resident** is hydrated and moved like every other entity, so it is where the core's schedule
  has it now ([ADR 0009](0009-lazy-resident-schedules.md)). The kit has a figure for it. It has no
  direction ([ADR 0018](0018-assets-of-milestone-2.md), D10), so every resident looks south.
  `godot/tests/session_residents.gd`.
- **M2. The market** that is shown is the first by the ID of its site among those whose site has its
  centre within 60 m, by `Core::nearby`. The line says "near", and never that the player is at the
  market. The 60 m is no rule: they choose what is shown and whom the key asks, and the core decides
  about each consult. The two can differ, high above the ground and where sites overlap. The worst is
  a refusal that the player can read, so there is no query of the core for it.
  `godot/tests/session_market_narrator.gd`.
- **M3. The consult.** A key sends `ConsultNarrator`. `pump` is called once in a physics frame and only
  polls, so no call of the narrator is on the frame path (AGENTS.md, rule 9).
  - `Core.news` reads the last consult or outcome in the fact log. The outcome can come from the
    consult, from `pump`, from a step or from a wait ([ADR 0011](0011-narrator-interface.md), D5), and
    the log has all of them, after a load too. The binding stores nothing for it.
  - The client does not say why the fallback ran. A reason can have text of the endpoint in it, and
    no fact has a reason. The text of an outcome is plain text in a `Label`, and it never stands alone:
    it can be blank to the eye, so the line also names the market and the source.
- **M4. Travel** is the first page of the panel (`godot/panel.gd`), `godot/travel.gd`, which lists the
  bodies of packs and the authored sites of the realm that the player is in, and sends `Teleport`.
  Milestone 1 has no ships and A15 needs two bodies; real travel replaces that page in milestone 2.
  - A body has no place of its own. The panel offers the ground at the equator on the body's +X axis,
    because near a pole each piece turns when the origin moves (Consequences). A body without regions
    is not offered, and an authored site only if `Core::entity` gives a site for its ID: a save that
    somebody edited can have an item there.
  - While the panel is open the client gives the core no move input and no command of a key, because
    the stick, A and B and Space also walk, jump and drop. The live steps go on. The press that closes it
    does nothing else. Implementer: so `main.gd` reads the panel's keys in the physics frame, and no
    list and no title of a page has the focus, or Godot would read some of them too.
  - Implementer (#279): a page is a list under `Screen/Panel/Tabs`, and the name of its node is its
    title, so that a later page is one more node and leaves `main.gd` alone. The panel opens on the
    first page. Left and right stop at the first and the last one, as the mark does at the ends of a
    list, and each page keeps its own mark while the panel is open
    (`_turn_the_pages` and `_stop_at_the_ends_of_the_list` in
    `godot/tests/session_travel_realms.gd`).
  - Implementer (#321): the titles are smaller than the rows, 12 px against 15, with 3 px on each
    side (`godot/panel.gd`). So eight titles are whole in the title bar, without the scroll buttons
    that hide some: the seven of today and "Skills" (#324). At 15 px less room beside them would
    not do it: the letters of the eight alone take 386 px of the 368. In a Linux container, with
    its monospace font, the eight take 356 px, so a ninth page, or a wider font, may need another
    choice. `godot/tests/session_jump.gd` holds the eight, with a page that it adds, and
    `godot/tests/session_take_off.gd` the seven aboard.
- **M5. An anomaly** has no look of its own: it is shown as a site. The line `Anomaly` and the names in the
  travel panel are how a player finds one. The line shows what is within the core's `ANOMALY_REACH`.
- **M6. The narrator of `narrator.toml`.** `Core.read_narrator` sets the HTTP provider
  ([ADR 0013](0013-http-narrator-provider.md)) if the file is beside the setting. The main script
  calls it after its own new game and after a load, with F9 or from the page of the saves (D9), and
  not in `start`, so a game that a session makes has none. Without the file there is no provider and
  no line. With a mistake in it the line `Narrator` has the message of `Config::load`, and the
  fallback answers. A provider opens no connection before its first request, so a session may open
  the main scene. A session consults only with the recorded fake (`Core.set_recorded_narrator`) or
  with no provider, and no script under `godot/tests/` calls `read_narrator`.
  - In `godot/tests/session_*.gd` the rule that a session tests is never all that keeps it from the HTTP
    provider. A session is also run with its rule broken, to see it red, and then that rule keeps
    nothing. So `session_travel_realms.gd`, `session_play.gd`, `session_save.gd`, `session_controls.gd`
    and, in the gate,
    `session_package.gd` ([ADR 0017](0017-release-package.md), D6) play in
    `godot/tests/fixtures/setting.toml`, which has no such file beside it, and
    `session_market_narrator.gd` consults only in a game that it made itself. `session_save.gd` also
    loads once beside a broken `narrator.toml` that it writes, which gives no provider.
  - The A12 session plays the demo's setting, so its game has the HTTP provider, and it presses the keys
    to walk, take, drop, wait, save and load. No rule that it tests leads to a consult, but a consult
    bound to one of those keys as well would send one. That is accepted for milestone 1 and left to
    review (#41, comment of 2026-12-25, 19:23; [verification.md](../verification.md#review)).
  - The B26 session (#326) plays the demo's setting in the same way. The keys that it presses are
    listed in [ADR 0015](0015-godot-binding-and-headless-tests.md), D8, and consulting is not one.
  - The line is cut (D8) and names the file without its path. A message can have the name of an unknown
    field, so what bounds it is the bound of the file, 64 KiB
    ([ADR 0013](0013-http-narrator-provider.md), D5), though escaping can make the name a few times
    as long as it is there. That is far more than the rows hold, and a path
    can fill them by itself. The cut line is enough for milestone 1: for a mistake in the text of the
    file it says in which line to look.
- **M7. The start stays as it was:** the main scene goes straight into the demo's game, the paged
  panel is closed, and nothing pauses. The A12 and B26 sessions rest on that (ADR 0015, D8).
- **M8. The guide** for the check of A15 is [milestone-1-playtest.md](../milestone-1-playtest.md). It has
  no command of its own and points to `README.md`, so that each command stands in one place.

## Pieces from a pack

`VISION.md` gives each visual piece an ID, "so that art made later, by people or by tools, replaces
it through a content pack without code changes". `godot/pieces.gd` does this. The research team made
the decisions of this section on 2026-12-24 (#190, D1 to D11 there). In it "run" means run on that
day with the pinned headless Godot on the aarch64 development host, by the research team, or by the
implementer of #190 where a point is marked so. What a person who makes a piece has to know is in
[docs/pieces.md](../pieces.md).

- **The place** is `<pack directory>/pieces/<ID>.glb`, outside the Godot project. The core ignores
  other files in a pack ([ADR 0004](0004-content-pack-format.md), D2), so it knows nothing of art,
  and a piece changes no save. Godot's importer does not see the file.
- **Which one wins.** For a kind such as `building/house`: `building/house.glb` from the last pack
  in load order that has one, then `building.glb` in the same way, then the boxes of the kit. So the
  more exact name wins over the later pack. Implementer: only for the kinds that the kit has. An
  entity that the binding calls `other` stays a plain box (D3).
- **Where the packs are** says `Core.pack_directories`. The client does not write down `packs/`: the
  setting says which packs there are.
- **Loading** is `GLTFDocument.append_from_buffer(bytes, "", state)` and `generate_scene`. The base
  path is always empty. With one, a `.glb` whose image names a `.tres` beside it ran the script in
  that file, and with an empty one every path to the outside was refused (run).
- **Our own check comes before Godot's parser,** because a pack may come from anyone and the parser
  does not survive a hostile file. Files of 1 to 2 KB made it crash (a `byteOffset` below 0, a node
  that is not there), go round for ever (a node in itself) or take 7.7 GB of memory (an accessor
  without a bufferView) (run). The check asks, and only for its last point does it read the data:
  1. at most 4 MiB; magic, version 2 and length right; one chunk of JSON, of at most 64 KiB, in
     plain ASCII, without a zero byte and without the escape `\u0000` (#223), and one of data, which
     is not empty; the two fill the file;
  2. at the top only `asset`, `scene`, `scenes`, `nodes`, `meshes`, `materials`, `accessors`,
     `bufferViews` and `buffers`; nowhere a key `uri`, `extensions`, `extras`, `sparse` or
     `targets`, nor one for a camera, a skin or a texture of a material. So a piece has plain colours
     only. No image comes back in milestone 2 ([ADR 0018](0018-assets-of-milestone-2.md), D5), and one
     that comes back later needs a limit on what it unpacks to;
  3. each list has only objects, and at most 1 scene, 1 buffer, 64 nodes, 64 meshes, 16 primitives
     in all, 8 materials, 512 accessors and 512 bufferViews. Implementer: nothing is nested more than
     16 deep (#219). A good file needs 7, and Godot logs an error when it makes a text of a value that
     is nested about 100 deep (run by the implementer of #219 on 2026-12-25);
  4. each bufferView lies in the data, and each accessor in its bufferView. Implementer: an accessor
     has 1 to 65,536 entries. All parts together have at most 65,536 corners and as many `indices`
     (#219);
  5. the one scene reaches every node exactly once;
  6. each entry of `indices` is a whole number and names a corner that is there.
- **Where our check ends.** `pieces.gd` lets through only what a piece of today needs, and refuses
  the rest by name. Beyond the limits of #190 it has a rule for each thing that crashed Godot's
  parser, kept it busy, filled the memory, made it log an error or gave a wrong picture in our
  trials: the bytes of the JSON, the type and range of each index, the length of each list of
  numbers, the kind and count of what a corner has, whole triangles, at most 65,536 entries in an
  accessor, at most 65,536 corners and as many `indices` in all parts together, how deep values are
  nested, and data that is not empty. What passes is read by Godot, and we do not check its result
  beyond the kinds of nodes and finite numbers. So we do not say that the parser is safe with every
  file. No tool watched its memory. A new fault gets a rule here, or the thing that has it leaves the
  format, whichever is less code. Images left for that reason: a PNG of 4 MB can unpack to 4 GB.
  The JSON has to be plain ASCII, although glTF allows every letter in UTF-8 (#223): the game shows no
  name of an object or a material, and a letter can still come as an escape such as `\u00e4`. Rejected:
  to decode the text and compare it with the bytes, because the decoding itself logs the error.
- **After the parser** the scene has only `Node3D` and `MeshInstance3D`, with finite transforms and
  finite boxes, or the file is refused. The box of a mesh hides a corner that is no number (run), so
  the client can show a file with one. The check of the repository's own pieces looks at each
  corner.
- **A file that is refused is not shown.** The client goes on to the next choice, the line `Pieces`
  has the first reason (D8), and the game goes on. The name of a key in the file and the name of a
  pack's directory are cut to 40 characters there, and have a `?` for each one that is not printable
  ASCII. The kind of an item is a plain name of at most 64 bytes already.
- **Links are refused** at `pieces`, at the directory below it and at the file, as ADR 0004, D2,
  does for records: Godot follows them (run).
- **Each file is read once for a game,** kept as a `PackedScene`, and instantiated for each entity, or module of a ship, that it shows.
  A new game or a load reads it anew. The game stops while it is read: at the start for the kinds
  near the player, and in play when the first entity of another kind, or ship with a module of
  another kind, comes near (read). It took 27 to 49 ms for a file near all of these limits: 4,184,048 bytes, 64 nodes, 65,536 corners and 65,535
  `indices` (run by the implementer of #219 on 2026-12-25, without a display and while other builds
  ran, so it can be less). There is no limit over all the files of a game. A pack with very many
  pieces can fill the memory, which is one more reason to install a pack only from somebody you trust
  ([ADR 0004](0004-content-pack-format.md), D2).
- **The corners stay** where the file has them: `IMPORT_FLAG_FORCE_DISABLE_MESH_COMPRESSION` turns
  off a compression that moves them (run).
- **The repository's own pieces** are checked by a client session, `godot/tests/session_pieces.gd`.
  It also asks for what the client does not: the box and the number of triangles of the kind, at least
  one triangle, and the `.json`. The gate runs every session, so its scripts did not change, and
  [docs/pieces.md](../pieces.md) has how to run the same file by hand. Rejected: a step of its own in
  `scripts/gate.sh`, and a checker in Rust, which would be a second reader of glTF.
- **How pieces are kept** ([docs/pieces.md](../pieces.md); research team, #203). Nobody keeps a list of
  them: what there is lies in the packs, and what is missing shows boxes. A piece is changed by a new
  file at the same path, and git has the old one. Its source is the script that makes it,
  `art/<pack>/<ID>.py`, outside `packs/`; a `.blend` is not kept, and a piece that was shaped by hand
  says so in its `inputs`.

## The binding's read side

What a script writes for each method that this part added. ADR 0015, D8, has the rule: each
argument is given as exactly that type. The methods of the ship and its flight (#302) are not
listed here: `crates/godot/src/ship.rs` documents them. Nor are those of the transport network
(D14), which `crates/godot/src/transport.rs` documents, or of the jumps (D15), which
`crates/godot/src/jump.rs` documents.

| Method | Arguments | Answer |
| --- | --- | --- |
| `region` | `body: String`, `position: PackedFloat64Array` | a `String`: the path ID, or empty if the place is in no region or the arguments are no place |
| `player_place` | `origin: PackedFloat64Array` | a `Vector3` |
| `nearby` | `radius: float`, `origin: PackedFloat64Array` | an `Array[Dictionary]`: `id` (`String`), `kind` (`String`), `place` (`Vector3`), for one with a direction `turn` (`Quaternion`), and for an animal `species` (`String`) |
| `species` | `body: String` | a `Dictionary` by the `species` of `nearby`, of `Dictionary`s: `body_plan` (`String`), `size` (`float`), `proportions` (`Vector3`), `colour` (`int`), or a `String` with the reason |
| `ground` | `origin: PackedFloat64Array`, `offsets: PackedFloat64Array` | a `PackedVector3Array`, empty if a place has no ground |
| `sky` | none | an `Array[Dictionary]`: `id` (`String`), `kind` (`String`), `direction` (`Vector3`), `angular_radius` (`float`) |
| `gravity` | none | a `float` |
| `pack_directories` | none | a `PackedStringArray`: the directory of each pack, in load order, as a path of the operating system |
| `entity_kinds` | none | a `PackedStringArray`: every kind that an entity of the setting can have, as the `kind` of `nearby`, the parts of animals ([ADR 0018](0018-assets-of-milestone-2.md), D11), and the module kinds (ADR 0018, D7) |
| `differences` | none | an `int`: how many differences the load found, 0 for a new game |
| `markets_near` | `radius: float` | an `Array[Dictionary]`: `id`, `name` of the site and `good` (`String`), `stock` and `price` (`int`) |
| `news` | none | a `Dictionary`: `market`, `name` of its site, `source` and `text` (`String`), `open` (`bool`); empty if the player never asked |
| `anomalies_in_reach` | none | a `PackedStringArray` of names |
| `destinations` | none | an `Array[Dictionary]`: `name` and `body` (`String`), `position` (`PackedFloat64Array`) |
| `condition` | none | a `Dictionary`: `health`, `ceiling`, `hunger`, `thirst`, `fatigue`, `oxygen`, `temperature`, `radiation` and `toxins` (`int`), `dead` (`bool`) |

- Implementer: all but `region`, `pack_directories`, `entity_kinds`, `differences`, `news` and `condition` are
  declared to give a `Variant`, because they give a `String` with the reason where there is no answer. That is the form
  of `Core.new_game`. The core says why for all of them but `player_place`; the binding does
  for an origin that is in no region of the player's body (but not aboard at a body without
  regions, D2), or too far away for a number. A script
  asks for the type that it wants (`is Array`, `is float`) and shows a `String` as the reason.
- `nearby` has the binding's first `float` argument. A script gives it a `float`, not an `int`
  variable (ADR 0015, D8). Godot loads and runs a script that gives the `int` variable (run by a
  reviewer of PR #165).
- What `player_place` gives goes into a `Variant` first, because a load can give a player who has
  no origin (D9). `_move_origin` lets the origin stay only for a `Vector3` that is near, and
  `_process` moves the camera only for a `Vector3`. `_nearest_in_reach` puts the answer straight
  into one, because `in_reach` has then answered for the same origin.
- After a panic such a query gives `null`. That is no answer of the right type, so the client
  goes on without one, and only the log has the panic. With a panic in `nearby`, `sky` and
  `gravity`, not committed, the entities, the discs and the light went, and the line of the
  gravity had `<null>` (run). With one in `player_place`, not committed, the game went on, the
  camera stayed where it was, and the origin went to the player on every frame. In
  `_nearest_in_reach` the `null` did not fit into the `Vector3`: that function ended with a
  `SCRIPT ERROR:`, and the line `In reach` had `<null>` (run for #40).
- Implementer: the entities and the bodies are dictionaries, though ADR 0015, D8, rejected one
  for the answer of a command. There it would have held one word. Here each has three to five
  parts, and another Godot class for them would end "one class, `Core`" (`CONTEXT.md`).

## The binding's acting side

`wait` and `teleport` are older: ADR 0015, D8.

| Method | Arguments | Answer |
| --- | --- | --- |
| `set_move_input` | `direction: Vector2`, `heading: float` | none |
| `jump` | none | none |
| `step` | none | a `String`: `ok`, or the reason |
| `take`, `drop` | `item: String` | a `String`: `ok`, or the reason |
| `attack` | `item: String`, empty for unarmed, `origin: PackedFloat64Array`, `heading: float`, `pitch: float` | a `String`: `ok`, or the reason |
| `throw` | `item: String`, `heading: float`, `pitch: float` | a `String`: `ok`, or the reason |
| `take_outcomes` | none | an `Array[Dictionary]`: `outcome` (`hit`, `killed` or `hurt`), `id` and `what` (`String`), oldest first |
| `in_reach` | `origin: PackedFloat64Array` | as `nearby` |
| `carried` | none | an `Array[Dictionary]`: `id` and `kind` (`String`), in the order of the IDs |
| `turn` | `from: PackedFloat64Array`, `to: PackedFloat64Array` | a `float`, in radians |
| `consult` | `market: String` | a `String`: `ok`, or the reason |
| `use_anomaly` | none | a `String`: `ok`, or the reason |
| `use_item` | `item: String` | a `String`: `ok`, or the reason |
| `sleep` | `units: int` | a `String`: `ok`, or the reason |
| `pump` | none | a `String`: `ok` |
| `read_narrator` | `setting: String` | a `String`: `ok`, also without a file, or the reason |
| `set_recorded_narrator` | `transcript: String` | a `String`: `ok`, or the reason |
| `save` | `path: String` | a `String`: `ok`, or the reason |
| `load`, static | `setting: String`, `path: String` | a `Core`, or a `String` with the reason |

- `set_move_input` and `jump` are input and no commands: nothing refuses them, so they give no
  answer, and only the log shows a panic in them.
- `in_reach`, `carried` and `turn` are declared to give a `Variant`, as the queries of the read
  side are, with a `String` for the reason. `turn` uses `libm::atan2`, not std's, because the
  heading goes into the core (AGENTS.md, rule 4).
- `save` answers as a command does, but it is none: it changes nothing in the game and logs no
  fact (read: it takes `&self`). `load` has the form of `Core.new_game`. Both take paths of the
  operating system. A reason from the file system starts with "the save was not written: " or
  "the save was not read: ", and one of the core is as the core gives it.
- With a panic in `step`, `wait` or `take`, not committed, the game stopped as K4 says, and no
  step followed in that frame. With one in `carried` or `in_reach` the game went on, and the line
  had `<null>`. With one in `set_move_input` the player stood still, and the game went on (run).
- With a panic in `save`, not committed, the game stopped as K4 says. With one in `load` the
  running game went on, and `Refused` had the client's words for a `null` (P2), because `load` is
  static and does not touch that game (run for #40).

## How it is tested

`godot/tests/session_world.gd` plays the player with `wait` and `teleport` on the scene's own
game. It compares the scene with the binding, and the binding with places that the session works
out itself in GDScript from the axes of [ADR 0007](0007-frames-and-celestial-motion.md), D1. A
headless Godot gives back the arrays of a mesh that a script built (run), so the session compares
the vertices themselves, where their node puts them. It also checks that the camera draws the
ground, each piece and each disc: they are visible in the tree and on a layer of the camera. What
only a frame shows is written with `.claude/skills/verify/SKILL.md`.

`godot/tests/session_play.gd` plays the same game twice, with events of a pad and then with those
of the keys, and checks what the core then says. It holds the one key and the one control of each
action against its tables, so an action without a control on a pad fails it. It holds the events of
`ui_accept` and `ui_cancel` too, because `README.md` names them.
`session_world.gd` stops the scene's live steps, so that it can compare exactly.
`godot/tests/session_ship_turn.gd` holds which way the node of the ship is turned
([ADR 0018](0018-assets-of-milestone-2.md), D10). `godot/tests/session_space.gd` plays the player
aboard, in the setting `godot/tests/fixtures/ship/`, and holds D11. `godot/tests/session_flight.gd`
flies by every key and pad control of flight and holds D12. `godot/tests/session_take_off.gd` takes
off and lands by the client's controls, by key and by pad, and holds D13.
`godot/tests/session_ride.gd` buys, boards, rides and skips by those controls, and holds D14.
`godot/tests/session_jump.gd` jumps by those controls, and holds D15.
`godot/tests/session_refit.gd` changes modules by those controls, and holds D16.
`godot/tests/session_combat.gd` fights by key and by pad, and holds D17.
`godot/tests/session_wildlife.gd` holds the nodes of animals
([ADR 0018](0018-assets-of-milestone-2.md), D11), and `godot/tests/session_ship_pieces.gd` that of the
ship (ADR 0018, D2). `godot/tests/session_transport_view.gd` holds the vehicles and the marks of stops
and landing places (ADR 0018, D12).

`godot/tests/session_controls.gd` holds the actions of each mode in D8, that within one mode no control
belongs to two of them but for the one exception, that an action of another mode does not count, and
the rules of a change of mode, and that the
readout panel of D10 fits in the window beside the paged panel and the overlay.

`godot/tests/session_pieces.gd` checks the pieces of every pack in `packs/` against
[docs/pieces.md](../pieces.md), and proves the loader and its own rules with files that it makes itself:
for each rule of the check in [Pieces from a pack](#pieces-from-a-pack), a file that breaks it, and
the reason that the client then gives. It has no file that makes another class of node, because the
check lets nothing through that would. Then it holds a row of all pieces for its last frames, and
prints which file the client shows for each kind ([docs/pieces.md](../pieces.md), "What there is and
what is missing"). The fronts stand in one line, or a large piece would hide what stands beside it from the
camera. The session checks the row by numbers. Whether the picture is right, only somebody who looks at
it can say.

`godot/tests/session_save.gd` saves and loads with the keys, and once with a pad, loads the save
before the last one from its page, and also gives the scene saves of games that it made itself: of
another seed, of a player too far away, and of one in no region.
`godot/tests/acceptance/a12_client_session.gd` is the acceptance test of A12: it plays the main
scene from the start with the keys alone, saves twice, loads in a scene made anew, and puts the
first save back. `godot/tests/acceptance/b26_own_ship.gd` is that of B26 (#326): with the keys
alone it takes the demo's ship to the moon and back and changes one of its modules.

`session_residents.gd`, `session_market_narrator.gd` and `session_travel_realms.gd` came with #41 and
check M1 to M6, but for what [Not verified](#not-verified) names. The second one plays in settings
that it writes itself, with copies of the demo's packs, so that no `narrator.toml` but its own is
beside them.

## Considered options

- **A Godot build with 64-bit vectors (rejected).** `VISION.md` wants the standard build.
- **The origin in the binding (rejected).** It would be a second state beside the game.
- **Fewer calls of `nearby` and `sky` (`nearby` taken, #384; `sky` not needed).** A drawn frame
  asks what is near five times, for 200, 250, 3, 60 and 5 m. The binding now asks the core once for
  them: at the first question after a change of the game it asks for 250 m, keeps the answer until
  the next change and takes the narrower ones from it (`Game` in `crates/godot/src/shared.rs`,
  whose tests hold it). A wider question goes to the core as it is, and so does every question where
  250 m are refused (D3). That a narrower answer so taken is the core's own rests on a law of
  `Core::nearby`, which the tests of `crates/core/tests/nearby.rs` hold. Why: the five are most
  of the frame. Nothing was rendered: a release build, headless, on one aarch64 core, seed 7,
  before at `main` 235081c and after at 1232932, medians of 600, two rounds. The port is the site
  of `port-1` of the demo's planet. At those commits that planet got no vehicle of a generated
  line (#413), so none is near in these frames.

  | before → after, in us | start, 11 within 250 m | settlement, 85 within 250 m | port, 70 within 250 m |
  | :--- | ---: | ---: | ---: |
  | whole engine frame | 1,479 to 1,481 → 388 to 390 | 2,419 to 2,427 → 790 to 793 | 2,303 to 2,307 → 726 to 733 |
  | `_process` | 1,450 to 1,452 → 362 | 2,373 to 2,375 → 742 to 745 | 2,257 to 2,261 → 681 to 683 |
  | the five queries of a frame | 1,390 to 1,392 → 310 to 311 | 2,250 to 2,252 → 626 | 2,149 to 2,152 → 580 |
  | `in_reach` alone after a change | 267 to 268 → 279 to 280 | 407 to 410 → 413 to 414 | 394 to 395 → 403 to 404 |

  The last row is the cost: a narrow question that is the first after a change, such as that of the
  take key, now reads 250 m. Rejected: keeping the widest radius asked, as one very wide question
  would widen every later one, or would need a second radius to forget it.
- **A shader for the sky (rejected).** Balls and one colour do it, and a wrong shader fails only
  when it is loaded.

## Consequences

- The camera's up is that of the middle of the region, not of the player's own place. ADR 0007,
  D4, has how much that can be.
- `VISION.md` says that the client dehydrates objects back into the core when they leave. Here
  nothing is written back, because a node holds nothing that the core does not have. The research
  team reads the two as one (#158): the client changes game state only through the core's API
  (`VISION.md`, A13), by commands and live steps ([ADR 0005](0005-core-api-facts-and-state.md), D1),
  so what goes back into the core is nothing new.
- The camera moves 60 times a second, also on a display that draws more often.
- The piece of an entity without a direction stands along the axes of the origin's region. So when
  the origin goes to another region each such piece turns on its place by the angle that
  the heading turns by (K1): about 27 degrees at one edge next to a pole of the demo's planet
  (seen), more than 1 degree only within about 200 km of a pole, and at most 4.5e-5 radians at
  the edges of the region of the start (worked out). The core lays the buildings of a site out
  along axes of the site's own. A direction for a building would end this for buildings; none has
  one yet ([ADR 0018](0018-assets-of-milestone-2.md), D10), and nothing in the demo brings the
  player near a pole.

## Not verified

- The client with a graphics card, and on a machine with a display: every frame that we looked at was
  drawn by a software renderer in a container. On a Mac it ran in a window and saved screenshots
  (2026-12-24, the owner's report), which does not say what they show or what drew them.
- How long a frame takes with something drawn, or with more entities near than the 85 of
  "Fewer calls of `nearby` and `sky`".
- Whether the panel of D10 is easy to read: the owner's to judge on a display (#296).
- The panel of D10 with a kind of item whose name is so long that its line wraps.
- Whether the brightness of the lamp (D5) is pleasant: the owner's to judge on a display (#287).
  It was looked at only in frames of a software renderer.
- That the main scene's own game has the HTTP provider beside a good `narrator.toml`: read, in
  `_read_narrator` of `godot/main.gd`. Sessions open the main scene beside the demo's, and none looks
  which provider it has.
  - What `read_narrator` sets with a file, without one and beside a broken one is held by the Rust
    tests at the end of `crates/godot/src/lib.rs` ([ADR 0015](0015-godot-binding-and-headless-tests.md),
    D7). The one with a file can miss a provider that was dropped and not set, if its thread takes more
    than 0.5 s to end.
  - That the main scene calls it at its start and after a load, and shows its answer, is held by
    `_start_beside_a_broken_file` and `_load_beside_a_broken_file` in
    `godot/tests/session_market_narrator.gd`, and after a load from the page of the saves by
    `_load_the_earlier_save_beside_a_broken_narrator_file` in `godot/tests/session_save.gd`.
- How the lines `News`, `Anomaly`, `Loaded` and `Narrator`, and the second realm look: no frame of
  them was looked at for #41. Sessions read the texts of the lines, the size of the panel and
  that no light and no disc is there. A resident and the line `Market` were seen in frames, and the
  panel with its travel page and a readout panel of `session_controls.gd` in one for #279, and with
  its page of the saves for #288.
- That the travel page has no answer where the core refuses the places (read, `fill` in
  `godot/travel.gd`): no session brings the core to refuse them. That the panel stays closed where no
  page has an answer, `session_travel_realms.gd` holds with a page of its own. In the client the page
  of the saves always has its line (`_open_with_the_saves_alone` in `godot/tests/session_save.gd`
  opens the panel with that page alone), so the panel opens there, and the earlier save can still be
  loaded (read).
- What a crash between the steps of a save leaves (D9): read, no session ends the client there.
- That the overlay fits (D8) with other fonts than those of the Linux host, such as those of a Mac. With
  the fonts of that host it has 4 px to spare.
- That the titles of eight pages fit (M4) with other fonts than those they were measured with.
- How the overlay looks with several faults at once. Its last lines can then be below the window.
- A piece from a pack on a Mac, with a graphics card, or in an exported client.
- Whether Godot's parser reads outside its memory without a crash, for a file that the check lets
  through: no tool that watches memory was used.
- That the scene gives no command that changes nothing, such as a wait of 0: of the fact log the
  binding gives only the last consult and its outcome (`Core.news`, M3), so no session sees one. The
  scripts give a command only for a key or its control on a pad (read).
- A real pad: that Godot knows it and by which numbers, and that it does nothing while another
  program has the focus. A session makes the events itself, and those do not pass the filter for
  the focus.
- How the keys, a pad, the walk and the stop at a move of the origin feel to a person (A15).
- How flight feels with a real controller (#317, A5: the owner's to judge).
- How space looks on a display (#311, A5: the owner's to judge), and the globe with a graphics
  card.
- How the cover, the page of the landing and the mark look and feel on a display, and with a real
  pad (#320).
- How the page of the trips and the panel of a ride look on a display and feel with a real pad
  (#306).
- How the page of the jumps looks on a display and feels with a real pad (#321).
- How the page of the ship looks on a display and feels with a real pad (#326).
- How a fight looks on a display, and how the aim and the throw feel with a real pad (#323, A6: the
  owner's to judge).
