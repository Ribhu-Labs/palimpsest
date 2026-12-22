#!/usr/bin/env bash
# The one place where CI installs toolchains. The workflow runs it before the
# gate. Pin each install to an exact version, and check a download's SHA-256
# (AGENTS.md, rule 11).
set -euo pipefail

echo "ci-install: nothing to install yet"
