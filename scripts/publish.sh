#!/usr/bin/env bash
# Publish the archives in dist/ as the GitHub release of a tag. Called by: the
# release workflow's last job, on the runner, after scripts/dist.sh built the
# archives of every target (docs/development/release.md).
#
#   scripts/publish.sh v0.3.0
#
# Beside the archives the release gets SHA256SUMS, and davboard.rb: the
# Homebrew formula for exactly these files, rendered from
# packaging/homebrew/davboard.rb.in. With PUBLISH_DRY_RUN=1 everything is
# written into dist/ and nothing is published.
set -euo pipefail

tag="${1:?usage: scripts/publish.sh <tag>}"
cd "$(dirname "${BASH_SOURCE[0]}")/.."

version="${tag#v}"
crate="$(sed -n 's/^version = "\(.*\)"$/\1/p' crates/davboard/Cargo.toml | head -n 1)"
if [ "$version" != "$crate" ]; then
    echo "publish: the tag says $version, crates/davboard/Cargo.toml says $crate" >&2
    exit 1
fi

intel="davboard-$version-x86_64-unknown-linux-gnu.tar.gz"
arm="davboard-$version-aarch64-unknown-linux-gnu.tar.gz"
for archive in "$intel" "$arm"; do
    [ -f "dist/$archive" ] || { echo "publish: dist/$archive is missing" >&2; exit 1; }
done

(cd dist && sha256sum "$intel" "$arm" >SHA256SUMS)
sum() { awk -v file="$1" '$2 == file { print $1 }' dist/SHA256SUMS; }
sed -e "s/@VERSION@/$version/g" \
    -e "s/@SHA256_X86_64@/$(sum "$intel")/" \
    -e "s/@SHA256_AARCH64@/$(sum "$arm")/" \
    packaging/homebrew/davboard.rb.in >dist/davboard.rb

# The release's text is the version's section of the changelog.
awk -v heading="## $version" '
    index($0, heading " ") == 1 || $0 == heading { on = 1; next }
    on && /^## / { exit }
    on { print }
' CHANGELOG.md >dist/notes.md
if ! grep -q '[^[:space:]]' dist/notes.md; then
    echo "publish: CHANGELOG.md has no section \"## $version\"" >&2
    exit 1
fi

if [ -n "${PUBLISH_DRY_RUN:-}" ]; then
    echo "publish: dry run, wrote dist/SHA256SUMS, dist/davboard.rb and dist/notes.md"
    exit 0
fi
gh release create "$tag" --verify-tag --title "davboard $version" --notes-file dist/notes.md \
    "dist/$intel" "dist/$arm" dist/SHA256SUMS dist/davboard.rb
