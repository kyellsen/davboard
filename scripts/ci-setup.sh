#!/usr/bin/env bash
# The project's CI runner setup, run by the workflow before the gate.
#
# The binary embeds web/dist/ (crates/davboard/build.rs), so clippy and every
# cargo test need the frontend built first. Locally `just setup` does this
# through `setup-local`; the runner has no such step.
set -euo pipefail
pnpm --dir web exec vite build --logLevel warn

# cargo-deny for the gate's "Dependency Licences" stage
# (scripts/project_checks.py, deny.toml). One release, like the other pins;
# built once and kept by the workflow's Rust cache, which holds ~/.cargo/bin.
command -v cargo-deny >/dev/null || cargo install --locked cargo-deny@0.22.3

# The browser tests/system/test_page.py drives the page in, with the system
# libraries it needs on the runner (sudo, apt). Locally `just test-system`
# installs the browser alone (local.just, `test-system-local`). This builds
# the venv, which the workflow's next step then finds in place.
uv run --locked playwright install --with-deps --only-shell chromium

# A keyring for `just test-keyring` (local.just): gnome-keyring answers as the
# Secret Service on a bus dbus-run-session makes for the one test.
sudo apt-get install --yes --no-install-recommends gnome-keyring dbus >/dev/null
