# Verification

How a palimpsest change proves it works, and how the checks that judge it
stay honest.

A check is worth what it takes to fool it. A test that drives a public
surface the way a player would is hard to fool. A unit test written alongside
its code checks what its author believed, and is easy to fool. So the tests
that prove a criterion are the hard ones, and the checks that judge a change
sit where the change cannot reach them.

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
- It checks everything its criterion says. One that checks less is a `major`
  review finding.
- It lands in the PR that makes it pass, and that PR shows it red without the
  change.
- The gate runs it by name (`cargo test -p <crate> --test acceptance`), so a
  change that stops it from building fails instead of skipping it.
- Once on main, it is the owner's contract: CI runs main's copy against every
  later PR (see the base gate below). A change that needs to alter, move or
  delete one is a `needs-discussion` Issue.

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
   Commit `proptest-regressions/`: each counterexample found stays a test.
3. **Golden and differential tests** compare with data the change cannot
   rewrite:
   - **Generator hashes** (A1, rule 6) live under `golden/`, one line per
     generator, version and seed: `terrain 3 seed=7 9f8e…`. A change to a
     generator's output bumps its version and adds lines; the lines of
     earlier versions stay.
   - **Saves** (A4, rule 7): every save format keeps a sample save under
     `golden/saves/`, and a test loads each one.
   - **Architectures** (rule 4): CI runs aarch64 only. Until an x86_64 runner
     exists, run the determinism tests for `x86_64-unknown-linux-gnu` under
     qemu-user, through cargo's `target.<triple>.runner`.
   - **Narrator transcripts** for the recorded fake are fixtures, not golden
     data: a PR that changes a prompt records them again and says why.
4. **Unit tests** cover local logic while you build. They are not evidence
   for an acceptance criterion.

Look at every change the player would see. The PR that adds the Godot
project adds `.claude/skills/verify/SKILL.md`: how to run a scripted client
session and write its frames with Godot's Movie Maker mode (`--write-movie`,
under a virtual display). Look at the frames, and attach those that show the
change to the PR.

## Keep the checks honest

If a change can modify the check that judges it, the check is broken.

**The base gate.** On a PR, CI runs the PR's `scripts/gate.sh`, then the base
branch's `scripts/base-gate.sh`, which:

- fails the PR if a file under any `golden/` directory was deleted, or lost
  or changed a line: golden data is append-only;
- fails the PR if the crate or project that holds acceptance tests on the
  base branch is gone;
- if the PR touched `scripts/` or a `tests/acceptance/` directory, puts back
  the base branch's copies and runs the base branch's gate against the PR.

A PR that adds a gate step or an acceptance test passes both runs; a PR that
weakens one fails the second. `scripts/test-base-gate.sh` proves each case,
and the gate runs it. The base gate rewrites the tree it runs in, so it runs
only with `CI=true`. To reproduce a failure, run it in a throwaway worktree,
as one command:

```sh
d="$(mktemp -d)" && git worktree add --detach "$d" HEAD &&
  mkdir "$d/.base" && git archive origin/main | tar -x -C "$d/.base" &&
  (cd "$d" && CI=true .base/scripts/base-gate.sh .base);
  git worktree remove --force "$d"
```

**Check configuration lives in `scripts/`**, where the base gate covers it:
clippy reads its configuration through `CLIPPY_CONF_DIR=scripts/clippy`,
cargo-deny through `--config scripts/deny.toml`, and lint levels go on the
gate's command line.

**Rules become checks.** A rule a check enforces holds every time; a rule an
agent must remember holds most times. Give each hard rule a check where one
can catch it, and prove the check once: break the rule on purpose and watch
the gate go red.

| Rule | Check |
| --- | --- |
| 3 | the core crate's dependency graph has no Godot crate (A13) |
| 4 | clippy `disallowed-methods` and `disallowed-types` in the core: std float functions, wall-clock time, `HashMap` and `HashSet`, `rand`'s `StdRng` and `thread_rng`. Run with `-F clippy::disallowed_methods -F clippy::disallowed_types`, so no `#[allow]` can turn them off |
| 5 | an ID has one constructor, which takes a slot path |
| 8 | state fields are private to the code that applies facts, so a change without a fact does not compile; a fact type whose cause is not the player has no field that names an individual entity |
| 9 | the narrator returns a proposal type; only the validator makes a fact from one |

**Skipped is not passed.** The gate runs ignored tests too
(`cargo test -- --include-ignored`). A test that should not run is deleted,
with the reason in the commit.

**A flaky test is a bug.** In a deterministic core, a test that passes and
fails on the same code has found nondeterminism (rule 4) or is itself wrong.
Find the cause and fix it; a retry, a sleep or a skip only hides it. If the
cause stays hidden, delete the test with the reason in the commit, and file
an Issue to replace it.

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
- under "Not verified", every check that did not run, such as x86_64.

## Review

- Read every change to a check line by line: `scripts/`,
  `tests/acceptance/`, `golden/`, lint configuration, `Cargo.toml`
  `[lints]`, `rust-toolchain.toml` and `.forgejo/`. A weaker check is a
  `major` finding, like a weakened pre-existing test.
  `.forgejo/workflows/gate.yml` needs this most: a PR's CI runs the PR's copy
  of the workflow, so the base gate cannot protect it.
- Read for the rules no check covers yet: 2 (game state held in Godot
  nodes), 9 (a narrator call on the frame path or during load) and 13
  (original work).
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
