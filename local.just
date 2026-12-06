# The project's own recipes. The template renders this file once and never
# touches it again, so everything a project invents lives here and the justfile
# stays byte-identical to the template's -- an update never has to merge around
# it. A recipe the justfile also defines cannot be overridden from here: just
# takes the importing file's definition. Pick a new name instead.

# === App ===
# The frontend is built into web/dist/, which the binary embeds: a debug build
# reads it from disk at run time, a release build carries it inside. There is
# no `install` recipe on purpose: the command `davboard` on the PATH is a
# launcher that hands over to scripts/launch.sh here, so the checkout is the
# one copy of the app. Signing in needs no recipe either: the
# board asks on its first start and keeps the access in the system keyring
# (ARCHITECTURE.md §7).

# Build the frontend into web/dist/ when its sources are newer (setup and every recipe below do it)
[group('app')]
web:
    #!/usr/bin/env bash
    set -euo pipefail
    # Skipped when nothing changed: a rebuild touches every file in dist/, and
    # the release binary, which embeds them, would recompile on every start.
    built=web/dist/index.html
    inputs=(web/src web/public web/index.html web/package.json web/pnpm-lock.yaml web/vite.config.ts web/svelte.config.js web/tsconfig.json)
    if [ -f "$built" ] && [ -z "$(find "${inputs[@]}" -newer "$built" -print -quit)" ]; then
        exit 0
    fi
    # A clone that never saw `just setup` (the launcher's first start) has no
    # dependencies yet.
    [ -d web/node_modules ] || pnpm --dir web install --frozen-lockfile
    pnpm --dir web exec vite build --logLevel warn

# Build the release binary, page included (scripts/launch.sh does it when the checkout moved on)
[group('app')]
build: web
    cargo build --release --locked

# Start the board and open it in the browser; with arguments, one command on the list (`just run cards`)
[group('app')]
run *args: web
    @cargo run --release --locked --quiet -- {{ args }}

alias serve := run

# Build the release archive for one target into dist/ (the release workflow runs it once per target)
[group('app')]
dist target="x86_64-unknown-linux-gnu": web
    scripts/dist.sh {{ target }}

# Start the board on a throwaway CalDAV server with sample tasks -- no sign-in, nothing kept
[group('app')]
demo: web
    @cargo build --quiet --locked
    @uv run python -m davboard demo -- target/debug/davboard

# === Hooks into the template's verbs ===

# The binary embeds web/dist/, so nothing compiles without it
[group('plumbing')]
setup-local: web

# The keyring test stores a password, so it gets a keyring made for the run
# and never the session's own. keyring-sandbox (the maintainer's machines)
# starts a private bus with a fresh KWallet; elsewhere a gnome-keyring on a
# private bus does, its files in a directory that goes with the run -- the
# CI runner's way (scripts/ci-setup.sh installs it). A machine with neither
# says so and runs nothing: the test refuses the session's keyring itself.

# The keyring for real, in one made for the run: an entry is stored, read back and deleted
[group('app')]
test-keyring: web
    #!/usr/bin/env bash
    set -euo pipefail
    run=(cargo test --locked --quiet -p davboard --test keyring -- --ignored)
    if command -v keyring-sandbox >/dev/null; then
        keyring-sandbox "${run[@]}"
    elif command -v gnome-keyring-daemon >/dev/null && command -v dbus-run-session >/dev/null; then
        data="$(mktemp -d)"
        trap 'rm -rf "$data"' EXIT
        KEYRING_DATA="$data" DAVBOARD_TEST_KEYRING=throwaway dbus-run-session -- bash -c '
            set -euo pipefail
            echo throwaway | XDG_DATA_HOME="$KEYRING_DATA" \
                gnome-keyring-daemon --daemonize --unlock --components=secrets >/dev/null
            "$@"' _ "${run[@]}"
    else
        echo "keyring test not run: no keyring-sandbox and no gnome-keyring on this machine"
    fi

# The integration tier checks the keyring too
[group('plumbing')]
test-int-local: test-keyring

# The browser is Playwright's headless Chromium alone (--only-shell: about
# 130 MB instead of 700), kept in ~/.cache/ms-playwright; installing it again
# does nothing. On a distribution Playwright has no build
# for, it warns on every call that it takes Ubuntu's -- that build runs.

# The system tier drives the built binary, and its page in a headless Chromium
[group('plumbing')]
test-system-local: web
    cargo build --quiet --locked
    uv run playwright install --only-shell chromium

# web/dist/ is a build artefact, like target/
[group('plumbing')]
nuke-local:
    rm -rf web/dist
