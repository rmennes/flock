# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.13.0](https://github.com/rmennes/lek/compare/v0.12.0...v0.13.0) - 2027-01-01

### Added

- add an opt-in cache hit percentage column ([#112](https://github.com/rmennes/lek/pull/112))
- hide sessions that have been idle for a chosen time ([#111](https://github.com/rmennes/lek/pull/111))

### Other

- bump rustix from 1.1.6 to 1.1.7 in the cargo group ([#115](https://github.com/rmennes/lek/pull/115))

## [0.12.0](https://github.com/rmennes/lek/compare/v0.11.0...v0.12.0) - 2026-12-31

### Added

- show the glossary on a second tab of the help popup ([#109](https://github.com/rmennes/lek/pull/109))
- gray out the screen behind popups ([#107](https://github.com/rmennes/lek/pull/107))
- blend the context bars and stack the usage graph like its legend ([#105](https://github.com/rmennes/lek/pull/105))

### Other

- explain tokens, the cache, context and compaction ([#108](https://github.com/rmennes/lek/pull/108))

## [0.11.0](https://github.com/rmennes/lek/compare/v0.10.0...v0.11.0) - 2026-12-30

### Added

- show what each tool call is doing ([#104](https://github.com/rmennes/lek/pull/104))
- follow the newest messages in the detail view ([#101](https://github.com/rmennes/lek/pull/101))

### Other

- ignore the .local directory for untracked notes ([#103](https://github.com/rmennes/lek/pull/103))

## [0.10.0](https://github.com/rmennes/lek/compare/v0.9.0...v0.10.0) - 2026-12-30

### Added

- list OpenCode sessions and pair them with their windows ([#97](https://github.com/rmennes/lek/pull/97))

### Other

- shorten the README and move reference material into guides ([#99](https://github.com/rmennes/lek/pull/99))
- present the repository to newcomers ([#98](https://github.com/rmennes/lek/pull/98))
- make room for a second agent provider ([#95](https://github.com/rmennes/lek/pull/95))

## [0.9.0](https://github.com/rmennes/lek/compare/v0.8.0...v0.9.0) - 2026-12-29

### Added

- [**breaking**] rename flock to lek ([#93](https://github.com/rmennes/lek/pull/93)). The command is now `lek`. Move your settings once, as described under [Upgrading from flock](https://github.com/rmennes/lek#upgrading-from-flock)
- jump to Ghostty, VS Code, Cursor, Zellij, kitty and WezTerm ([#92](https://github.com/rmennes/lek/pull/92))

### Other

- raise the minimum Rust version to 1.95 and check it in CI ([#91](https://github.com/rmennes/lek/pull/91))
- drop prebuilt binaries for Intel Macs ([#89](https://github.com/rmennes/lek/pull/89))

## [0.8.0](https://github.com/rmennes/flock/compare/v0.7.0...v0.8.0) - 2026-12-25

### Added

- price Claude Opus 5.6 and Sonnet 5.6 ([#84](https://github.com/rmennes/flock/pull/84))

### Fixed

- show the right compaction window for Opus 4.6 and Sonnet 4.6 ([#83](https://github.com/rmennes/flock/pull/83))

### Other

- bump the cargo group with 3 updates ([#87](https://github.com/rmennes/flock/pull/87))

## [0.7.0](https://github.com/rmennes/flock/compare/v0.6.1...v0.7.0) - 2026-12-17

### Added

- warn on context usage at 70% and alert at 85% ([#82](https://github.com/rmennes/flock/pull/82))
- load the full chat history lazily in the detail view ([#80](https://github.com/rmennes/flock/pull/80))
- keep the first prompt in the chat and count omitted messages ([#79](https://github.com/rmennes/flock/pull/79))
- order the context panel by compaction percent and fix its bar width ([#78](https://github.com/rmennes/flock/pull/78))
- show a selected subagent's chat in the detail panel and view ([#77](https://github.com/rmennes/flock/pull/77))
- edit and save the config from a settings overlay ([#73](https://github.com/rmennes/flock/pull/73))

### Fixed

- do not resolve an unknown working directory against the process directory ([#76](https://github.com/rmennes/flock/pull/76))
- ignore background tasks whose notification arrived before their start ([#75](https://github.com/rmennes/flock/pull/75))

## [0.6.1](https://github.com/rmennes/flock/compare/v0.6.0...v0.6.1) - 2026-12-16

### Fixed

- give the usage and context band at least six content rows ([#71](https://github.com/rmennes/flock/pull/71))

## [0.6.0](https://github.com/rmennes/flock/compare/v0.5.0...v0.6.0) - 2026-12-15

### Added

- scroll the help popup when the terminal is too short ([#65](https://github.com/rmennes/flock/pull/65))
- show plans awaiting confirmation as their own state and approve them from the dashboard ([#64](https://github.com/rmennes/flock/pull/64))
- list running subagents above finished ones ([#62](https://github.com/rmennes/flock/pull/62))

### Other

- shrink the binary and keep refreshes off the UI thread ([#68](https://github.com/rmennes/flock/pull/68))

## [0.5.0](https://github.com/rmennes/flock/compare/v0.4.0...v0.5.0) - 2026-12-10

### Added

- sessions whose last turn died on an API error are Errored; remove Ended ([#60](https://github.com/rmennes/flock/pull/60))
- split open_command like notify.command, so quotes group words ([#59](https://github.com/rmennes/flock/pull/59))
- page keys in the table and history, and search in history ([#42](https://github.com/rmennes/flock/pull/42))
- show the keys that work for the selected row in the footer ([#40](https://github.com/rmennes/flock/pull/40))
- open a session's directory or PR and copy its details ([#33](https://github.com/rmennes/flock/pull/33))
- pin top-level rows and give sessions nicknames ([#29](https://github.com/rmennes/flock/pull/29))
- allow or deny a permission prompt from the dashboard ([#32](https://github.com/rmennes/flock/pull/32))
- show what a waiting session is asking for ([#31](https://github.com/rmennes/flock/pull/31))
- notify when a session needs you while flock is unfocused ([#28](https://github.com/rmennes/flock/pull/28))
- show the active usage graph bucket as it fills ([#26](https://github.com/rmennes/flock/pull/26))

### Fixed

- skip the macOS-only app activation in Rex and cmux jumps elsewhere ([#52](https://github.com/rmennes/flock/pull/52))
- run kill and dashboard actions off the UI thread ([#49](https://github.com/rmennes/flock/pull/49))
- remove the temporary state file when the atomic replace fails ([#48](https://github.com/rmennes/flock/pull/48))
- footer guard drift, silent parse drops, invalid dates and nickname display ([#43](https://github.com/rmennes/flock/pull/43))
- list subagents newest first with the earlier row at the bottom ([#30](https://github.com/rmennes/flock/pull/30))

### Other

- cover the event loop, session discovery and state files, and gate coverage in CI ([#61](https://github.com/rmennes/flock/pull/61))
- group and pin rows in one place, give the subagent tree an absolute parent row, name the history source ([#58](https://github.com/rmennes/flock/pull/58))
- one RowRender per table row type instead of an overlay patched over empty cells ([#57](https://github.com/rmennes/flock/pull/57))
- one keymap table drives key handling, footer hints and the help popup ([#56](https://github.com/rmennes/flock/pull/56))
- report unreadable subagent and history lines, share state-file reads, split search matching ([#55](https://github.com/rmennes/flock/pull/55))
- one CommandLine, shared config parsing, and Mode/Overlay instead of modal flags ([#54](https://github.com/rmennes/flock/pull/54))
- split transcript.rs, session_table, ui tests and app.rs into focused modules ([#53](https://github.com/rmennes/flock/pull/53))
- naming, duplication and small-API cleanups across app, ui and provider ([#51](https://github.com/rmennes/flock/pull/51))
- add AGENTS.md and fix drift between docs, README and code ([#50](https://github.com/rmennes/flock/pull/50))
- cover history parsing, config errors, command construction and provider reading ([#47](https://github.com/rmennes/flock/pull/47))
- make modules private, delete dead code and gate demo-only helpers ([#46](https://github.com/rmennes/flock/pull/46))
- enforce clippy limits and architecture rules in CI ([#44](https://github.com/rmennes/flock/pull/44))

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
