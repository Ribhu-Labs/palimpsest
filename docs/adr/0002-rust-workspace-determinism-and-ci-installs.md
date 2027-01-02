# The Rust workspace, its deterministic primitives, and how CI installs and checks them

Every generator needs random numbers, seeds and hashes that are the same for
ever and on every platform (AGENTS.md, rule 4), and the gate must prove that
without the network. We write the three small algorithms ourselves, take float
functions from `libm`, ban the rest with clippy, and run the determinism tests
on aarch64 and, under qemu, on x86_64, there with the core's acceptance tests.

The research team decided this on 2026-12-22 under AGENTS.md rule 12 (#23).
"Run" below means run by the research team that day on an aarch64 host or in a
`node:24-bookworm` container, unless it says otherwise. "Read" means read, not
run. #50 tightened the rule 4 check the same day: it changed D6, D7, D9 and the
consequences about the bans. It also recorded here what #48 (D4) and #49 (D9)
decided. #73 added D12 on 2026-12-23. #94 added D13 and changed D7 on
2026-12-23. #110 changed D9 and D13 the same day, and added the point on building
the docs under "Considered options". #119 added D14 on 2026-12-23. #139 added the
last sentence of D11 on 2026-12-23. #85 changed D9, D14 and the consequences on
2026-12-25 and 2026-12-26. #388 changed D7 and D10 on 2026-12-30. #390 changed
D10 on 2026-12-31.

## Decisions

- **D1. Layout.** One workspace, `members = ["crates/*"]`, edition 2024,
  `Cargo.lock` committed. Milestone 1's crates are `crates/core`
  (`palimpsest-core`), `crates/narrator-http`, `crates/editors` and
  `crates/godot`.
- **D2. Pins.** Every dependency of milestone 1 is pinned with `=` in the root
  `[workspace.dependencies]`, once, so that later PRs do not edit the root
  manifest. Until a crate uses a pin, cargo warns that it is unused; the
  warning does not fail the gate. `serde_json` never gets `preserve_order`.
- **D3. Random numbers.** SplitMix64 fills the state and xoshiro256** makes
  the stream, both written by hand. The helpers are part of the output:
  `unit()` is `(x >> 11) as f64 * 2^-53`, and `below(n)` is the high 64 bits of
  the 128-bit product `x * n`. No `usize` is ever drawn, because its size
  depends on the platform.
- **D4. Child seeds.** SipHash-2-4, written by hand, with the fixed key
  `k0 = 0x70616c696d707365`, `k1 = 0x73742d7365656421`, over
  `world seed (u64, little-endian) ‖ parent path ID (UTF-8) ‖ 0x00 ‖ generator
  name ‖ 0x00 ‖ slot name`. The generator's version is not hashed, so a new
  version changes only what its code changed. The zero bytes keep the parts
  apart as long as no name holds one, so `child_seed` refuses a NUL in any of
  its three names (#48). It panics, because generator names are constants in the
  code and a path ID or a slot cannot hold a NUL. Where a name comes from a
  content pack, the generator returns an error first, as `site` does for an item
  kind.
- **D5. Content hashes** for golden data. The same SipHash-2-4 and key over a
  canonical byte stream: integers as 8 bytes, little-endian; floats as
  `f64::to_bits`; a length before every list and string; never `Debug` text. A
  float that is not finite is an error, because NaN's bits differ between the
  two architectures (run). Printed as 16 lower-case hex digits.
- **D6. Floats.** Allowed: `+ - * /`, `sqrt`, `mul_add`, `floor`, `ceil`,
  `trunc`, `round`, `round_ties_even`, `abs`, `copysign`, `to_bits`. The std
  methods listed in `scripts/clippy/clippy.toml` are banned: std's
  documentation calls their results unspecified or non-deterministic (read).
  The comments there say what to use instead, mostly `libm`. The gate does not
  catch a std float method that is on neither list, such as `fract`,
  `rem_euclid` or the operator `%`. Such a method is allowed only where std's
  documentation specifies its result exactly, and review decides that. 29
  `libm` functions, hashed over 300,000 inputs each, were identical on both
  architectures, with `libm`'s `arch` feature on and off (run).
  - A float is clamped by comparing, and `clippy::manual_clamp` rejects that in
    favour of the banned `clamp` (run). So the workspace clippy step and the bans
    command both pass `-A clippy::manual_clamp`. An `#[allow]` at each clamp was
    rejected, because every author would meet a red gate first. Lifting the ban
    on `clamp` was rejected too: that is #23's decision.
- **D7. The rule 4 check** is nine gate steps.
  - *The bans* are four of them: the dev and the release profile, each for this
    host and for x86_64. Two runs would miss code under
    `cfg(all(debug_assertions, target_arch = "x86_64"))`. `scripts/core-bans.sh`
    is the only definition of the command, for the gate and for the self-test:
    clippy on the core's library, with the methods and types of
    `scripts/clippy/clippy.toml` at `-F`, so that no `#[allow]` turns them off.
    `-F unsafe_code` is there because a foreign function, such as C's `time`,
    cannot be called without `unsafe`.
  - *The self-test* runs that command on a scratch crate. It proves that every
    entry of `clippy.toml` fires, because clippy ignores a misspelled method path
    without a word (run). It proves that an `#[allow]` of each forbidden lint is
    refused, and that `min`, `max` and a clamp written as comparisons pass.
  - *The search* keeps code from hiding under `cfg(not(clippy))`. It fails on any
    bare word `clippy`, one that is not followed by `::`, so also in a comment,
    in prose and in a `[lints.clippy]` table. It reads every file under
    `crates/core`, and every `.rs` file of the repository that git tracks or does
    not ignore, because the core can include a file from anywhere with `#[path]`.
    A tracked file is read even where an ignore rule covers it.
  - *No build script.* A build script can see that clippy is running, and can
    set a cfg that hides code. The step asks cargo, and it covers every crate of
    the workspace, not only the core (D13).
  - *The dependency check*, `scripts/check-core-deps.sh`. The core's direct
    normal and build dependencies are an allow-list: `libm`, `serde`,
    `serde_json` and `toml`, the pins of D2 that milestone 1 gives the core. Each
    must come from crates.io. A helper crate in the workspace is refused, because
    it opens the ways around the search again. Tests may use other crates. In
    the whole normal and build tree, no crate may be named `rand`, `rand_*`,
    `getrandom` or `fastrand`. This is checked by dependency because a clippy
    path into a crate outside the graph matches nothing (run).
  - *The x86_64 run* of the determinism tests, in one step with the core's
    acceptance tests (D10).

  The banned clock methods go beyond the list in #23, which had only the two
  `now` methods and the two clock types. `std::time::UNIX_EPOCH.elapsed()` and
  a comparison of `UNIX_EPOCH` with a file's times read the clock and name
  neither, and both passed the bans; the first also passed the whole gate (run
  by the implementer of #23). So `elapsed`, `duration_since` and `Metadata`'s
  `modified`, `accessed` and `created` are banned too. `std::process::Command`
  is banned because it can run `date`.
- **D8. The gate is offline.** `scripts/ci-install.sh` runs
  `cargo fetch --locked`. The gate sets `CARGO_NET_OFFLINE=true` and
  `RUSTUP_AUTO_INSTALL=0`, and passes `--locked` to cargo.
- **D9. Installs.** `scripts/ci-install.sh` needs no root, is safe to run
  again. A developer runs it before the first gate, and again whenever
  `Cargo.lock`, `rust-toolchain.toml` or the script changes. It installs to
  paths without a version: cargo in `$HOME/.cargo/bin`, unless rustup is
  already on the `PATH`, and the x86_64 files in
  `$HOME/.cache/palimpsest/x86_64`. The browser of the editors' test
  ([ADR 0014](0014-editors-front-end-and-browser-test.md), D7) and Godot
  ([ADR 0015](0015-godot-binding-and-headless-tests.md), D3) go beside them. The base gate
  can run main's gate after a
  PR's install script, so a versioned path would break one of them. The
  repository holds a SHA-256 for `rustup-init`, each `.deb` of the x86_64 files,
  both archives of the browser and the one of Godot, and for Godot's export template
  and `COPYRIGHT.txt` ([ADR 0017](0017-release-package.md), D9). It holds none for the system packages that
  the script installs with apt as root on Debian 12: the date of a snapshot fixes
  their versions (ADR 0014, D8). For the toolchain it holds a version, and
  rustup checks each component against the channel manifest (run: a corrupted
  component failed).
  - Every worktree of a user shares the x86_64 files, and another gate may be
    using them. So the script changes them only when it has to, and never
    unpacks in place (#49). A stamp in the directory holds the snapshot and each
    `.deb` with its SHA-256, and when it matches the script's pins, nothing is
    downloaded. Otherwise the script unpacks into a new directory beside the
    installed one, and swaps it in once all four files are verified and
    unpacked, so a failed download leaves the old files as they were.
  - A lock makes a second run of the script wait for the first. The gate does not
    take it.
  - The swap is two renames, so for an instant the path is missing, and a gate
    that reads it then goes red, never falsely green. We accept that until CI's
    image has `mv --exchange` (coreutils 9.5). We also accept that a run killed
    between the two leaves the path missing until the script runs again, and that
    run installs again from the network (#110; read, not run).
- **D10. x86_64.** Target `x86_64-unknown-linux-gnu`, linked with the
  toolchain's `rust-lld` against glibc from pinned Debian packages, run under
  `qemu-x86_64-static`: no root, no apt, no cross gcc. `scripts/gate.sh` sets
  the linker and runner in the environment. In `.cargo/config.toml`, which D12
  has since closed, `runner = "true"` ran no test and still passed; the
  environment overrode it (run). The step uses `--release` because it is
  faster (run: 2.5 s against 11.3 s, for `determinism` alone). It runs the
  core's test targets `determinism` and `acceptance`, the second since #388,
  because a criterion of the core in milestone 2 is met only when its test is
  green on x86_64 too (#331).
  `scripts/test-gate-tests.sh` goes red if the step drops either, or runs them
  on aarch64.
- **D11. Property tests.** The gate exports `PROPTEST_CASES=512` and
  `PROPTEST_RNG_SEED=20261222`. They override a count that `proptest!` is given
  (run), so such a test cannot lower it. A test whose case costs so much that the
  gate's count would take minutes may set its own: it calls `TestRunner` itself
  and says so beside the test, and the gate's seed still reaches it. Regression
  files are committed, never ignored. One property test does not use `proptest`,
  so neither variable reaches it and it has no regression file: the one of the
  editors
  ([ADR 0014](0014-editors-front-end-and-browser-test.md), "Changing a field").
- **D12. No `.cargo` directory.** The gate fails if the repository root has one.
  With `-D warnings` on its command line, the workspace clippy step still passed
  code that breaks a lint under each of these (run by the implementer of #73): an
  `[env]` table that forces `CLIPPY_ARGS`, in `.cargo/config.toml` or under the
  old name `.cargo/config`; and `rustflags = ["--cap-lints=allow"]` in a
  `[build]` table. So the step refuses the directory, not a list of keys. The
  gate sets what it needs itself. The same `[env]` table in `crates/core/.cargo`
  did not change the clippy step, because the gate runs cargo from the root (run). The step does not see a cargo config outside the
  repository, such as one in `$HOME/.cargo`.
- **D13. No build script in the workspace.** The gate fails if any crate of the
  workspace has one. "Run" below means run by the implementer of #94, or of #110
  where it says so.
  - *Why.* A build script that prints `cargo::rustc-env=CLIPPY_ARGS=` takes
    `-D warnings` from its own crate: with one in `crates/editors`, the whole gate
    was green on code that breaks a lint (run). It can also set a cfg that hides
    code (D7). The workspace clippy step lints every crate, so one step for all of
    them replaced the step for the core alone. No crate had a build script, and no
    open Issue of milestone 1 needs one (read by the research team).
  - *How.* cargo says which crates have one. The step runs
    `cargo metadata --no-deps`, which lists the crates of the workspace and no
    other, and fails if the output holds the text `"custom-build"`, quotes
    included, or if cargo fails. That is how cargo writes the kind of a build script's
    target. `--locked` checks nothing in this step, because with `--no-deps` cargo
    neither reads nor writes `Cargo.lock` (run, cargo 1.100.1): it is there so that
    this step can never write that file ahead of the steps that check it, and a
    lockfile that is out of date fails the clippy step and the test steps (run).
  - *Why the quotes.* The output also holds absolute paths. A match on the bare text
    failed a checkout in a directory with `custom-build` in its name, with no build
    script (run, #110). JSON writes a quote inside a string as `\"`, so even a
    directory named `"custom-build"`, quotes included, passed, and so did a
    description that quotes the text (run, #110).
  - *The false reds that are left.* A string of the output that is exactly
    `custom-build` still fails the step with no build script: the name of a package,
    a feature or a test target, or a whole description (run, #110). So does a longer
    string that ends in a quote and the text, such as the path of a checkout in a
    directory named `x"custom-build` (run, #110). The message then says that cargo
    lists no build script target. With a real build script beside each of these, the
    step still failed (run, #110). A match on `"kind":["custom-build"]` would end
    these false reds, but a space in cargo's JSON would then let a build script
    through (reasoned), so we rejected it for the verdict. The list of build scripts
    in the message does use it, which is safe there: with the list taken out, the
    step still failed for a build script (run, #110).
  - *What it does not see:* a package outside the workspace. Dependencies' build
    scripts still run: without `--no-deps`, cargo listed 15 on 2026-12-23 (run).
    A `path` dependency under `exclude` of `[workspace]`, or a `path` in
    `[patch]`, is outside too. With a build script in either, this step passed,
    and so did the workspace clippy step on code there that breaks a lint; under
    `exclude` that needs no build script (run). Review reads `exclude`, `[patch]`
    and `path` dependencies.
  - *Rejected: a search of the manifests and for `build.rs`.* TOML has more than
    one spelling of a key: the search that this step replaced missed
    `"\u0062uild"` (run). A search also cannot tell a crate of the workspace from
    a directory that is none.
  - *Rejected: a clippy step that a build script cannot touch.* The research team
    found no way to pass the lint levels that the crate's own build script could
    not undo (reasoned, not tried), and the cfg would stay open.
  - *If a crate ever needs one,* the research team decides it and records it here.
    It lands by "Changing a gate step or its configuration"
    (`docs/verification.md`): a first PR lets the step accept that one crate by
    name, then comes the code. Review reads the script.
- **D14. The gate, the session runner and the release script cut their environment** to a
  list of names (#118, #119, #85). "Run" below means run by the implementer of #119, unless
  it says otherwise.
  - *Why.* Build scripts, tests and Godot inherited every variable of the caller,
    credentials included, so one that prints its environment puts them into a log that
    agents may paste into a PR. In the review of #115 a probe of the binding printed the
    environment of its session into a reviewer's tool output (#118).
  - *How.* `scripts/clean-env.sh` unsets every function, and every exported variable that
    is not on the list. `scripts/gate.sh`, `scripts/godot-session.sh` and
    `scripts/release.sh` source it as their first command, so each function that it finds is the caller's. They end with exit
    code 2 if it is missing or cannot unset a name: `gate.sh` has no `set -e`, so it would
    go on without the cut. After the cut the helper reads the environment as a program
    gets it, and the scripts end with exit code 2 if a name is there that is not on the
    list, but for `_`. It prints such names, at most 20 and 60 characters of each, and no
    value.
  - *The runner cuts when it is started, and not when a script sources it.* `scripts/release.sh`
    sources it for its functions ([ADR 0017](0017-release-package.md), D5), after a cut of
    its own. A cut there would unset the functions that the sourcing script has by then (read).
  - *Why functions.* bash hands an exported function on to every child, and one named like
    a tool would run in place of the tool. They go first, by `builtin`: with a function
    named `unset`, the loop over the variables unset nothing (run).
  - *What bash does before the cut.* It reads the file that `BASH_ENV` names before the
    first command. A variable that the file sets and does not export reaches no child, one
    that it exports is cut like any other, and its functions are unset (run). It can also
    set `IFS`, at which the loops split, and one that holds `_` kept a variable in the
    environment, so the helper sets `IFS` itself (run). bash does not take `IFS` from the
    environment (run). It can turn on `nocasematch` too, with which `home` passed for
    `HOME`, so the helper turns that off (run by the implementer of #85).
  - *The list,* and why each name is on it:
    - `HOME`: the installs of D9 are under it, and the browser test reads it.
    - `PATH`: the tools are found by it.
    - `TMPDIR`: `mktemp` and some tests put their temporary files there.
    - `CARGO_HOME`, `RUSTUP_HOME`: cargo and rustup look there for the fetched crates
      and the toolchain, on a machine that keeps them outside `HOME`.
    - `PWD`, `OLDPWD`, `SHLVL`: bash keeps them itself. They hold two paths and a
      number. bash also gives each program that it starts `_`, the path of that program,
      even after `_` was unset (run).
  - *Left off* is every other name. Those that we weighed, and why:
    - `CI`: in this repository only `scripts/base-gate.sh` reads it, before it starts the
      gate.
    - The proxies (`http_proxy` and the like): the gate is offline (D8), and the address
      of a proxy can hold a password.
    - `RUSTUP_TOOLCHAIN`, `RUSTFLAGS`, `RUSTC_WRAPPER`, `CARGO_TARGET_DIR`, `QEMU_*`,
      `GIT_*`, `LD_*` and `BASH_ENV`: they can change what a check runs or reads.
    - `DISPLAY`, `XDG_*` and `DBUS_*`: they lead to the caller's desktop session and own
      directories. The runner gives Godot `XDG_*` directories of its own.
    - `USER`, `LOGNAME`, `LANG`, `LC_ALL` and `TERM`: no step needs them. The gate
      passed without them on the development host (run).
  - *Not a list of secret names to remove.* It lets through every name that nobody
    foresaw, and `SSH_AUTH_SOCK` or `DBUS_SESSION_BUS_ADDRESS` match no pattern for
    secrets.
  - *What the scripts set after the cut stays,* such as the gate's `PATH`, `CARGO_NET_OFFLINE`,
    `RUSTUP_AUTO_INSTALL` and `PROPTEST_*`, what it sets for one step, and the runner's
    `HOME` and `XDG_*` for Godot.
  - *The gate no longer sources a `.env`.* Nothing in the repository read a variable
    from it (read), and it would put credentials back after the cut. The base gate still
    refuses a `.env`.
  - *Which scripts cut:* `scripts/gate.sh`, `scripts/godot-session.sh` and
    `scripts/release.sh`. The gate runs `scripts/core-bans.sh`,
    `scripts/check-core-deps.sh` and the self-tests, and `core-bans.sh` would lose what
    the gate exports if it cut again. `scripts/ci-install.sh` needs the network, and
    keeps the environment of its caller.
  - *What the cut is not.* It stops accidental printing, which is what happened in #118.
    It is made for a caller that does not work against itself. It is no defence against
    hostile code: code that runs as the same user can read the starting environment of its
    ancestors under `/proc`, and `HOME` still leads to credential files on disk. A command
    that is none of these scripts, such as `cargo test`, `cargo run` or a reviewer's probe in a
    scratch clone, keeps the caller's environment. Which credentials that holds is the
    owner's decision (#118).
  - *Known limits.*
    - The scripts end with exit code 2, and the caller has to start them without it, when
      the environment holds a variable whose name bash cannot hold, such as one with a dot
      or a dash, a function named `builtin`, an exported `SHELLOPTS` or `BASHOPTS`, or a
      function that is read-only (run).
    - A function of the caller named `.` runs in place of the line that sources the
      helper, so nothing is cut and nothing says so (run). One named `exit` lets the
      script go on when the helper is missing (run), and one named `return` lets the
      helper go on after a function that it cannot unset; the check at the end still finds
      that function if it is exported (run). `dirname` runs before the helper in any case.
      One named `shopt` keeps `nocasematch` on where the file of `BASH_ENV` turned it on
      (run in the review of #85).
      With a `builtin` together with a `return`, or with a `return` that is read-only, the
      script goes on after a cut that failed: the helper or bash prints what was left, but
      nothing stops (run). Other such functions together were not tried.
  - *Considered and not taken,* neither of them tried:
    - A start in bash's privileged mode (`-p`), which imports no function from the
      environment (read). It would hold only for a start through the script's first line, not
      for `bash scripts/gate.sh`, and it answers a caller that works against itself.
    - A second start under `env -i` with the listed names, when a name is found that is not
      on the list. It would cut a name that bash cannot hold instead of stopping. It is the
      change to make if the check ever stops the gate on a host that has to run it.
  - *Proof.* `scripts/test-gate-tests.sh` and `scripts/test-godot-session.sh` plant a
    variable, and cargo, the gate that a release starts and the real Godot do not see it.
    The first also plants a function, an `IFS`, a `nocasematch`, a `.env` and names that the
    cut leaves. In the second a script that has a function sources the runner, and still has
    it.

## Considered options

- **`rand` for random numbers (rejected).** Its book promises the same values
  only across patch releases (read).
- **`std`'s `DefaultHasher` (rejected).** Its algorithm is unspecified.
- **Vendoring the crates (rejected).** `Cargo.lock` already holds a SHA-256 per
  crate, and `cargo fetch` is enough to run offline.
- **A gate step that builds the docs (not in milestone 1, #110).** One dead link in
  the built docs has reached main (#95), and `docs/verification.md` gives a class a
  check when it misses twice. No document tells anyone to build the docs, the
  crates are not published, and agents and reviewers read the source, where the
  link reads the same (read). A step that is hard to fool is more than one line. An
  `#![allow]` in the code turned off a rustdoc lint that the command line denied,
  and a `[lints.rustdoc]` table did under `-D warnings`; `-F` on the lint stopped
  both (run by the implementer of #110). The step would also need its own cases in
  `scripts/test-gate-tests.sh`. The question is asked again when a second dead link
  in the built docs reaches main, or when built docs are first shipped or
  published.

## Consequences

- A change to `crates/core/src/determinism.rs` that changes a result changes
  every world. The fixed values in its tests are what stops it: published
  vectors for SplitMix64, xoshiro256** and SipHash-2-4, and, for everything
  built on them, values worked out by other code for a few inputs each.
- `scripts/ci-install.sh`, `scripts/gate.sh` and `scripts/release.sh`
  ([ADR 0017](0017-release-package.md), D2) work on aarch64 Linux only,
  like the CI runner and the development host.
- The core's library may not use a banned function, clock or map even where it
  would do no harm. Its tests may.
- **The bans see only code that clippy compiles:** the dev and release profiles,
  each for this host's architecture and for x86_64, with default features.
  `f64::sin` under `cfg(not(debug_assertions))`, under
  `cfg(target_arch = "x86_64")`, and under `cfg(all(debug_assertions,
  target_arch = "x86_64"))` fails the gate (run by the implementer of #50).
  Review reads every other `cfg` in the core: a cargo feature (the core declares
  none), another architecture or operating system, and a cfg set from outside
  the code.
- **The search does not see everything.** Left to review: a file outside
  `crates/core` whose name does not end in `.rs`, brought in with `include!` or
  `#[path]`, and a macro that builds the cfg from the two halves of `clippy::x`.
- **The bans do not cover every way to learn the time.** The clock methods of
  `std::time` and `std::fs::Metadata`, foreign functions and running a program
  are closed. These passed the bans step when the implementer of #23 tried
  them, and a list of methods cannot close their class: `mtime` from
  `std::os::unix::fs::MetadataExt`, reading `/proc/uptime`, and a channel's
  `recv_timeout`. Review looks for files and timeouts in the core.
- **Not every value that changes from run to run is a clock.** No step catches
  the ID of a thread or of the process, the address of a value, or an
  environment variable. Each passed the bans step (run by the implementer of
  #50). Review looks for them.
- **A registry crate's code is not linted.** `num_traits::Float::sin`, called
  from the core, passed the bans step (run by the implementer of #50). The
  allow-list does not make a dependency safe. It only makes review read each new
  one, because a new one takes a PR of its own first (`docs/verification.md`,
  "Changing a gate step or its configuration"). It lists direct dependencies
  only, so review also reads a `[patch]` in `Cargo.toml` and what an allowed
  crate brings with it.

## Not verified

- The image behind the CI runner's label. `node:24-bookworm` is inferred from
  the images on the host.
- Real x86_64 hardware. The x86_64 results come from qemu.
- Whether the job still fits the workflow's 60 minute limit as the gate grows.
