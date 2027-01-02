# The Godot binding, and how the client is tested headless

`VISION.md` binds the core to Godot through gdext and leaves open which version, and how
the client is tested. We use gdext 0.5.6 at the 4.7 API level in one small crate, and the
gate runs scripted sessions of the project in the pinned headless Godot. Godot's exit code
does not show every failure, so a session passes only if its log holds no error and has once
the line that the session prints when all its checks held.

The research team made decisions D1 to D9 on 2026-12-22 and 2026-12-23 under AGENTS.md rule
12 (#39 and its comments, and #120), and ruled what #134 added to D5 and D8 on 2026-12-24
(#134 and its comments). The points marked "implementer" were settled while building it.
The numbers D1 to D9 are this ADR's own, not those of #39. "Run" means run by the research
team on 2026-12-22, in a scratch project with the pinned Godot and gdext 0.5.6, before this
code was there, and not run again. "Read" means read, not run. "Seen" means run by the
implementer on the branch of #39. In what #120 added to D5 and D8, "run" means run by the
implementer of #120 on 2026-12-23, with panics put into the binding and not committed. In
what #134 added, it means run by the implementer of #134.

## Decisions

- **D1. Binding.** `godot = "=0.5.6"` with the feature `api-4-7`, in `crates/godot`, a
  `cdylib`. On 2026-12-23 it was the newest version on crates.io, and no published version
  had a feature for the 4.8 API (read: the crates.io API and index). gdext's main branch
  has `api-4-8` since 2026-12-20, not released (read). The library loads and runs in Godot
  4.8-stable (seen). What it costs: classes and methods that are new in 4.8 have no typed
  binding. We move to `api-4-8` when a release has it: the pin in the root `Cargo.toml`,
  `Cargo.lock` and this ADR. The root pin fixes `godot` only; `Cargo.lock` holds the crates
  under it, such as `gdextension-api` at 0.5.2.
  - The crate has no build script (ADR 0002, D13), and so no `cfg` for the API level.
  - gdext asks for a Godot binary only under `api-custom`, which we do not use (read:
    `godot-bindings` 0.5.6).
- **D2. Project.** The Godot project is `godot/`. `godot/palimpsest.gdextension` names the
  library in cargo's output, `target/<triple>/<profile>/`. The lines for x86_64 are there,
  but no step builds or loads that library. Git ignores `godot/.godot/`, where Godot keeps
  what it can make again. The `.uid` files that Godot writes are committed.
  - macOS (decided by the research team on 2026-12-24, #189): the lines `macos.debug.arm64` and
    `macos.release.arm64` name the library that a Mac with Apple silicon builds for itself.
    There is no line without an architecture: on an Intel Mac it would pick the arm64 library.
    The client opens there in the same Godot, 4.8-stable, from
    `https://github.com/godotengine/godot/releases/download/4.8-stable/Godot_v4.8-stable_macos.arm64.zip`,
    SHA-256 `dfeed8673bc0795672fd895cec7ec0b0a7fe11185b1bff75cfe9883af6f1868a`, which is also what
    Homebrew's cask `godot` gave on 2026-12-24.
    [docs/mac.md](../mac.md) has the commands. There is no script for them, because nobody here
    could run it, and `scripts/` stays for aarch64 Linux only. The release package has no macOS part
    (#189): an app that others download needs Apple's notarization, and so a paid developer account,
    which is the owner's to decide.
- **D3. Install.** `scripts/ci-install.sh` puts the official build that AGENTS.md pins at
  `$HOME/.cache/palimpsest/godot/godot`, by the same swap and lock as the other installs
  (ADR 0002, D9). It checks the SHA-256 of the archive before it unpacks it. With another
  hash in the script it stopped there: a machine without Godot got none, and one that had it
  kept what it had (both seen).
- **D4. The runner,** `scripts/godot-session.sh <res:// path of a session script>`.
  - It checks its argument, then Godot's version, before it builds anything.
  - It builds the library with `--target` and `--target-dir` on the command line, where
    they win over the environment. With both removed and `CARGO_TARGET_DIR` set, a broken
    binding passed, because Godot loaded the library of an earlier build (seen).
  - It writes the extension's path to `godot/.godot/extension_list.cfg` before the import.
    Without that file the import crashed with exit code 134: in each of 3 runs of a project
    that was never imported, and in each of 3 of one that was. With it, neither crashed
    (seen). It is an open bug of the engine, Godot issue 111645 (read).
  - It imports the project and then runs the session with `--fixed-fps 60`, each for at
    most 120 s, and judges both. Without `--fixed-fps` the length of a frame varied from
    run to run (run). A case pins the option: `frame_rate.gd` exits with 60 if both of its
    frames are exactly 1/60 s long, and else with 1. It does not pass, so that the judge
    sessions stay red but for the two that `docs/verification.md` names. The implementer of
    #124 saw 6 frames of exactly `1.0 / 60` with the option, and without it, in three runs, a
    first frame of 0.00833 s and then frames of 0.000005 to 0.0044 s. With the option Godot
    sets the step to `1.0 / fixed_fps` and does not use the clock for it (read:
    `main_timer_sync.cpp` at tag `4.8-stable`, for the project's 60 physics ticks a second
    and a time scale of 1). If either of the two changes, look at the case again.
  - Godot runs with a home directory of its own, which the runner removes. Every worktree
    would share the user's.
  - It takes a lock before it builds and holds it to the end, because all runs in a
    worktree share `godot/.godot/`. A process that a session starts and leaves running keeps
    the lock after that, until it ends (seen).
  - No option, and no variable of its own, changes what it runs or how it judges.
- **D5. The judge.** The import and the session each pass only if Godot exits with 0 in
  time and the log has none of the texts `ERROR:`, `Error loading extension`,
  `leaked at exit` and `Unicode parsing error`, anywhere in a line. The log of the session must
  also have the line `SESSION-OK` once. The exit code is not enough:
  - a script error in a function that a frame calls, and then `quit(0)`, exits with 0
    (seen). An error in `_initialize` itself, before its `quit`, aborted that function, and
    the session ran into the limit of 120 s (seen);
  - gdext catches a Rust panic in a bound method and logs it as a line
    `ERROR: [panic ...]`. What the script does next depends on how it made the call. Both
    forms were run with a panic in `wait`, by a reviewer of #115 and then by the implementer
    (seen):
    - Through a local variable of static type `Core`, the script got the default value of
      the return type and went on. The session printed the line and exited with 0, and the
      `ERROR:` line failed it.
    - Through a `Variant`, or chained on `Core.new_game(...)`, Godot also logged
      `SCRIPT ERROR: Bug: Invalid call error code 1337.` and aborted the function that made
      the call. That function was the one that quits, so the session did not end, and the
      limit failed it. Such a panic can take 120 s to show red. With the call in a function
      that `_initialize` calls, `_initialize` went on to print the line and quit, and the
      logged lines failed the session (this one by the implementer only).

    So the default value of a command's answer, an empty `String`, does not read as done
    (D8). The implementer of #120 tried it with panics put into the binding, not committed,
    and saw:
    - After a panic in `wait`, a variable that held `ok` from the wait before was empty. So
      it was with the game in a local variable, in a member of the script, which extends
      `SceneTree`, and in a member of a node that was not in the scene tree. An answer that
      was compared with `"ok"` and never stored was not equal to it.
    - After a panic in `new_game`, a `Variant` that held a game was `null`.
    - After a panic in `time`, a variable that held 776 from the call before still held 776.
    - A call chained on a function with the return type `Core`, and one on a cast
      `as Core`, went on: `wait` gave an empty answer and `player_position` an empty array.
      Chained on a function with no return type, it aborted the function that made the
      call.
    - With an argument of no static type (`var units = 13`, or an element of an `Array`), or
      of another type than the method declares (a `float` variable for the units; an `Array`
      literal or an `Array[float]` variable for the coordinates; a `StringName` variable for
      the path ID), a panic aborted the function that made the call, as through a
      `Variant`. So it did through a `Variant` after an `is Core` check. A literal `13.0`
      for the units went on. So did a `const` of type `int` for the units, and the result of
      a method (`place.slice(1)`) for the coordinates.
    - The reason why there is no game, assigned to a variable of static type `Core`, aborted
      the function with a `SCRIPT ERROR:`. Returned from a function with the return type
      `Core`, it logged a `SCRIPT ERROR:` too, and the caller went on with `null`. A `null`
      after a panic went into such a variable without an error, and the next call on it
      aborted the function with a `SCRIPT ERROR:`.

    The implementer of #134 ran more forms, with a panic in `wait`:
    - A negative literal (`core.wait(-1)`) went on, with an empty answer.
    - These aborted the function that made the call: a call on a variable with no static
      type, which had taken the game from a function with the return type `Core`; one on a
      parameter with no static type; a call by name (`core.call("wait", 1)`); and one through
      a `Callable` (`core.wait.call(1)`).

    No session panics on purpose, so all of this is tried again when the pin of gdext
    changes.

  Until #124 the judge looked for `ERROR:`, `SCRIPT ERROR:` and `USER ERROR:` at the start
  of a line only. But a session can leave a line unfinished. The implementer of #124 saw a
  `push_error` after `printraw("progress ")` logged as `progress ERROR: ...`, and that
  session passed. Now the text counts anywhere, so:
  - `ERROR:` also finds `SCRIPT ERROR:`, `USER ERROR:` and `SHADER ERROR:`. A headless Godot
    does log the last one: when a `ShaderMaterial` was given a shader with invalid code, it
    logged a line `SHADER ERROR: ...` and a line `ERROR: Shader compilation failed.` (seen by
    the implementer of #124);
  - a session may not print one of these texts itself, whatever it means by it.

  `ERROR:` has three red sessions in `godot/tests/judge/`: at the start of a line, in
  `SCRIPT ERROR:`, and after other text. `Unicode parsing error` has no `ERROR:` before it (#223),
  and has a red session of its own. `Error loading extension` and `leaked at exit` have none.

  A session ends by `quit`, never by `--quit-after`, which exits with 0 whatever happened
  (run).

  `scripts/release.sh` uses this judge too ([ADR 0017](0017-release-package.md), D5).
- **D6. The gate** runs every `godot/tests/session_*.gd` through the runner, and asks again
  for the line `SESSION-OK` once, so that an empty runner does not pass. No session at all
  fails. The acceptance sessions have a step of their own, which takes every `.gd` file in
  `godot/tests/acceptance/` in the same way (research team, #266). So a later session of either
  kind needs no change under `scripts/`, and helpers do not live in that directory. The step does
  not notice an acceptance session that is removed while another stays: that is left to review.
  `docs/verification.md`, "Skipped is not passed", says how this is proven and what else it leaves
  to review.
- **D7. The binding is tested in a headless session, but for four questions.** Under plain
  `cargo test`, a test that touches a Godot type panics or aborts the test binary (run).
  - One exception (research team, #249): which provider the game of a setting gets is held by the
    Rust tests at the end of `crates/godot/src/lib.rs`. A session is kept from the HTTP provider
    ([ADR 0016](0016-client-rendering-and-floating-origin.md), M6), and a Rust test that sends no
    request is not. It calls a function that takes no Godot type.
  - The other (#392): that a FIFO in the place of a file of a save makes nothing wait is held by
    the Rust tests at the end of `crates/godot/src/save.rs`, which give each case a time limit.
    They call functions that take no Godot type.
  - The third (#384): that what the binding keeps of `nearby` answers as the core does is held by
    the Rust tests at the end of `crates/godot/src/shared.rs`. They use a type that takes no Godot
    type.
  - The fourth (#323): how the binding turns the aim of an attack (ADR 0016, D17) is held by the
    Rust test at the end of `crates/godot/src/combat.rs`, also straight up and down. It checks the
    turned heading and pitch against its own copy of `Live::aim` of the core, not that an attack
    goes that way. It calls a function that takes no Godot type.
- **D8. The binding's shape.** One Godot class, `Core`, which owns one game. Each method
  calls the core's public API and converts values. Beside the game it keeps only how many differences
  the load that made it found ([ADR 0016](0016-client-rendering-and-floating-origin.md), D9),
  and, until the game next changes, what is near the player (ADR 0016, "Fewer calls of `nearby`
  and `sky`"), and, until the client takes it, what the steps told of a fight (ADR 0016, D17).
  GDScript keeps none that a save needs (AGENTS.md, rule 2). How a script tells that a call worked,
  and how it holds the game, are decisions of the research team (#120), made before an
  acceptance test rests on them, and so are the four warnings set to error and what they leave
  to review (#134). The rest is by the implementer, as first choices: only scripts under
  `godot/` call the binding, so a later client Issue can change a method together with its
  callers, but for what the acceptance sessions use, which the next two points list.
  - **The contract of the A12 session.** `godot/tests/acceptance/a12_client_session.gd` is an
    acceptance test, so once it is on main it changes only by the owner's decision, and in two
    PRs. A change to something in this list needs both too (AGENTS.md, rule 10;
    `docs/verification.md`, "Changing an acceptance test on main"). What the list does not name,
    such as one more key in an answer, stays free. The list takes no method that a later Issue
    adds (#302): each module under `crates/godot/src/` documents its own.
    - The main scene that the project names (`application/run/main_scene`), and its property
      `core`. The scene can be freed and made anew. Each time it has a game in `core` by the
      first physics frame, with no key pressed. A load may put another `Core` there.
    - The actions `move_forward`, `move_back`, `take`, `drop`, `wait`, `save` and `load`. Each
      has a key event of its own. A key held for 10 physics frames counts as one press and is
      done by then, with no question to the player. A walk of 60 physics frames goes more than
      1 m, `move_back` goes back towards where `move_forward` came from, and with no key the
      player stands. `take` takes one item, and after a `drop`, a `wait` and a `save`, with no
      walk between them, it takes that item again. `drop` puts one item down within 0.5 m of the
      player. `wait` passes more than a minute of the game, and the live steps of 10 physics
      frames pass less.
    - Of `Core`: `new_game` with a path and a seed, which gives a `Core`; the constant `SECOND`,
      in the units of `time`; `time`, an `int`; `player_body`, a `String`; `player_position`, a
      `PackedFloat64Array`, which the next three take as the origin; `player_place`, a `Vector3`
      in metres from that origin; `in_reach`, of which only counts whether it is empty; `nearby`
      with a radius in metres as a `float`; and `carried`. The last three give an
      `Array[Dictionary]`. The session reads `id`, a `String`, in the answers of `nearby` and
      `carried`, and `place`, a `Vector3`, in those of `nearby`. An item that is carried is not in
      `nearby`. A load gives `carried` in the order that it had at the save.
    - The setting at `res://../settings/demo/setting.toml`. A game of it starts on the same body
      as that of the main scene. An item lies within the core's reach of the start, and the player
      can walk some metres forward and back from there.
    - A save is made of files under `user://` that are not hidden. After another save, a load
      gives the later one. A load reads the files again, also in a scene made anew, and gives the
      game as it was at the save. So whoever puts back the files of an older save loads that one.
      The session does not start if there is a directory `user://saves`, so nothing makes one
      before it.
  - **The contract of the B26 session** (#326). `godot/tests/acceptance/b26_own_ship.gd` is an
    acceptance test too, and what it uses changes as the list above does. It relies on:
    - The main scene and its property `core`, the demo's setting, and no directory `user://saves`,
      as above.
    - The actions `look_left`, `look_right`, `move_forward`, `move_back`, `take_off`, `ascend`,
      `land`, `panel`, `page_right`, `ui_down`, `ui_accept`, `ui_cancel`, `save` and `load`, each
      with a key event of its own, and none of them consults the narrator. A key held for 4 physics
      frames counts as one press.
    - On foot the camera of the window looks where `move_forward` goes, and the keys of looking turn
      it. Aboard, `ascend` raises the ship by 100 m within 1,200 physics frames.
    - After a take-off, a landing or a jump the game time goes on again within 600 physics frames.
    - The panel: while it is open, the one `ItemList` of the scene that is seen is its page, and the
      name of that node is the page's title. It opens on a page left of "Jump" and "Ship", with the
      mark on the first row, and `page_right` reaches both. `ui_down` moves the mark down a row,
      `ui_accept` chooses and `ui_cancel` closes. Aboard, `land` opens the page of the landing with
      the mark on the first site. Choosing a body on "Jump" jumps there, and choosing a site lands.
      Choosing a bay on "Ship" leaves the panel open on that page, with the module kinds for the bay
      and the mark on the first row.
    - A landing leaves the player on foot, by the ship, where a refit is allowed. The key of `save`
      has the save written within 5 physics frames, and that of `load` has it loaded within 10.
    - The rows, by how they start or end. On "Jump" that of a body starts with its name and a comma.
      On the page of the landing that of a named site starts with its name. On "Ship" that of a
      filled bay starts with `Bay ` and ends with `: ` and the module's name, and that of a module
      kind starts with its name and a comma.
    - Of `Core`: `new_game`; `time`; `player_body`; `player_position`, taken as the origin by
      `player_place`, `nearby` and `flight`; in the answer of `nearby` the `kind` `ship` and
      `place`; `at_ship` and `aboard`, a `bool`; of `ship` the `id`, `body`, `site`, `position`,
      `modules`, `fuel` and the `name` of each entry of `layout`; `money`; of `system_bodies`, with
      an empty text, the `id`, `name` and `kind`; of `landing_sites` the `id` and `name`; and of
      `flight` the `height`.
    - The demo: the ship is not at the player's start. It is within 200 m of it, and a walk of more
      than 10 m, though the ship is reached from 15 m, and of at most 1,800 physics frames, turning
      included, with nothing in the straight way. The planet is "Tannerow", its moon
      "Pellerby" and of the kind `moon`. The ship can jump to the moon and back. Where it arrives at
      the moon there is a site to land at and to take off from. Where it arrives back, a settlement
      with a name that starts with "Gantry Nine" is offered (with the demo's second pack it is
      "Gantry Nine Depot"). The ship has one "Engine", a "Heavy engine" costs more than it, the
      player can pay for that one in its place, and the change back is allowed. After the landing at
      the settlement, 60 physics frames of `move_back` move the player more than 1 m.
    - It picks the bodies, the settlement and the modules by these names, and the site on the moon
      as the first row. It names no generated ID.
    - It asks nothing of the events of a step, of which pages the panel has besides, of the time
      that a take-off, a landing or a jump takes, or of the player's condition.
  - There is no `Core` without a game: `Core.new_game` gives a game, or the reason why
    none starts as a `String`. It worked only if the result `is Core`. A script never tests
    that it is not a `String`: after a panic it is `null` (D5). The same holds for
    `Core.load`, which takes the path of the setting and that of the save. GDScript has a
    function `load` of its own, and takes `Core.load` as the static method (run for #40).
  - `save` and `load` also write and read the file of a save
    ([ADR 0016](0016-client-rendering-and-floating-origin.md), D9). `read_narrator` reads the
    `narrator.toml` beside a setting and sets the HTTP provider, and `set_recorded_narrator` reads a
    transcript for the recorded fake (M6 there). `new_game` and `load` set none. Every other method
    only calls the core, or takes what is kept of it, and converts values, but for the queries that
    put an answer together from several calls or from the fact log. What those choose is decided in
    ADR 0016, M2 to M4.
  - A command answers `"ok"` if it was done, and else the reason, and then it changed
    nothing. An empty answer means that the call failed inside the binding, by a panic that
    gdext caught, and does not say whether anything changed. A script tests `== "ok"` and
    treats everything else as not done. A command does not log an error, because a refused
    one is no fault of the program.
  - After an empty answer a script does not play on with that game and does not save it: the
    state may hold a change without its fact, and a save of it may not load (read, not run).
    After a `null` from `new_game` there is no game. A `null` from `load` leaves the running
    game alone, because `load` is static, and that game goes on.
  - A query (`time`, `player_body`, `player_position`) promises no value that means failed.
    Its panic shows in the `ERROR:` line of the log. We accept that: the binding has no
    `last_error()` and keeps no state for errors. The queries that show the world can also
    have no answer. They then give the reason, but for two cases: `region` gives an empty text
    for a place in no region or for arguments that are no place, and `ground` an empty array
    where there is no ground ([ADR 0016](0016-client-rendering-and-floating-origin.md), "The
    binding's read side").
  - The pattern is in `godot/main.gd`, the script of the main scene, which the gate loads.
    `start` takes what `Core.new_game` or `Core.load` gave. If it `is Core`, it goes into `core`,
    a member of static type `Core`. Else `_stop` shows the reason, or the words of `_why_none` if
    there is none. `check_answer` takes the answer of a command, an attack, a throw, a step or a
    save, and an empty one ends the game. `_stop` shows a text and stops the frames of the scene,
    so that no later frame calls the game. After an empty answer, the rest of its frame asks the
    game nothing but queries (read): a page of the panel that opens again before the answer is
    checked asks its own, as `godot/trips_page.gd` does, and `godot/main.gd` asks for the mode
    after the panel.
    The client gives a command only for the player's input: one that the player did not give
    logs a fact that names the player as its cause, though the player decided nothing
    (AGENTS.md rule 8; [ADR 0005](0005-core-api-facts-and-state.md), D5). A wait of 0 is no way
    round that: in a new game it is a `Waited` in the log (ADR 0005, D3; read, not run). The next
    points say why the rest is so.
  - A script calls a game through an expression of static type `Core`: a variable of that
    type, or a function with the return type `Core`. `Core.new_game` is no such function:
    it is declared to give a `Variant`, a game or the reason, so a call chained on it is a
    call through a `Variant`. In every call the script gives each argument as the type that
    the method declares: an `int` for the units of a wait and for the seed, a `String` for
    the path of a setting or a save and for a path ID, a `PackedFloat64Array` for the
    coordinates, a `float` for the radius of `nearby` and for a heading. For an `int`, a
    `String` or a `PackedFloat64Array`, a variable of static type `float`, `StringName` or
    `Array[float]`, or an `Array` literal, is not that type, and for a `float` an `int`
    variable is not, though the call still reaches the method.
  - The runs of this point were made before `godot/project.godot` had the four warnings as
    errors (below). With them Godot does not load a script that calls through a `Variant`,
    gives an argument of no static type, or gives a `float` for an `int`, the literal
    `13.0` included; the other forms still load, and do after a panic what is said here.
    After a panic in a call of that form the script went on: a command's answer was empty
    and `player_position` gave an empty array (D5 says what `time` leaves). A call through
    a `Variant`, or with an argument of no static type or of another type, aborted the
    function that made it, and a session can then take 120 s to show red (D5). One form
    went on against this, a literal `13.0` for the units; a script does not rest on it,
    because an `Array` literal for the coordinates aborted. All of these were run (D5).
    Read, not run, in Godot's source at tag `4.8-stable`: `gdscript_compiler.cpp`
    (`_can_use_validate_call`, `_is_exact_type`) takes the call that cannot report an error
    only if the game has a static type and each argument has exactly the type that the
    method declares; `gdscript_analyzer.cpp` (`validate_call_arg`) first converts a constant
    argument to that type, which by reading is why the literal `13.0` went on; the abort is
    in `gdscript_vm.cpp` (`OPCODE_CALL`, `OPCODE_CALL_METHOD_BIND`), under `DEBUG_ENABLED`,
    so a build without it goes on instead, and a release export is such a build
    ([ADR 0017](0017-release-package.md), D6). For `Core.new_game` with an argument of another
    type the break in
    `gdscript_vm.cpp` (`OPCODE_CALL_NATIVE_STATIC`) is outside `DEBUG_ENABLED`; no form ran
    that.
  - So a script takes the result of `new_game` or `load` as a `Variant`, asks whether it `is Core`,
    and only then assigns it to a variable of static type `Core`. The check alone is not
    enough: a call through the `Variant` after it still aborts. Nor is the variable alone:
    the reason why there is no game does not fit in it and aborts the function, and a
    `null` goes in without an error (D5).
  - A session, whose log the runner judges, may leave out the `is Core` check: a result that
    is no game has logged an error by then, the `SCRIPT ERROR:` of a reason returned as a
    `Core` or the `ERROR:` line of the panic (D5), and that fails the session. The client may
    not: nothing judges its log.
  - Godot refuses a part of what breaks this rule (#134, all of it run).
    `godot/project.godot` sets four of GDScript's warnings to error, and Godot does not load
    a script that raises one:
    - `unsafe_method_access`: a call through a `Variant`, also after an `is Core` check,
      chained on `Core.new_game`, and chained on a function with no return type. It holds for
      every static type that does not have the method, also in a script that never calls the
      binding: after `if node is Label`, `set_text` on a variable of type `Node` is refused, and
      the script assigns to a variable of type `Label` first (a reviewer of PR #151);
    - `unsafe_call_argument`: an argument with no static type (`var units = 13`, or an
      element of an `Array`), or a variable of type `Variant`;
    - `narrowing_conversion`: a `float` for an `int`, as a variable and as the literal
      `13.0`;
    - `untyped_declaration`: a variable, a parameter, the variable of a `for` or a function
      with no static type. It holds for every script, also for one that never calls the
      binding, because a variable with no static type that takes the game from a function
      with the return type `Core` is refused by none of the other three, and a panic in a
      call on it aborts (D5). No script had to change for it.

    Each has a red session in `godot/tests/judge/`, which passes when its warning is no error
    any more. `scripts/test-godot-session.sh` holds each session to the text of Godot's one
    `Parse Error` line, so that a session that is refused for another reason does not pass for
    it. The four texts are Godot's: look at them again when its version changes. A session that
    Godot does not load ends by itself: Godot exits with 1. If the script of the main scene is
    refused, the import logs the error, and so every session fails. Rejected: a gate check that
    refuses `@warning_ignore` of one of the four, because a diff shows such a line and #134 was
    to add no checker program; and leaving `unsafe_method_access` off to spare
    `godot/tests/judge/late_error.gd`, because a call through a `Variant` would then load.
  - Godot does not refuse the rest, and it is left to review. A session passed with the four
    warnings as errors with each of these (run). `docs/verification.md` has the same list, and
    neither is shown to be whole:
    - an argument of another static type that Godot converts without a warning: an `Array`
      literal, or a variable of type `Array`, `Array[float]`, `StringName`, `NodePath`, `bool` or
      an enum. After a panic the literal and variables of type `Array[float]`, `StringName`,
      `NodePath` and `bool` aborted the calling function, and an enum variable went on (D5; the
      last three by reviewers of PR #151 in a scratch clone). A variable of plain type `Array`
      was not run with a panic;
    - an `int` variable for a `float`, such as the radius of `nearby` (run by a reviewer of
      PR #165; not with a panic);
    - a call by name (`core.call("wait", 1)`), through a `Callable` (`core.wait.call(1)`) or
      through an `Expression`;
    - the result of `Core.new_game` or `Core.load` put into a variable of static type `Core`
      with no `is Core` check, and an answer that is not compared with `"ok"`;
    - a script that nothing loads: the runner loads the session and the main scene, and no
      other script or scene of the project by itself (run: the smoke session passed with
      scripts in the project that Godot refuses when it loads them);
    - a script that turns one of the four warnings off with `@warning_ignore` or
      `@warning_ignore_start`, and one in a directory that is left out: `godot/addons/`,
      which Godot leaves out by default, or one that `gdscript/warnings/directory_rules` in
      `godot/project.godot` names.

    A negative literal (`core.wait(-1)`) is not refused either, and breaks no rule: it is an
    `int`, and the script went on after a panic (D5).
  - Rejected for the answer of a command: a `bool` or `int` with a `last_error()`, which is
    state in the binding, has a stale reason after a panic, and leaves the old value in the
    variable (D5 for an `int`; read in Godot's `variant_internal.h` for both); a
    `Dictionary`, whose content has no types and which every caller would have to take
    apart; and an empty text for "done", which a panic gives too.
  - The events of a command, a step or a `pump` do not reach Godot: `Core` drops them, but for those
    of a fight that a step tells (ADR 0016, D17). What came of a consult is read in the fact log
    (`Core.news`), which has it after a load too.
  - A position is a body's path ID and a `PackedFloat64Array` of three coordinates. A
    `Vector3` of the standard Godot build has 32 bits for each.
  - An `int` of Godot is signed and the core's numbers are not. A negative seed stands for
    the unsigned number with the same bits. A negative wait is refused. A time too large
    for an `int` reads as the largest `int`; at 60 time units a second that is some
    4.9 billion years. That was seen with a check that is not committed: it needs a wait
    longer than the core takes ([ADR 0010](0010-macro-tick-and-market.md), D8).
  - **The layout** (#268): `Core` stays one Godot class, each area has one module with its methods
    in a secondary `#[godot_api]` block, what several areas use is in `shared.rs`, and a later Issue
    adds a file and its `mod` line. gdext 0.5.6 refuses a signal and an `#[rpc]` in a secondary
    block, so one that is ever needed goes into the primary block in `lib.rs` (read:
    `godot-macros-0.5.6/src/class/data_models/inherent_impl.rs`). The opening comment of
    `crates/godot/src/lib.rs` says how the crate is divided.
- **D9. Frames.** `.claude/skills/verify/SKILL.md` has the commands that write the frames
  of a session, in a container with a virtual display. `--headless --write-movie` crashed,
  with the main scene and with a session (both seen). For a Mac,
  `.claude/skills/mac-client/SKILL.md` has a script that saves pictures of the window.
  `docs/mac.md`, "Run one session by hand", has a block that writes the frames of a session there.

## Licence

gdext's eight crates are under MPL-2.0 (read). The repository holds none of their files, so
nothing is owed now. Whoever is given a build with gdext in it must be told where to get
the source of those crates; [ADR 0017](0017-release-package.md), D8, has how the release package
does that. This is the research team's reading, not legal advice (#39).

## Not verified

- The x86_64 lines of `godot/palimpsest.gdextension`.
- The macOS lines of `godot/palimpsest.gdextension`, and the archive of D2 for macOS beyond its
  hash. CI has no macOS runner. [docs/mac.md](../mac.md) says what the first run on a Mac is to
  report. A library built on a Mac loaded there on 2026-12-24 (M4 Pro, macOS 26, commit 576fec7, by
  the owner's report), through another line, `macos.debug` on `target/debug/`: the four sessions of
  then and the A12 session passed headless. The two lines themselves and a release library were not
  tried.
- The client on a machine with a display: it was opened under a virtual one, with a
  software renderer. On that Mac it ran in a window, and took keys that a script sent.
- These rules of the runner have no case in `scripts/test-godot-session.sh`. The implementer
  of #124 broke each of them in a copy, some of them together, and every case stayed green:
  - the limit of 120 s, and the judging of the import. They were seen in trials only:
    sessions that never end, imports that crash, and an import with the library gone;
  - that there is an import before the session at all;
  - the texts `Error loading extension` and `leaked at exit` (D5);
  - that the line `SESSION-OK` has no other text on it;
  - that the argument starts with `res://`;
  - that the argument is checked before Godot's version (D4). Three reviewers of PR #145
    put the two checks in the other order, each in a scratch clone, and every case stayed
    green;
  - that a Godot 4.8 which is not the official stable build is refused. The case has a 4.7;
  - where in a run the lock is taken. A case shows only that it is held while the session
    runs;
  - that the runner removes the home directory that it made;
  - that it goes to the root of its worktree, wherever it is called from;
  - that it looks for cargo in `$HOME/.cargo/bin` too, and keeps cargo and rustup off the
    network. In that trial cargo was in `PATH`;
  - that it ends when a command of its own fails (`set -euo pipefail`);
  - that it prints the logs. The gate's function for a session, `client_session`, failed
    without them.

  D4's last rule is the absence of code, and has no break to show.
- The rule that writes the extension's path before the import (D4) is pinned only in a tree
  that does not have that file yet, such as a fresh clone. In one that had it from an
  earlier run, every case stayed green without the rule.
