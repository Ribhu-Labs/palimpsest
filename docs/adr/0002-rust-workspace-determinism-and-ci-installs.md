# The Rust workspace, its deterministic primitives, and how CI installs and checks them

Every generator needs random numbers, seeds and hashes that are the same for
ever and on every platform (AGENTS.md, rule 4), and the gate must prove that
without the network. We write the three small algorithms ourselves, take float
functions from `libm`, ban the rest with clippy, and run the determinism tests
on aarch64 and, under qemu, on x86_64.

The research team decided this on 2026-12-22 under AGENTS.md rule 12 (#23).
"Run" below means run by the research team that day on an aarch64 host or in a
`node:24-bookworm` container, unless it says otherwise. "Read" means read, not
run.

## Decisions

- **D1. Layout.** One workspace, `members = ["crates/*"]`, edition 2024,
  `Cargo.lock` committed. Milestone 1's crates are `crates/core`
  (`palimpsest-core`), `crates/narrator-http`, `crates/editors` and
  `crates/godot`. Only the first exists yet.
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
  apart as long as no name holds one; whatever makes a path ID must refuse it.
- **D5. Content hashes** for golden data. The same SipHash-2-4 and key over a
  canonical byte stream: integers as 8 bytes, little-endian; floats as
  `f64::to_bits`; a length before every list and string; never `Debug` text. A
  float that is not finite is an error, because NaN's bits differ between the
  two architectures (run). Printed as 16 lower-case hex digits.
- **D6. Floats.** Allowed: `+ - * /`, `sqrt`, `mul_add`, `floor`, `ceil`,
  `trunc`, `round`, `round_ties_even`, `abs`, `copysign`, `to_bits`. Everything
  else comes from `libm`. The banned std methods are listed in
  `scripts/clippy/clippy.toml`; std's documentation calls their results
  unspecified or non-deterministic (read). 29 `libm` functions, hashed over
  300,000 inputs each, were identical on both architectures, with `libm`'s
  `arch` feature on and off (run).
- **D7. The rule 4 check** is five gate steps: clippy with the bans at `-F`, a
  self-test that proves every ban fires, a search for `cfg(clippy)`, a
  dependency check that keeps `rand` out of the core's normal and build
  dependencies, and the x86_64 run. The self-test exists because clippy ignores
  a misspelled method path without a word, and `rand` is checked by dependency
  because a clippy path into a crate outside the graph matches nothing (run).
  The banned clock methods go beyond the list in #23, which had only the two
  `now` methods and the two clock types. `std::time::UNIX_EPOCH.elapsed()` and
  a comparison of `UNIX_EPOCH` with a file's times read the clock and name
  neither, and both passed the bans; the first also passed the whole gate (run
  by the implementer). So `elapsed`, `duration_since` and `Metadata`'s
  `modified`, `accessed` and `created` are banned too.
- **D8. The gate is offline.** `scripts/ci-install.sh` runs
  `cargo fetch --locked`. The gate sets `CARGO_NET_OFFLINE=true` and
  `RUSTUP_AUTO_INSTALL=0`, and passes `--locked` to cargo.
- **D9. Installs.** `scripts/ci-install.sh` needs no root, is safe to run
  again, and is what a developer runs once before the gate. It installs to
  paths without a version: cargo in `$HOME/.cargo/bin`, unless rustup is
  already on the `PATH`, and the x86_64 files in
  `$HOME/.cache/palimpsest/x86_64`. The base gate can run main's gate after a
  PR's install script, so a versioned path would break one of them. The
  repository holds a SHA-256 for `rustup-init` and each `.deb`. For the
  toolchain it holds a version, and rustup checks each component against the
  channel manifest (run: a corrupted component failed).
- **D10. x86_64.** Target `x86_64-unknown-linux-gnu`, linked with the
  toolchain's `rust-lld` against glibc from pinned Debian packages, run under
  `qemu-x86_64-static`: no root, no apt, no cross gcc. `scripts/gate.sh` sets
  the linker and runner in the environment. In `.cargo/config.toml`, which the
  base gate does not cover, `runner = "true"` ran no test and still passed; the
  environment overrode it (run). The step uses `--release` because it is
  faster (run: 2.5 s against 11.3 s), and runs only the test target
  `determinism`.
- **D11. Property tests.** The gate exports `PROPTEST_CASES=512` and
  `PROPTEST_RNG_SEED=20261222`. They override a count set in code (run), so a
  test cannot lower it. Regression files are committed, never ignored.

## Considered options

- **`rand` for random numbers (rejected).** Its book promises the same values
  only across patch releases (read).
- **`std`'s `DefaultHasher` (rejected).** Its algorithm is unspecified.
- **Vendoring the crates (rejected).** `Cargo.lock` already holds a SHA-256 per
  crate, and `cargo fetch` is enough to run offline.

## Consequences

- A change to `crates/core/src/determinism.rs` that changes a result changes
  every world. The fixed values in its tests are what stops it: published
  vectors for SplitMix64, xoshiro256** and SipHash-2-4, and, for everything
  built on them, values worked out by other code for a few inputs each.
- `scripts/ci-install.sh` and `scripts/gate.sh` work on aarch64 Linux only,
  like the CI runner and the development host.
- The core's library may not use a banned function, clock or map even where it
  would do no harm. Its tests may.
- **The bans see only code that clippy compiles:** this host's architecture, in
  the dev profile, with default features. Code under
  `cfg(not(debug_assertions))` or `cfg(target_arch = "x86_64")` that calls
  `f64::sin` passed the whole gate when the implementer tried it. Until a step
  covers it, review reads every `cfg` in the core.
- **The bans cover the clock methods of `std::time` and `std::fs::Metadata`, not
  every way to learn the time.** These passed the bans step when the
  implementer tried them: `mtime` from `std::os::unix::fs::MetadataExt`, reading
  `/proc/uptime`, running a program such as `date`, calling C's `time`, and a
  channel's `recv_timeout`. Review looks for files, processes, foreign
  functions and timeouts in the core.

## Not verified

- The image behind the CI runner's label. `node:24-bookworm` is inferred from
  the images on the host.
- Real x86_64 hardware. The x86_64 results come from qemu.
- Whether the whole of milestone 1 fits the workflow's 30 minute limit.
