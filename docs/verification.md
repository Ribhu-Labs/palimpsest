# Verification

How a palimpsest change proves it works, and how the checks that judge it
stay honest.

A check is worth what it takes to fool it. A test that drives a public
surface the way a player would is hard to fool. A unit test written alongside
its code checks what its author believed, and is easy to fool. So the tests
that prove a criterion are the hard ones, and a change to the checks
themselves gets extra scrutiny (see [below](#keep-the-checks-honest)).

## Acceptance tests

An **acceptance test** proves one acceptance criterion of a milestone: A1 to
A14 in `VISION.md` for milestone 1, and the tracking Issue's criteria after
that.

- It lives in the `tests/acceptance/` directory of the crate or project it
  checks. In a Rust crate, `tests/acceptance/main.rs` declares one module per
  criterion (`a2_persistence.rs`), so cargo builds one test target named
  `acceptance`.
- It drives a public surface the way a player or a modder would: the core's
  command API, the headless client run, the editors in a browser. It asserts
  on what that surface shows (queries, the fact log, files written), so a
  refactor that keeps behaviour keeps it green.
- It names the part of its criterion that it proves, and checks all of that part. The
  tests of a criterion together check everything it says. A test that checks less than its
  part, and a part that no test has, are `major` review findings.
- It lands in the PR that makes it pass, and that PR shows it red without the
  change.
- The gate runs it through a function of `scripts/gate.sh`:
  - in a Rust crate, in a step that names the target, so a change that stops it
    from building fails instead of skipping it: `native_tests` (`native_tests -p
    <crate> --test acceptance -- --include-ignored`), never a bare `cargo test`,
    which can pass with no test run;
  - in the Godot project, where the test is a session script, in the step
    `acceptance session of the client`. It runs every `.gd` file in
    `godot/tests/acceptance/` as a session, so a new one needs no change to the
    gate, and helpers do not live there
    ([ADR 0015](adr/0015-godot-binding-and-headless-tests.md), D6). The step
    `client sessions` does not run such a test.
- Once on main, it is the owner's contract: a PR that edits or deletes it is
  judged by main's copy (see the base gate below). A change that needs to
  alter, move or delete one is a `needs-discussion` Issue.

**Changing an acceptance test on main.** The base gate puts the old test back,
so code that needs a different test cannot land together with it. Once the
owner has said yes in the Issue, the test changes in two PRs (rule 10). What
needs the test from outside its `tests/acceptance/` directory comes back in a
third, which changes no acceptance test. Each PR links that decision, and
`scripts/test-base-gate.sh` shows the three with a stand-in gate:

1. The first removes the old test, every tracked file of it, such as the `.uid`
   of a session, and changes no product code. It also removes what needs the
   test from outside. For A12 that includes `godot/tests/session_package.gd`,
   which extends the test and does not load without it. For A1 that includes the
   lines of `crates/core/tests/determinism.rs` that take the test in, and not the
   whole file, because the gate names that target. To move or delete a crate or
   project, it removes all of its acceptance tests. When no acceptance test is
   left there, their gate steps go too, but a step of `scripts/gate.sh` that also
   names `determinism` loses only its `--test acceptance`.
2. The second makes the change and adds the new test, and nothing that needs it
   from outside: while `main` has that directory, the base gate judges this PR
   with `main`'s copy of it, which lacks the new test. It follows at once: until
   it lands, nothing on main checks that criterion. Until the first PR is on
   main, the second goes red, also when it is stacked on the first.
3. The third, once the second is on main, brings back what needs the test from
   outside. For A12, `session_package.gd` has a copy of what A12 does in
   `_initialize`: the order of the steps, the wait and the checks around them.
   The copy does not follow a change, and no gate step compares it, so whoever
   makes this PR brings it up to date by hand
   ([ADR 0017](adr/0017-release-package.md), D6).

The cost lasts until the third PR lands. When A12 is the test that changes,
`scripts/release.sh` has no session to start. When A1 is, the x86_64 step does
not compare the generator hashes.

**Correcting golden data.** A line is never edited. A correction is a new line
under a new generator version (rule 6). Any other change to an existing line
or save is escalated to the owner (rule 12). A new file, such as the sample
save of a new format (rule 7), needs no decision.

## Which test proves what

Pick the hardest test to fool that fits.

1. **Scenario tests** drive a public surface. Every acceptance test is one.
2. **Property tests** (`proptest`, pinned) state a law for all inputs and
   search for a counterexample. Write each one with the system it covers:

   | Property | Example |
   | --- | --- |
   | Round trip | save, load, save gives the same bytes; a pack parses, writes and parses equal |
   | Lazy equals stepped | a lazy system at time t matches a test-only reference that steps every tick (A6, A7) |
   | Split waits | waiting a, then b, ends where waiting a + b ends |
   | Replay | replaying the fact log from the start rebuilds the same state (A9) |
   | Same seed | generating twice from one seed gives the same hash (A1) |
   | Invariants | stock never goes negative; a trade conserves money; untouched entities stay out of the save (A3) |

   The gate runs them with a fixed seed and case count, so a red reproduces.
   Commit the file that proptest saves a counterexample in, so that each one
   found stays a test. The run that saves one prints the file's path; a later run
   that fails on a saved one does not. In the crate's directory the file is
   `proptest-regressions/<module>.txt` for a module in `src/`,
   `tests/<name>.proptest-regressions` for the integration test
   `tests/<name>.rs`, and `tests/proptest-regressions/<module>.txt` for a module
   in `tests/acceptance/`. The rule holds for the red run of a PR too: if the
   property as committed failed on code that `main` had before the change, the PR
   commits what that run saved. A counterexample saved against a stub of the PR,
   which does nothing yet, is deleted: nearly any input fails there, so it says
   nothing of the code to come. One saved after the PR's own code took the place
   of the stub is committed, however unfinished that code was. One saved while the
   PR was still writing the property, and had it wrong, is deleted. A case on which a
   property, as `main` has it, failed is committed, whichever side was wrong, the
   property or the code. The PR body says which were deleted, and why. One property
   test does not use `proptest`:
   `a_save_changes_only_the_field_or_nothing` in `crates/editors/tests/http.rs`
   has a generator, a seed and a case count of its own. The gate's seed and case
   count do not reach it, and it saves no counterexample.
   [ADR 0014](adr/0014-editors-front-end-and-browser-test.md), "Changing a
   field", says why it stays so. A new property test uses `proptest`. One whose
   case is too slow for the gate's case count may set its own: it calls
   `TestRunner` itself, because `PROPTEST_CASES` overrides a count that
   `proptest!` is given, and the gate's seed still reaches it.
3. **Golden and differential tests** compare with data recorded earlier, or
   on another architecture. The base gate fails a PR that removes or changes a
   line of a golden file. It lets a PR add lines anywhere, and an added line
   can change what the data proves (see "The base gate does not catch"):
   - **Generator hashes** (A1, rule 6) live under `golden/`, one line per
     generator, version and seed: `terrain 3 seed=7 9f8e…`. A change to a
     generator's output, a changed default or a new parameter bumps its version
     and adds lines; the lines of earlier versions stay. A default or a
     parameter counts even if no content changes, because the hash covers the
     inputs and the defaults too
     ([ADR 0003](adr/0003-path-ids-generators-and-world-scale.md), D10).
   - **Saves** (A4, rule 7): every save format keeps a sample save, in its
     own file under `golden/saves/`, and a test loads each one. A PR that adds a
     kind of entity line or of fact to format 1 adds a new sample file there that
     holds it, with a test that loads it, and never adds a line to `v1.jsonl`
     ([ADR 0006](adr/0006-save-format.md), D7).
   - **Architectures** (rule 4): the CI runner is aarch64. The gate also runs
     the core's test targets `determinism` and `acceptance`, and no others, for
     `x86_64-unknown-linux-gnu` under qemu. `scripts/gate.sh` sets the linker
     and runner
     ([ADR 0002](adr/0002-rust-workspace-determinism-and-ci-installs.md), D10).
   - **Narrator transcripts** for the recorded fake are fixtures, not golden
     data: a PR that changes a prompt records them again and says why.
4. **Unit tests** cover local logic while you build. They are not evidence
   for an acceptance criterion.

Look at every change the player would see. The skill
`.claude/skills/verify/SKILL.md` says how to run a scripted client session and
write its frames with Godot's Movie Maker mode (`--write-movie`, under a
virtual display). On a Mac it is the skill `.claude/skills/mac-client/SKILL.md`, which
saves pictures of the window. Look at the frames, and attach those that show the
change to the PR.

## Keep the checks honest

A change that can weaken the check that judges it can pass while it is broken.
The base gate catches part of that in CI. The rest is left to review.

**The base gate.** On a PR, CI runs the PR's `scripts/gate.sh`, then main's
`scripts/base-gate.sh`. It compares the PR with main, whatever branch the PR
targets, and:

- fails the PR if a file under any `golden/` directory was deleted, or lost
  or changed a line: golden data is append-only by line, and lines can be
  added anywhere;
- fails the PR if its last commit has a file named `.env`, in any directory, or if one
  is at the root of the tree when the base gate runs: it can hold credentials. Another
  name, such as `.env.local`, is left to review: a list of such names has no end;
- fails the PR if its last commit has a symlink anywhere: a symlink can make the base
  gate compare main with itself;
- fails the PR if the crate or project that holds acceptance tests on main is
  gone;
- if `scripts/` or a `tests/acceptance/` directory differs from main's, puts
  back main's copies and runs main's gate against the PR.

So broken code does not pass just because its PR weakened a gate step or an
acceptance test, and a PR that adds one passes both runs.
`scripts/test-base-gate.sh` tests each case, and the gate runs it.

A stacked PR is judged against main too, not against the PR below it. If its
code needs the PR below it to change or remove a check, it stays red until
that PR is on main and main is merged into it.

The base gate does not catch:

- **the weakening itself.** With correct code, a PR that removes a gate step
  or an acceptance test passes CI. Once merged, the weaker copy judges the
  next PR.
- **an edit to any other file that decides what a check runs or reads**, such
  as a test target in `Cargo.toml`. It neither compares nor restores such a file.
  A cargo config and a build script of a workspace crate do not get through this
  way, because the gate fails on a `.cargo` directory at the repository root and
  on such a build script (see "Check configuration lives in `scripts/`" below).
- **an edit to the inputs of the generator hashes**, in
  `crates/core/tests/support/golden_inputs.rs`. It can hide a changed output, so
  review reads it like an edit to a golden line (ADR 0003, D10).
- **a `.env` that a later commit of the same PR takes out.** CI's checkout has only the
  last commit of the PR. A merge brings all of them to `main`, and Forgejo pushes them to
  GitHub. Review looks for it (see [Review](#review)).
- **what the PR's own code does to the tree or the machine.** The PR's
  `scripts/ci-install.sh`, gate, build scripts and tests run first, in the
  same job. They can rewrite a file or git's index, make a symlink that was
  never committed, or install a tool that reports a false pass.
- **a line added to existing golden data.** Every old line is still there, but
  the file can mean something else: a line inserted into a sample save can
  make it a different save. No PR needs that: a new save format is a new file, and
  a new kind of entity line or of fact within format 1 goes into a new file too
  ([ADR 0006](adr/0006-save-format.md), D7). In the generator hashes, a second
  line for the same generator, version and seed fails the A1 test.
- **a check that reached main after the run.** CI uses main as it is when the
  run starts, and the status stays when main moves on. Merging main into the
  branch starts a new run.
- **the workflow.** A PR's CI runs the PR's copy of
  `.forgejo/workflows/gate.yml`, so its green status can come from an edited
  workflow. What stops the merge is the server's protected file patterns, once
  the owner has set them (see "The workflow files" below). Until then, only
  review does.
- **a forged status.** Any login or same-repository job with write access can
  post any commit status, `gate / gate (pull_request)` and
  `teamflow/code-review` included. The agents' shared login is one. This was
  read in the Forgejo source, not run on this server.

Nothing here stops a forged status. Apart from the pattern for the workflow,
only review stops the rest: see [Review](#review).

The base gate rewrites the tree it runs in, so it runs only with `CI=true`. To
reproduce a failure, commit, then run it on a copy, from the repository root:

```sh
git fetch origin main && d="$(mktemp -d)" && git clone -q . "$d" &&
  mkdir "$d/.base" &&
  git archive origin/main | tar -x -C "$d/.base" &&
  (cd "$d" && CI=true .base/scripts/base-gate.sh .base)
```

It exits with the base gate's own code: 0 is a pass. The copy stays in `$d`.
The copy has only what is committed, so a `.env` that a step of the change's own run
made is not in it.

**Credentials stay out of logs.** What a check prints can end up in a PR. So,
started by their path, `scripts/gate.sh`, `scripts/godot-session.sh` and
`scripts/release.sh` first cut the environment to a short
list of names (`scripts/clean-env.sh`), and end with exit code 2 if they cannot cut a
name. That stops accidental printing, not hostile code, and a command that is none
of them, such as `cargo test`, keeps your environment
([ADR 0002](adr/0002-rust-workspace-determinism-and-ci-installs.md), D14). So:

- a test, a session or a probe never prints its environment;
- a probe never names a file outside the tree, such as one under `/proc` or in a home
  directory, as a setting, a pack or a save: an error can quote the file.

**Check configuration lives in `scripts/`**, where the base gate covers it:
`scripts/core-bans.sh` points clippy at `scripts/clippy/clippy.toml` for the
rule 4 bans, `scripts/check-core-deps.sh` holds the list of crates that the core
may depend on, and lint levels go on clippy's command line. The gate's workspace
`clippy` step does not read `scripts/clippy/`.

The gate fails if the repository root has a `.cargo` directory, committed or not:
a cargo config in it can take `-D warnings` from the clippy step. Set what a step
needs in `scripts/gate.sh`. `scripts/test-gate-tests.sh` proves the step, and [ADR 0002](adr/0002-rust-workspace-determinism-and-ci-installs.md), D12,
says why it refuses the whole directory.

The gate also fails if a crate of the workspace has a build script, whatever its
name: it can take `-D warnings` from its own crate, or hide code from clippy. The
step asks cargo, and does not look at crates outside the workspace.
`scripts/test-gate-tests.sh` proves that it fires, and
[ADR 0002](adr/0002-rust-workspace-determinism-and-ci-installs.md), D13, says why
and what it does not see.

**Changing a gate step or its configuration.** One PR is enough when its code
also passes main's `scripts/`: a new step, or a stricter check. Otherwise the
base gate puts main's `scripts/` back and the PR goes red, for example when
the core needs a crate that main's `scripts/check-core-deps.sh` does not allow.
Such a change lands as separate PRs for the same Issue, and the last one closes
it. It needs no owner's decision:

1. **The check.** The first PR changes only files under `scripts/`. The check
   now accepts what the next PR needs and nothing more: one crate, not all
   of them. The PR body says what the next PR does and why it needs this.
2. **The code.** The second PR makes the change the first one named, and
   follows at once. Until the first PR is on main, the second goes red, also
   when it is stacked on the first. If it is dropped, the first PR is reverted.

When the old code fails the new check and the new code fails the old one, as
when a crate that a step names is renamed, the first PR makes the step accept
both: it checks the new name if that exists, and the old name if not. A third
PR, after the rename, removes the old name. The step still runs every time,
and fails when neither name is there, so it is not a conditional step
(rule 11).

The first PR never loosens what a hard rule, an acceptance test or golden data
requires. A rename that moves acceptance tests also follows the route for
those (see Acceptance tests).

**The workflow files.** They are the files under `.forgejo/`, `.gitea/` and
`.github/workflows/`. No PR changes one without the owner's yes (rule 11).
Installs go in `scripts/ci-install.sh`, so the gate can grow without such a
change. The owner can make the server enforce this with one setting, the
"Protected file patterns" of the branch rule for `main`:

```text
.forgejo/**;.gitea/**;.github/workflows/**
```

All of the following was read in the Forgejo source (tag `v15.0.14`), not run
on this server:

- The server refuses a direct push, and the merge of a PR in any merge style,
  when the diff changes a file that matches.
- `;` separates patterns. A pattern with a leading slash matches nothing.
- Forgejo runs the first of `.forgejo/workflows`, `.gitea/workflows` and
  `.github/workflows` that exists, and the server sees a moved file under its
  new path only. With one directory in the pattern, a PR could move the
  workflow to another, so all three are in it.
- When the rule applies to administrators, only an instance administrator can
  force such a merge. A repository owner clears the pattern, lets the PR merge
  the normal way, and sets it again.

Agents cannot read the branch rule, so they cannot tell whether the pattern is
set. The sign of it is a merge that the server refuses because of changed
protected files: `tf pr merge` exits 3 and prints the server's reason (read in
`tf`, not seen). It also exits 3 for other reasons, so read the message. Report
the refusal; do not work around it. Why this was chosen is in
[ADR 0001](adr/0001-protect-workflow-files-on-the-server.md).

**Changing a workflow file.**

1. File a `needs-discussion` Issue that says what changes and why it cannot go
   in `scripts/`.
2. With the owner's yes in the Issue, open the PR, link that decision, and take
   it through normal review.
3. The owner clears the pattern, the PR merges, and the owner sets the pattern
   again at once: while it is clear, only review protects these files.

**Rules become checks.** A rule a check enforces holds every time; a rule an
agent must remember holds most times. Give each hard rule a check where one
can catch it, and prove the check once: break the rule on purpose and watch
the gate go red.

| Rule | Check |
| --- | --- |
| 3 | the core crate's dependency graph has no Godot crate (A13) |
| 4 | in the core's library, `scripts/core-bans.sh` runs clippy with `-F` on `disallowed-methods`, `disallowed-types` and `unsafe_code`, so no `#[allow]` can turn them off, for the dev and release profiles on this host and for x86_64. `scripts/clippy/clippy.toml` bans the std float functions whose results std does not specify, the clock methods of `std::time` and `std::fs::Metadata`, `Instant`, `SystemTime`, `HashMap`, `HashSet`, `RandomState`, `DefaultHasher` and `std::process::Command`; `scripts/test-determinism-bans.sh` proves that every ban fires. A search of every `.rs` file that git tracks or does not ignore, and of `crates/core/`, fails on the bare word `clippy`, whose cfg would hide code from the bans, and no crate of the workspace may have a build script, which could do the same. `scripts/check-core-deps.sh` allows only listed crates from crates.io as the core's direct normal and build dependencies, and no `rand`, `rand_*`, `getrandom` or `fastrand` anywhere below them. The determinism and acceptance tests of the core also run for x86_64. Left to review: code under any other `cfg`; code that the search cannot see (a file outside `crates/core/` that is not `.rs`, brought in by `include!`, `#[path]` or the `path` of `[lib]`, and a macro that builds the cfg); a std float method neither banned nor allowed in the ADR; time learned from a file, a socket or a timeout; thread and process IDs, addresses and environment variables; and the code of a registry crate, which is not linted, with a `[patch]` and what an allowed crate brings with it ([ADR 0002](adr/0002-rust-workspace-determinism-and-ci-installs.md)) |
| 5 | an ID has one constructor, which takes a slot path |
| 8 | the fields of the state are private to `crates/core/src/fact.rs`, the module that applies facts, so code outside it that sets one does not compile. Nor does code outside it that makes a fact of a simulation rule from anything but a `MacroFact`, the kinds of fact for macro state, which includes an NPC's own life, relationships, memories and goals. Left to review, as far as is known: code in the core that replaces the whole state of a game by another one, for example in a method of `Core`, which compiles: the state of a new game, or the one that reading a save gives; code outside `fact.rs` that applies a fact of the player (`State::act`, or `State::act_on_ship`, which applies that of a take-off or a refit) for anything but a command of the player, a live step, the commit of the player's live steps ([ADR 0008](adr/0008-live-level-and-gravity.md), D9), a new game, a replay or the load of a save, which would log a rule's change as the player's; code in a live step that applies a `killed` that no attack of the player made; code outside `fact.rs` that applies a macro fact (`State::tick`) for anything but a macro tick, the outcome of a consult ([ADR 0011](adr/0011-narrator-interface.md), D5) or the load of a save, which would log another's change as that of a rule or of the narrator; and what the code in `fact.rs` itself does, such as a change without a fact, or a `MacroFact` that changes an individual entity. The list is not shown to be whole. [ADR 0005](adr/0005-core-api-facts-and-state.md), D5, has the same list, and a change to one is a change to the other |
| 9 | the narrator returns a proposal type; only the validator makes a fact from one |

**Skipped is not passed.** The gate runs cargo's tests in these steps: `tests`,
`acceptance tests of the core`, `browser test of the editors`,
`acceptance tests of the editors`, `acceptance tests of the narrator provider` and
`determinism and acceptance tests of the core, release` on
aarch64, and `determinism and acceptance tests of the core on x86_64`. Each
passes `--include-ignored` to the tests (rule 11), so ignoring a test does not take
it out of the gate. Each fails unless every test binary that cargo ran reported a
passing result and at least one test passed, doc tests not counted: cargo itself
passes a binary that exits 0 and ran nothing.
`scripts/test-gate-tests.sh` proves it on scratch crates, and the gate runs it.
The count does not show that one test is missing among others that pass, and a
program that prints a false result passes it. Both are left to review.

The step `client sessions` runs every `godot/tests/session_*.gd` in a headless Godot, and
fails if there is none. A session passes only if `scripts/godot-session.sh` exits with 0
and its output has the line `SESSION-OK` once, so a runner that ran nothing fails.
On your own machine start a session only with that runner, because Godot alone gives it your own
`user://`. These give it one of its own too: `scripts/release.sh`, for the session of the release package
([ADR 0017](adr/0017-release-package.md), D6), the container of the verify skill and, on a
Mac, where the runner does not work, the block in [mac.md](mac.md), "Run one session by hand", and
the skill `mac-client`, which both set `HOME`. A session that writes to `user://saves` stops if that
directory is there. Whoever moves the saves changes that check too, and in the A12 and B26 sessions only by the
owner's decision.
The step `acceptance session of the client` does the same with every `.gd` file in
`godot/tests/acceptance/`, so helpers do not live there. `scripts/test-gate-tests.sh` proves both
steps with a stand-in for the runner, and
`scripts/test-godot-session.sh` proves the runner with the sessions in
`godot/tests/judge/`, which are red but for `own_run.gd` and `clean_env.gd`. Left to
review: a session that prints the line and checked nothing, a session script of either
step removed while another of that step stays, and a session or script that turns error
logging off (`Engine.print_error_messages = false`), so that a `push_error` after it does
not reach the log that the runner judges. Why it is so is in
[ADR 0015](adr/0015-godot-binding-and-headless-tests.md).

A script calls the binding as ADR 0015, D8, says. `godot/project.godot` sets four of
GDScript's warnings to error, so Godot does not load a script that has one of these: a call
of a method that the static type does not have, such as one through a `Variant`; an argument
with no static type, or of type `Variant`; a `float` for an `int`; a variable, a parameter, the
variable of a `for` or a function with no static type. A red session in `godot/tests/judge/`
holds each of the four.
Left to review, as far as is known:

- an argument of another static type that Godot converts without a warning: an `Array`
  literal, or a variable of type `Array`, `Array[float]`, `StringName`, `NodePath`, `bool` or
  an enum, for a `PackedFloat64Array`, a `String` or an `int`; or an `int` variable for a
  `float`;
- a call by name (`core.call("wait", 1)`), through a `Callable` or through an `Expression`;
- the result of `Core.new_game` or `Core.load` that is not asked `is Core`, and an answer that
  is not compared with `"ok"`;
- a script that no session and not the main scene loads;
- a script that turns one of the four off (`@warning_ignore`, `@warning_ignore_start`), is
  under `godot/addons/`, or is in a directory that `gdscript/warnings/directory_rules` in
  `godot/project.godot` leaves out.

**A flaky test is a bug.** In a deterministic core, a test that passes and
fails on the same code has found nondeterminism (rule 4) or is itself wrong.
Find the cause and fix it; a retry, a sleep or a skip only hides it. While the
cause is unknown, the test stays, and an Issue records what was seen. Removing
or weakening the test instead is graded like any weaker check (see
[Review](#review)), and an acceptance test on main changes only by the owner's
decision (rule 10).

## Working

- Run the tests for what you changed, once per change. Run the full gate
  once, before you open the PR.
- Every claim in a PR, a review or an Issue points at its evidence: a
  file:line, a command and its output, a frame. Check another agent's claim
  against the code before you act on it.

## Evidence in a PR

The PR template lists what every PR shows. A palimpsest PR also shows:

- each acceptance test it turns from red to green, with the red run;
- for a change the player would see, the frames you looked at;
- for a change made for speed, timings before and after, on the same
  machine;
- under "Not verified", every check that did not run. The gate's x86_64 step
  runs under qemu, so it is no evidence of a run on real x86_64 hardware.

## Review

- Read every change to a check line by line, also when CI is green. A weaker
  check is a `major` finding, like a weakened pre-existing test. The one
  exception is a first PR that keeps to its route: "Changing an acceptance
  test on main", which needs the owner's decision, or "Changing a gate step or
  its configuration", which does not. A first PR that loosens more than its
  next PR needs is `major`. Read:
  - `scripts/`, `tests/acceptance/` and `golden/`, added lines included;
  - `.forgejo/`, `.gitea/` and `.github/workflows/`. A PR that changes a file
    there and links no owner's decision is a `blocker`: it breaks rule 11;
  - in every `Cargo.toml`: `[lints]`, `[[test]]` targets, `autotests`,
    `build`, `[profile]`, `[patch]`, the `path` of `[lib]`, `exclude` in
    `[workspace]` and a `path` dependency that is not a crate of the workspace;
  - `build.rs`, `rust-toolchain.toml` and lint configuration;
  - test helpers and fixtures outside `tests/acceptance/`;
  - `godot/project.godot`, `godot/override.cfg`, `godot/palimpsest.gdextension` and
    `godot/tests/`: they decide what the steps `client sessions` and `acceptance session of the
    client` run, and the base gate neither compares nor restores them, but for a
    `tests/acceptance/` directory that `main` has;
  - any `.env`, any other file that can hold credentials, such as `.env.local` (the
    base gate refuses only the name `.env`), and any symlink: none may be committed.
  - the commits of the PR, for a `.env` that a later commit took out. After
    `git fetch origin main`, at the head of the PR, this prints each commit that adds or
    changes a file whose name starts with `.env`, and its path, and nothing if there is none.
    It does not look for other names, such as `credentials.json`:

    ```sh
    git log --full-history -m --diff-filter=d --format=%h --name-only origin/main..HEAD -- ':(top,glob)**/.env*'
    ```

    A `.env` there is a `blocker`, and no later commit mends it: the PR is not merged, its
    change goes to a new branch without that commit, and any credential in the file is
    replaced, because it counts as leaked. Report the commit and the path. Do not open the
    file or quote what is in it.
- Read for what no check covers yet, by rule: 2 (game state held in Godot
  nodes), 4 and 8 (what their rows [above](#keep-the-checks-honest) leave to
  review), 9 (a narrator call on the frame path or during load, and in each session under
  `godot/tests/`, an acceptance session included, whether it could reach the HTTP provider if a
  rule broke: [ADR 0016](adr/0016-client-rendering-and-floating-origin.md), M6) and 13
  (original work).
- A PR that adds pieces changes only files under `packs/<pack>/pieces/` and `art/<pack>/`. No diff
  shows a `.glb`, so look at the row of `session_pieces.gd` and at frames, written with the skill
  `verify` or, by whoever sends the piece, on the Mac with the second block of
  [mac.md](mac.md#run-one-session-by-hand), "Run one session by hand", and the skill `mac-client`, for
  rule 13 and for what stands open in a building. Read the `.json` and open the links of its `terms`.
  Read the script and do not run it. Read the text that is anywhere in the `.glb` too, for a name, an
  account or a path of a person, because the mirror carries it. The command, and what it cannot show,
  are in [pieces.md](pieces.md#check-it-and-send-it), "What the session does not check".
  A model, scene, resource or image file under `godot/` is a `major` finding unless its Issue names
  it: Godot's importer would open it in CI before any session runs.
- Read every script under `godot/` that a PR adds or changes for what ADR 0015, D8, leaves to
  review: the list above that starts "A script calls the binding". No check finds these
  forms.
- When you find a bug, name its class and search for its siblings; report
  them together.

## Learn from misses

A miss is a bug that reached main: a revert, a fix PR, a reopened Issue.

1. The fix starts with a test that is red on the bug.
2. Name the bug's class and search for its siblings; fix them or file them.
3. When a class misses twice, give it a check: a lint, a gate step, golden
   data, or a type that makes it impossible. Where no check can catch it,
   add one line to this file, and delete a line that no longer changes what
   agents do.

## Sources

Drawn from six posts on the claude.dev blog, read on 2026-12-22:
[How the Claude Code team does code review](https://claude.dev/blog/solving-code-review-at-anthropic/),
[How the Claude Code team thinks about verification](https://claude.dev/blog/how-the-claude-code-team-thinks-about-verification/),
[Unhobbling agent harnesses](https://claude.dev/blog/unhobbling-agent-harnesses/),
[Our PRs doubled every 45 days](https://claude.dev/blog/our-prs-doubled-every-45-days/),
[Rethinking Claude Code best practices](https://claude.dev/blog/rethinking-claude-code-best-practices/)
and [Getting the most out of Opus 5.6](https://claude.dev/blog/getting-the-most-out-of-opus-5-6/).
