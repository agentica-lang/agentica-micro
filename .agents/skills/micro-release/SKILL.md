---
name: micro-release
description: >-
  Prepare, publish and check an agentica-micro release or patch on GitHub.
  Use for the version PR, dry run, tag, binaries, notes and site.
---

# Release agentica-micro

## Prepare the PR

Check the release examples with Agentica 0.49.0. The bytecode pin in
`crates/core/format/src/version.rs` is separate from the micro version.

Use plain SemVer without a `v`, such as `0.1.0` or `0.2.0-beta.1`. A tag
with a hyphen makes a GitHub pre-release.

1. Bump `[workspace.package].version` in `Cargo.toml`. Run `cargo check` and
   `cargo metadata --manifest-path crates/adapters/qemu/Cargo.toml`
   to refresh both lockfiles, and put the version in the `micro-` packages of
   `crates/adapters/esp32s3/Cargo.lock`. Check that only workspace versions
   changed.
2. In `CHANGELOG.md`, move the Unreleased entries to
   `## [X.Y.Z] - YYYY-MM-DD` with the PR date. Leave an empty
   `## [Unreleased]` above it. Link Unreleased to `compare/X.Y.Z...HEAD`
   and the version to `compare/PREVIOUS...X.Y.Z`. Check the install examples.
3. For each member of `[workspace]` in the root `agentica.toml`, the tag that
   its dependency names must exist, and `git diff TAG -- FOLDER` be empty. If
   not, the owner makes a new tag first, and the manifest names it.
4. Run `just verify`. Wait for review and green CI.

## Dry run

GitHub needs `release.yml` on `main` to accept `workflow_dispatch`.

- For 0.1.0, merge the PR first. Before tagging, have the owner run
  `gh workflow run release.yml --ref main` on the merge commit.
- For later releases, have the owner run
  `gh workflow run release.yml --ref "$bump_branch"` on the PR head before
  merging. Repeat the dry run if the head changes.

Check the run is on the expected commit. Wait for `build` to pass, check the
`release` artifact as below and confirm `publish` was skipped. Stop on a
failed check or a different commit. Merge any pending bump PR after success.

## Tag and publish

Check the tag and release are both absent. With the owner's approval, tag
the bump PR merge commit and push only that tag:

```sh
git tag -a "$version" "$merge_sha" -m "Release $version"
git push origin "refs/tags/$version"
gh run list --workflow release.yml --event push
gh run watch "$run_id" --exit-status
```

Pick the run for that tag and commit. A tag must match the workspace
version. `build` tests both binaries and uploads `release`. Only a tag push
runs `publish`. It creates a draft with empty notes, uploads all three files
and publishes it. Stop on failure. If a draft remains, ask the owner before
editing it or rerunning the failed job. A rerun replaces the draft assets
and publishes the draft. It stops if the release is public. Ask the owner
before deleting or pushing a tag again.

Write short notes by hand from the changelog. Include known limits.
Run `gh release edit "$version" --notes-file "$notes"` on the public release.
Once the site exists, run `gh workflow run pages.yml --ref main`, watch it
and check https://www.agentica-lang.com/agentica-micro/ for the version.

## Check the files

In an empty folder, download the dry run with
`gh run download "$run_id" -n release -R agentica-lang/agentica-micro`.
After publication, check the release and pre-release flag and repeat with
`gh release download "$version" -R agentica-lang/agentica-micro`.

Expect `SHA256SUMS` and the two files below. Both checksums must pass and
both commands must print `agentica-micro X.Y.Z` with the exact version.
Use the Wasmtime in `.wasmtime-version`.

```sh
sha256sum -c SHA256SUMS
tar -xzf "agentica-micro-$version-linux-x86_64.tar.gz"
./agentica-micro --version
wasmtime run -- "agentica-micro-$version-wasm32-wasip1.wasm" --version
```

## Patches

Start from the last tag in the line. Bring over only the fixes from
`main` in merge order. Bump the patch number and follow the same PR,
dry run and tag steps. Dry-run the bump branch before merging the patch PR.
