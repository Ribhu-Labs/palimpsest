#!/usr/bin/env bash
# The rule 4 bans on the core's library, and the only place that says what they
# are. The gate runs it once per profile and architecture, and
# scripts/test-determinism-bans.sh runs it on a scratch crate. The arguments go
# to cargo: a profile, a target, a manifest path, a target directory.
# Why each lint is here: docs/adr/0002-rust-workspace-determinism-and-ci-installs.md
# The gate runs this with its environment cut; this does not cut it (ADR 0002, D14).
set -euo pipefail

CLIPPY_CONF_DIR="$(cd "$(dirname "$0")" && pwd)/clippy"
export CLIPPY_CONF_DIR

# --lib: tests may use a clock or a HashMap. -F: no #[allow] can turn it off.
# manual_clamp asks for the `clamp` that clippy.toml bans on floats.
exec cargo clippy -p palimpsest-core --lib --locked --color never "$@" -- \
    -D warnings -A clippy::manual_clamp \
    -F unsafe_code -F clippy::disallowed_methods -F clippy::disallowed_types
