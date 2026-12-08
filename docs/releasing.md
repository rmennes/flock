# Releasing

**TL;DR:** Releases are cut by merging the release PR that release-plz keeps open against `main`. The version in `Cargo.toml` is the source of truth, and the git tag is derived from it.

## Why releases are driven by Cargo.toml

Before, the tag was created by hand and the crate version was edited separately, so the two could drift apart and ship binaries that reported the wrong version. Letting release-plz bump the version and create the tag from it makes a mismatch impossible by construction.

## The flow

Conventional commits land on `main`. release-plz reads them, works out the next version, and opens or updates a release PR containing the version bump and the changelog. Merging that PR makes release-plz push the tag, which triggers the release workflow: it builds the binaries, creates the GitHub release, and updates the Homebrew tap.

```mermaid
flowchart LR
    A[Conventional commits on main] --> B[Release PR opened or updated]
    B -->|merge| C[Tag pushed]
    C --> D[Binaries + GitHub release]
    D --> E[Homebrew tap updated]
```

The crate is not published to crates.io; release-plz is used only for versioning, changelog, and tagging.

## How to release

Review the open release PR (check the version and changelog) and merge it. Nothing else is needed.

## One-time setup

The workflows need a fine-grained personal access token stored as the repository secret `RELEASE_PLZ_TOKEN`, with read/write access to Contents and Pull requests on this repository. A token is required because tags and PRs created with the default workflow token do not trigger other workflows, so the release workflow and CI would never run.

## Safety net

The release workflow still checks that the tag matches the crate version and fails if they differ. With release-plz this should never trigger; it guards against someone pushing a tag by hand.
