# Releasing

> **Status:** Normative (Mandatory) · **Scope:** All Contributors & AI Agents
>
> **AS-IS:** no version has been released. The archives were built and
> installed on one machine; the workflow has not run on GitHub yet, and there
> is no Homebrew tap and no Flathub entry (ROADMAP.md).

A release is a tag `v<version>` on `main`. The workflow
`.github/workflows/release.yml` builds everything from it and publishes the
GitHub release; nothing is built or uploaded by hand.

## Before the tag

1. **The version** in `crates/davboard/Cargo.toml` is the one the release
   carries; `pyproject.toml` and `web/package.json` repeat it. Change all
   three and run `cargo check` so `Cargo.lock` follows.
2. **`CHANGELOG.md`:** give the version's section its date. That section
   becomes the text of the release.
3. **`just ci`** green on `main` with both in.

## The tag

```bash
git tag -a v<version> -m "davboard <version>"
git push origin v<version>
```

The workflow refuses a tag that differs from the crate's version, and a
version without a section in the changelog.

## What the workflow publishes

- `davboard-<version>-<target>.tar.gz` for `x86_64-unknown-linux-gnu` and
  `aarch64-unknown-linux-gnu`. `scripts/dist.sh` owns what is inside and how
  it is linked; it fails when the binary asks for a glibc newer than its
  baseline.
- `SHA256SUMS` over both.
- `davboard.rb`, the Homebrew formula for exactly these files
  (`packaging/homebrew/davboard.rb.in`). A tap takes it as
  `Formula/davboard.rb`; no tap exists yet, so today it is only a file of the
  release.

The same run builds a Flatpak bundle from the x86_64 archive
(`packaging/flatpak/`) and keeps it among the run's artifacts; no release
carries it.

A pull request that touches what a release is made of runs the same builds
and publishes nothing, so a release that cannot be built shows before its
tag. *Actions → Release → Run workflow* does the same for any branch.

## Trying it without GitHub

```bash
just dist                              # the x86_64 archive, into dist/
just dist aarch64-unknown-linux-gnu
PUBLISH_DRY_RUN=1 scripts/publish.sh v<version>
```

`just dist` needs `rustup`, `uv` and `cargo-about` on the PATH; the dry run
writes the checksums, the formula and the release text into `dist/` and
stops there. Built twice from the same commit on the same machine, an
archive is the same file, byte for byte; whether a second machine produces
it too has not been tried.

## When a release is wrong

A published release is not edited. Fix it on `main`, raise the version and
release again; say in the changelog what the earlier one got wrong.
