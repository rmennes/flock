# Working on lek

lek is a terminal dashboard for AI coding agents (Claude Code today). It is a Rust binary plus a small library. Read [docs/design.md](docs/design.md) for why it works the way it does and the [README](README.md) for what users see.

## The gate

`just check` is what CI runs: formatting, clippy with warnings denied, rustdoc with warnings denied, then the tests. Run it before you finish. `just fix` applies the formatter and clippy's automatic fixes. CI also runs `just coverage`, which fails when line coverage falls under the floor set in the `justfile`; it needs `cargo-llvm-cov` and is not part of `just check`.

`tests/architecture.rs` enforces rules clippy cannot express, on production code only (everything before a file's first `#[cfg(test)]`):

- **Layering.** Lower modules must not import the ones above them, for example `provider`, `jump`, `search` and `model` never import `app` or `ui`. The table in that test is the source of truth.
- **Size ratchet.** Production files stay under a line limit. A few oversized files have a recorded cap that may only go down; delete the entry when a file fits.
- **Banned comments.** No section banners, closing-brace comments, commented-out code, or TODOs without an issue reference.
- **No dead-code suppression.** Delete unused code instead of silencing the warning.

## Module map

Data flows one way: provider reads, model, app state and keys, ui render.

- `provider`: reads the machine (processes, Claude's session files and transcripts) into model sessions. A trait that is a test seam and a hook for future providers; Claude is the only implementation.
- `model`: the plain data every other layer shares, including the attention states.
- `app`: the dashboard state and key handling, split by concern (sorting, grouping, folding, marking, prompt answers, history). `app/mode.rs` holds the `Mode` (browse, search, rename, detail, history) and the `Overlay` popup (help, copy menu, kill confirmation) that takes keys first. `app/keymap.rs` is the single table of key bindings per `KeyContext`: key handling dispatches `Action`s from it, and the footer hints and help popup are generated from it, so a key is bound in one place only.
- `ui`: rendering only; it reads app state and never changes it.
- `tui`: the terminal event loop that ties app, providers and background work together.
- `jump`: locates an agent's window once, then acts on that location. `actions` covers kill, open and copy; `notify` desktop notifications; `search` fuzzy live search; `history` the finished-sessions screen.
- `seen`, `marks` and `cost_ledger` are the state files, built on `state_file`.

`lib.rs` keeps every module private and exposes a small `api` facade for the binary and the demo. The `demo-support` feature adds the fictional-session helpers behind `just demo`.

## Conventions to keep

- **No shell, ever.** External commands are `CommandLine` values (program and arguments) and tests assert on those arguments. User text is substituted into an argument, never into a command string.
- **`ProcessTable` is the test seam** for anything that inspects other processes. Do not read real processes in tests.
- **State files are written only on a user action** (pin, rename, jump, dismiss, and the opt-in cost tracking). Reads that fail are shown to the user and the file is left alone.
- **Background work uses the event-channel pattern in `tui`**: a thread does the slow thing and sends one event back; the UI thread never blocks on a process, the network or a large file.
- **New config keys** go in four places: the config parser (the tables deny unknown fields), the example file in [docs/configuration.md](docs/configuration.md), the key's explanation there, and the design doc if it changes behaviour.
- **New keys** are a `Binding` in `app/keymap/tables.rs` plus an `Action` arm in `app/keymap/dispatch.rs`; the footer and help popup follow, and the key table in [docs/keys-and-views.md](docs/keys-and-views.md) needs the row by hand. The README lists only the essential keys.
- **Comments and names** follow the global clean-code rules: comments say why, not what.
- **Tests** are named for the behaviour they check. A bug fix comes with a regression test that you saw fail before the fix.

## Fixtures

Sample Claude session files and transcripts live under `tests/fixtures/claude`. Unit tests sit next to the code they cover; the architecture test is the only integration test.

## Releases

Conventional commits and PR titles drive versioning; see [docs/releasing.md](docs/releasing.md).
