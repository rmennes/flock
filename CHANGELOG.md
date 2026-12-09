# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.4.0](https://github.com/rmennes/flock/compare/v0.3.0...v0.4.0) - 2026-12-09

### Added

- show the cost flock observed over the last 30 days in the header ([#25](https://github.com/rmennes/flock/pull/25))
- show a background status for sessions with running background tasks ([#21](https://github.com/rmennes/flock/pull/21))

### Fixed

- select the next row after dismissing an unread session ([#24](https://github.com/rmennes/flock/pull/24))
- keep usage graph buckets stable as samples arrive ([#22](https://github.com/rmennes/flock/pull/22))

## [0.3.0](https://github.com/rmennes/flock/compare/v0.2.0...v0.3.0) - 2026-12-09

### Added

- stack the token rate graph by kind over a fixed 15m window
- show the repository in the details panel
- show the app's real name as the session host

### Other

- bump minor on feat commits and skip the lib semver check
- Merge pull request #14 from rmennes/stacked-token-rate-graph
- ignore .idea directory

## [0.2.0](https://github.com/rmennes/flock/compare/v0.1.0...v0.2.0) - 2026-12-08

### Added

- lay out, number and document the toggleable panels
- toggle and configure dashboard panels

### Other

- describe the panel toggles and [panels] config
- gate releases on CI, skip the tap for pre-releases, shrink the binary
- drive releases with release-plz
- add Homebrew install instructions
