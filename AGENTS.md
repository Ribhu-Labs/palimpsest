# Agents

Project facts and hard rules for every agent. The teamflow workflow rules
apply on top. Read `VISION.md` first and use the words in `CONTEXT.md`.

## Project facts

- Rust workspace. The toolchain is pinned in `rust-toolchain.toml`.
- Crates: the core (no engine dependencies) and a separate gdext crate that
  binds it to Godot. The Godot project lives in its own directory.
- Godot is pinned to 4.8-stable, the official build. CI installs it from
  `https://github.com/godotengine/godot/releases/download/4.8-stable/Godot_v4.8-stable_linux.arm64.zip`
  and checks SHA-256
  `0d9b5588338eec74d190e0b48f2c5667a67dbfc6571be2ef1372a1363fdda8eb`. A change of
  Godot version is a `needs-discussion` Issue.
- The CI runner is Linux aarch64 in a Docker container. CI installs every
  toolchain it needs through `scripts/ci-install.sh`, pinned to an exact
  version.
- On a new machine, run `./scripts/ci-install.sh` once before
  `./scripts/gate.sh`, and again when that script, `rust-toolchain.toml` or
  `Cargo.lock` changes. Both scripts work on aarch64 Linux only.
- Forgejo is the forge: Issues, PRs, CI and merges. GitHub is a mirror only:
  Forgejo pushes every change to it. Agents never push to GitHub, and never
  use its Issues, PRs or CI.
- The run is unattended. The owner approves only the plans that
  `teamflow_auto_approve` in `.claude/teamflow.json` does not cover, such as one
  with a `severity:high` Issue, and answers escalations; nothing else.
- The research team decides `needs-discussion` Issues on the owner's behalf. Its
  recorded decision counts as the owner's decision wherever these documents ask
  for one, except on `severity:high` Issues.
- Verification is in `docs/verification.md`: which tests prove a change, and
  how the checks stay honest. Read it before you write or review a test, or
  change a check (`scripts/`, `tests/acceptance/`, `golden/`, lint
  configuration, `.forgejo/`).

## Hard rules

1. **One milestone at a time.** Build only the milestone the goal names. No
   code for a later milestone's systems; an interface exists only if the
   current milestone uses it.
2. **No game truth outside the core.** Godot nodes and scripts hold no state
   that a save needs. The client changes game state only through the core's
   API.
3. **The core never depends on Godot**, directly or through another crate.
4. **Determinism.** Generators and the macro simulation give bit-identical
   output for the same seed, facts and generator versions, on x86_64 and
   aarch64:
   - Random numbers come from a named, pinned algorithm, never `rand`'s
     `StdRng` or `thread_rng` (their output may change between versions).
   - Float functions such as `sin`, `exp` and `pow` come from the `libm` crate,
     never `std`, whose results can differ between platforms.
   - No iteration over `HashMap` or `HashSet` where order changes output; use
     `BTreeMap` or sort first.
   - No wall-clock time in the core. Game time comes from the core's clock.
5. **Generated IDs come from slots, never spawn order.**
6. **Generator versions.** A change that alters a generator's output bumps
   that generator's version and adds the new version's A1 hashes in the same
   PR. Files under `golden/` are append-only by line: a change may add lines,
   and removes or changes none. An added line can still change what the data
   proves, so review reads each one (`docs/verification.md`). A correction is
   a new line under a new version.
7. **Saves are versioned.** A change to the save format includes a migration
   from the previous format and adds a save in the new format under
   `golden/saves/`; a test loads every save there.
8. **Every fact has a cause.** No state changes outside a fact, except state
   that is computed (lazy or derived) and never stored. A fact whose cause is
   not the player changes macro state only, never an individual entity.
9. **The narrator proposes; the core decides.** Narrator output is parsed
   into the fixed proposal types and validated before it becomes a fact.
   Every narrator use has a fallback. No narrator call on the frame path or
   during load. The gate never reaches the network: tests use the recorded
   fake or a local test server. The endpoint and model are configuration.
10. **Tests first, and hard to fool.** Red, then green, for every behavior. A
    scenario test drives the core through its command API the way the client
    would. Each acceptance criterion gets an acceptance test; once on main,
    it changes only by the owner's decision, and in two PRs: the first removes
    the old test, the second makes the change (`docs/verification.md`). A
    flaky test is a bug: find its cause and fix it.
11. **The gate grows with the code.** The PR that creates the Rust workspace
    adds `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`,
    `cargo test -- --include-ignored` and the A13 dependency check to
    `scripts/gate.sh`, and the
    pinned Rust install to `scripts/ci-install.sh`. The PR that adds the Godot
    project adds its headless test and the pinned Godot install the same way.
    The PR that adds the editors adds their browser test and its pinned
    installs the same way. No PR changes a file under `.forgejo/`, `.gitea/`
    or `.github/workflows/` without the owner's decision (rule 12). No gate
    step is skipped, made conditional, or allowed to fail. CI also runs main's
    `scripts/base-gate.sh` on every PR, whatever branch it targets, so broken
    code does not pass just because the PR edited `scripts/` or
    `tests/acceptance/`. It does not cover every check, or a weakening with
    correct code: those are left to review. It fails any PR that commits a
    symlink or a `.env`. Code that main's `scripts/` rejects lands after a
    first PR that changes only the check (`docs/verification.md`, "Changing a
    gate step or its configuration").
12. **Decide, do not wait.** Where `VISION.md` leaves a choice open, the
    research team makes it and records it in an ADR under `docs/adr/`. Only a
    conflict with `VISION.md`, a change of Godot version, a change to an
    acceptance test on main, a change to a file under `.forgejo/`, `.gitea/` or
    `.github/workflows/`, or a change to an existing golden line or save that a
    new line under a new generator version cannot make, becomes a
    `needs-discussion` Issue. A new file under `golden/`, such as rule 7's save
    in a new format, does not.
13. **Original work only.** No names, places, characters, factions, lore,
    text, art, audio, interface layouts, ship designs or logos from Starfield,
    The Elder Scrolls, X4 or any other game or mod.
