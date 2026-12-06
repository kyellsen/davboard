#!/usr/bin/env bash
# Start davboard from this checkout: build the release binary when there is
# none, or when the checkout moved on since it was built, then hand over to
# it with every argument. The command `davboard` on the PATH and the desktop
# launcher both end here (linux_aurora_dx, roles/shell_scripts), so the
# checkout stays the one place the app is built.
#
# Everything this script says goes to standard error or a desktop
# notification: standard output belongs to the binary, whose commands answer
# in JSON.
set -euo pipefail

repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
binary="$repo/target/release/davboard"
stamp="$repo/target/release/.built-from"

# cargo, node and pnpm come from Homebrew, which a desktop launcher's PATH
# may lack. Appended, never prepended: Brew's python3 must not shadow the
# system's.
export PATH="$PATH:/home/linuxbrew/.linuxbrew/bin"

say() {
    echo "davboard: $1" >&2
    # A start from the application menu has no terminal to say it in.
    if [ ! -t 2 ] && command -v notify-send >/dev/null; then
        notify-send --app-name=davboard "davboard" "$1" || true
    fi
}

head="$(git -C "$repo" rev-parse HEAD 2>/dev/null || echo unknown)"
if [ ! -x "$binary" ] || [ "$(cat "$stamp" 2>/dev/null || true)" != "$head" ]; then
    say "Building the app — a few minutes the first time, seconds after an update."
    if ! just --justfile "$repo/justfile" build >&2; then
        say "The build failed. Run \`just build\` in $repo to see why."
        exit 1
    fi
    printf '%s\n' "$head" >"$stamp"
fi

# From a terminal, and for every command (`davboard cards`, which an agent
# runs without a terminal and whose failure is its JSON answer), the binary
# takes over and speaks for itself.
if [ -t 2 ] || [ "$#" -gt 0 ]; then
    exec "$binary" "$@"
fi

# The board started from the application menu: what the binary says when it
# cannot start lands in the journal, and the user sees an app that opens and
# is gone. So its last line is passed on as a notification. Being stopped
# (130, 143) is no failure.
errors="$(mktemp)"
trap 'rm -f "$errors"' EXIT
status=0
"$binary" 2> >(tee "$errors" >&2) || status=$?
wait
if [ "$status" -ne 0 ] && [ "$status" -ne 130 ] && [ "$status" -ne 143 ]; then
    last="$(tail -n 1 "$errors")"
    say "${last:-The board stopped with exit code $status.}"
fi
exit "$status"
