#!/usr/bin/env bash
# The project's CI runner setup, run by the workflow before the gate.
#
# The binary embeds web/dist/ (crates/davboard/build.rs), so clippy and every
# cargo test need the frontend built first. Locally `just setup` does this
# through `setup-local`; the runner has no such step.
set -euo pipefail
pnpm --dir web exec vite build --logLevel warn
