# The project's own recipes. The template renders this file once and never
# touches it again, so everything a project invents lives here and the justfile
# stays byte-identical to the template's -- an update never has to merge around
# it. A recipe the justfile also defines cannot be overridden from here: just
# takes the importing file's definition. Pick a new name instead.

# === Session ===
# The app password lives in Bitwarden and, for the hours a login grants, in
# RAM -- never in .env. `login` asks for it once at a terminal; secret-session
# (linux_aurora_dx, ~/.local/bin) keeps it in the kernel keyring and the
# binary reads it from there (crates/davboard/src/config.rs). It is an app
# password of its own, revocable in the Nextcloud without touching any other
# device, so it may stay for days; the cap is a week.

# Keep the CalDAV app password in RAM for N hours (default 12, at most 168)
[group('app')]
login hours="12":
    @secret-session put davboard/caldav-pass --hours {{ hours }} --max-hours 168 --prompt 'CalDAV app password (Bitwarden "Nextcloud app password – davboard")'

# Forget the app password now
[group('app')]
logout:
    @secret-session drop davboard/caldav-pass

# === App ===
# The frontend is built into web/dist/, which the binary embeds: a debug build
# reads it from disk at run time, a release build carries it inside. There is
# no `install` recipe on purpose: the command `davboard` on the PATH is a
# catalogue entry in linux_aurora_dx that runs `just run` here, so the
# checkout is the one copy and `.env` is always the one beside it.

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
    pnpm --dir web exec vite build --logLevel warn

# Start the board on the task list .env names and open it in the browser
[group('app')]
run: web
    @cargo run --release --locked

alias serve := run

# Print the account's task lists, to choose DAVBOARD_LIST from
[group('app')]
lists: web
    @cargo run --release --locked --quiet -- lists

# Start the board on a throwaway CalDAV server with sample tasks -- no login, nothing kept
[group('app')]
demo: web
    @cargo build --quiet --locked
    @uv run python -m davboard demo -- target/debug/davboard

# === Hooks into the template's verbs ===

# The binary embeds web/dist/, so nothing compiles without it
[group('plumbing')]
setup-local: web

# The system tier drives the built binary
[group('plumbing')]
test-system-local: web
    cargo build --quiet --locked

# web/dist/ is a build artefact, like target/
[group('plumbing')]
nuke-local:
    rm -rf web/dist
