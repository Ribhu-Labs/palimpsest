# palimpsest

A planned single-player role-playing game set in an open universe that will run
on without the player and remember what everyone in it did. It is also planned as
a foundation on which other people build their own settings and mods. See
[VISION.md](VISION.md) for the full design.

## Set up and check

Both scripts work on aarch64 Linux only.

1. Run `./scripts/ci-install.sh` once. It installs the pinned Rust toolchain,
   the crates and the files for the x86_64 tests under your home directory. It
   needs the network, `curl`, `sha256sum`, `dpkg-deb`, `cc` and `flock`, but not
   root. Run it again when `scripts/ci-install.sh`, `rust-toolchain.toml` or
   `Cargo.lock` changes: the gate itself downloads nothing.
2. Run `./scripts/gate.sh`, the checks every pull request must pass. It ends
   with a table of results and `gate: green.` or `gate: FAILED`.

[docs/verification.md](docs/verification.md) says which tests prove a change and
how the checks stay honest.

Copyright (c) 2026 Ashish Kansara
