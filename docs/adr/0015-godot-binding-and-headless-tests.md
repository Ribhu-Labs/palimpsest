# The Godot binding, and how the client is tested headless

`VISION.md` binds the core to Godot through gdext and leaves open which version, and how
the client is tested. We use gdext 0.5.6 at the 4.7 API level in one small crate, and the
gate runs scripted sessions of the project in the pinned headless Godot. Godot's exit code
does not show every failure, so a session passes only if its log shows no error and has a
line that the session prints when all its checks held.

The research team made decisions D1 to D9 on 2026-12-22 and 2026-12-23 under AGENTS.md
rule 12 (#39 and its comments). The points marked "implementer" were settled while building
it. The numbers D1 to D9 are this ADR's own, not those of #39. "Run" means run by the
research team on 2026-12-22, in a scratch project with the pinned Godot and gdext 0.5.6,
before this code was there, and not run again. "Read" means read, not run. "Seen" means run
by the implementer on the branch of #39.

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
- **D3. Install.** `scripts/ci-install.sh` puts the official build that AGENTS.md pins at
  `$HOME/.cache/palimpsest/godot/godot`, by the same swap and lock as the other installs
  (ADR 0002, D9). It checks the SHA-256 of the archive before it unpacks it. With another
  hash in the script it stopped there and installed nothing in that place (seen).
- **D4. The runner,** `scripts/godot-session.sh <res:// path of a session script>`.
  - It checks its argument, then Godot's version, before it builds anything.
  - It builds the library with `--target` and `--target-dir` on the command line, where
    they win over the environment. With both removed and `CARGO_TARGET_DIR` set, a broken
    binding passed, because Godot loaded the library of an earlier build (seen).
  - It writes the extension's path to `godot/.godot/extension_list.cfg` before the import.
    A first import without that file crashed with exit code 134 in each of 3 runs, and with
    it did not (seen). It is an open bug of the engine, Godot issue 111645 (read).
  - It imports the project and then runs the session with `--fixed-fps 60`, each for at
    most 120 s, and judges both. Without `--fixed-fps` the length of a frame varied from
    run to run (run).
  - Godot runs with a home directory of its own, which the runner removes. Every worktree
    would share the user's.
  - It takes a lock before it builds and holds it to the end, because all runs in a
    worktree share `godot/.godot/`.
  - No option, and no variable of its own, changes what it runs or how it judges.
- **D5. The judge.** The import and the session each pass only if Godot exits with 0 in
  time, no line of the log starts with `ERROR:`, `SCRIPT ERROR:` or `USER ERROR:`, and none
  has `Error loading extension` or `leaked at exit`. The log of the session must also have
  the line `SESSION-OK` once. The exit code is not enough:
  - a script error in a frame, and then `quit(0)`, exits with 0 (seen);
  - gdext catches a Rust panic in a bound method, logs it as a line `ERROR: [panic ...]`,
    gives the script a default value and lets it go on, so the session can still print the
    line and exit with 0 (seen). A session that checks the value fails by itself, and else
    the pattern `ERROR:` catches the panic (both seen). No session panics on purpose, so
    these two trials are made again when the pin of gdext changes.

  `SCRIPT ERROR:` and `ERROR:` each have a red session in `godot/tests/judge/`.
  `USER ERROR:`, `Error loading extension` and `leaked at exit` have none.

  A session ends by `quit`, never by `--quit-after`, which exits with 0 whatever happened
  (run).
- **D6. The gate** runs every `godot/tests/session_*.gd` through the runner, and asks again
  for the line `SESSION-OK` once, so that an empty runner does not pass. No session at all
  fails. A later session needs no change under `scripts/`. `docs/verification.md`,
  "Skipped is not passed", says how this is proven and what it leaves to review.
- **D7. The binding is tested in a headless session only.** Under plain `cargo test`, a
  test that touches a Godot type panics or aborts the test binary (run). So `crates/godot`
  has no unit test.
- **D8. The binding's shape.** One Godot class, `Core`, which owns one game. Each method
  calls the core's public API and converts values. It keeps no other state, and GDScript
  keeps none that a save needs (AGENTS.md, rule 2). The rest is by the implementer. These
  are first choices: only scripts under `godot/` call the binding, so a later client Issue
  can change one together with its callers.
  - There is no `Core` without a game: `Core.new_game` gives a game, or the reason why
    none starts as a `String`.
  - A command answers with an empty `String` if it was done, or with the reason. It does
    not log an error, because a refused command is no fault of the program.
  - A position is a body's path ID and a `PackedFloat64Array` of three coordinates. A
    `Vector3` of the standard Godot build has 32 bits for each.
  - An `int` of Godot is signed and the core's numbers are not. A negative seed stands for
    the unsigned number with the same bits. A negative wait is refused. A time too large
    for an `int` reads as the largest `int`; at 60 time units a second that is some
    4.9 billion years. That was seen with a check that is not committed: it needs a wait
    longer than #32 is to let the core take.
- **D9. Frames.** `.claude/skills/verify/SKILL.md` has the commands that write the frames
  of a session, in a container with a virtual display. `--headless --write-movie` crashed
  (seen).

## Licence

gdext's eight crates are under MPL-2.0 (read). The repository holds none of their files, so
nothing is owed now. Whoever is given a build with gdext in it must be told where to get
the source of those crates. This is the research team's reading, not legal advice (#39).

## Not verified

- The x86_64 lines of `godot/palimpsest.gdextension`.
- The client on a machine with a display: it was opened under a virtual one, with a
  software renderer.
- No test pins the limit of 120 s or the judging of the import. Each was seen once by a
  trial: a session that never ends, a first import that crashes, and an import with the
  library gone.
- No test shows where in a run the lock is taken, only that it is held while the session
  runs.
