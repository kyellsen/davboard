#!/usr/bin/env bash
# Build the release archive for one target into dist/. Called by: just dist,
# which the release workflow runs once per target.
#
#   scripts/dist.sh x86_64-unknown-linux-gnu
#
# The archive holds the binary with the page inside it, the menu entry, the
# icon, the metadata a software centre reads, the licence texts and
# packaging/linux/install.sh, which puts them in place.
#
# The binary is linked against glibc $glibc and needs nothing else from the
# system, so one archive per processor runs on every distribution that is not
# older than that -- Debian 11, Ubuntu 20.04 and whatever came after. zig is
# the linker that can aim at a glibc older than the build machine's, and at
# another processor; cargo-zigbuild drives it, both fetched by uvx at the
# release pinned below, so the build needs no system package for either.
set -euo pipefail

target="${1:?usage: scripts/dist.sh <target triple>}"
glibc=2.31
zigbuild="cargo-zigbuild==0.24.1"

cd "$(dirname "${BASH_SOURCE[0]}")/.."

for tool in cargo uvx readelf; do
    command -v "$tool" >/dev/null || { echo "dist: $tool is not on the PATH" >&2; exit 1; }
done
if ! command -v cargo-about >/dev/null; then
    echo "dist: cargo-about is not on the PATH. It writes the licence notices the" >&2
    echo "archive has to carry: cargo install --locked cargo-about --features cli" >&2
    exit 1
fi
if [ ! -f web/dist/third-party-licenses.md ]; then
    echo "dist: web/dist/ is missing or older than web/vite.config.ts: run \`just web\`" >&2
    exit 1
fi

version="$(cargo pkgid --locked -p davboard | sed 's/.*[#@]//')"
name="davboard-$version-$target"

# rustup brings the target's standard library; a toolchain without rustup has
# to carry it already.
if command -v rustup >/dev/null; then
    rustup target add "$target" >/dev/null
fi
uvx --from "$zigbuild" cargo-zigbuild build --release --locked --target "$target.$glibc"
binary="target/$target/release/davboard"

# What the archive promises is checked, not hoped: the newest glibc symbol
# the binary asks for must not be newer than the one it was aimed at.
needs="$(readelf --dyn-syms --wide "$binary" | grep -o 'GLIBC_[0-9.]*' | sort -uV | tail -n 1)"
if [ "$(printf '%s\n' "GLIBC_$glibc" "$needs" | sort -V | tail -n 1)" != "GLIBC_$glibc" ]; then
    echo "dist: the binary needs $needs, newer than the glibc $glibc it was built for" >&2
    exit 1
fi

stage="$(mktemp -d)"
trap 'rm -rf "$stage"' EXIT
mkdir "$stage/$name"
install -m 755 "$binary" packaging/linux/install.sh "$stage/$name/"
install -m 644 LICENSE packaging/linux/davboard.desktop packaging/linux/davboard.svg \
    packaging/linux/io.github.kyellsen.davboard.metainfo.xml "$stage/$name/"

# The notices of everything inside the binary: the crates (cargo-about, from
# about.toml and packaging/third-party.hbs), then the packages bundled into
# the page (Vite writes them beside it, web/vite.config.ts).
notices="$stage/$name/THIRD-PARTY-LICENSES.md"
cargo about generate --locked --fail packaging/third-party.hbs >"$notices"
{
    echo "## Packages in the page"
    echo
    sed -e '1,/^## /{/^## /!d}' -e 's/^## /### /' web/dist/third-party-licenses.md
} >>"$notices"

# The same bytes for the same commit: file order, owner and time are fixed.
mkdir -p dist
epoch="${SOURCE_DATE_EPOCH:-$(git log -1 --format=%ct)}"
tar --sort=name --owner=0 --group=0 --numeric-owner --mtime="@$epoch" \
    -C "$stage" -cf - "$name" | gzip -n >"dist/$name.tar.gz"
echo "dist/$name.tar.gz"
