# flock — implementation plan

TL;DR: six milestones. Each one ends with something you can run, and the order puts the core value first: seeing which agents need you. The rationale is in [design.md](design.md).

This plan is a working document. Specific crates and file layouts below are proposals to confirm or change as we build.

## Stack

- Rust, single binary crate. Install the toolchain with rustup first; it isn't on this machine yet.
- `ratatui` + `crossterm` for the TUI.
- `sysinfo` for the process list and process environment, with a fallback to `ps eww` if environment reads are blocked on macOS.
- `serde` / `serde_json` for session files, transcripts and hook payloads.
- `nucleo-matcher` for fuzzy search (the matcher behind Helix's picker).
- `notify` (the file-watcher crate) to react to session-file changes instantly instead of waiting for the next poll.
- `clap` for the CLI and `anyhow` / `thiserror` for errors.

## Module layout (proposal)

```
src/
  main.rs          CLI: tui (default), --json
  app.rs           App state, tick, key handling
  model.rs         Session, AttentionState, Location
  discovery.rs     process scan, PID→env, PID reuse guard
  provider/
    mod.rs         Provider trait
    claude/        session files (status + waitingFor), transcript tail
  attention.rs     signal merge → AttentionState (pure, heavily unit-tested)
  search.rs        fuzzy index over sessions
  jump/            adapter trait + rex, cmux, tmux, jetbrains, iterm2, app
  ui/              inbox, list, detail, search bar, footer
```

## Milestones

### M0 — Skeleton

Cargo project, terminal setup and teardown (including restoring the terminal on panic), event loop with a tick, quit key, and `flock --json` that prints the model.

**Done when:** `flock` opens an empty TUI and quits cleanly, and `flock --json` prints `[]`.

### M1 — Claude session discovery and list

Read every Claude session file and keep only those whose PID is alive and still a Claude process. Tail each transcript incrementally: track the byte offset, buffer partial lines, reset when the file shrinks. Show name, cwd, branch, status, age, current tool and terminal kind. CLI and SDK sessions both appear.

**Done when:** the list matches the sessions you know are running, including Orca/SDK workers, and updates within about one tick.

### M2 — Attention detection

Map the session file's status and waiting reason to an attention state: a permission prompt means `NeedsPermission`; input needed, an open dialog and the other reasons mean `NeedsAnswer`. When the field is missing, fall back to transcript heuristics and mark the state as a guess. Sort the inbox first and show its count in the header. Watch the sessions directory so changes appear immediately.

The first step is to verify the mapping on real sessions. Record the session file while a CLI session sits on a permission prompt, on an `AskUserQuestion`, and on an MCP elicitation, and do the same for one SDK (Orca) session. SDK hosts handle permissions in their own process and may never report waiting. Keep the redacted recordings as test fixtures.

**Done when:** a session blocked on a permission prompt shows up in the inbox within a second, and the verification recordings are fixtures.

### M3 — Search

`/` opens the search bar and filters live as you type, with matches highlighted. Esc clears the search, Enter jumps. `n` / `N` cycle through inbox sessions without searching.

**Done when:** typing part of a repo name or a prompt word narrows a list of 15+ sessions to the right one.

### M4 — Jump adapters

The adapter chain runs in this order: Rex block focus, cmux, tmux, JetBrains IDE window for the project dir, iTerm2 by TTY, then app activation. Each session shows its detected location in the detail pane. Failures go to the status line. `--exit-on-jump` supports popup usage.

**Done when:** Enter lands on the right Rex pane and brings the right GoLand project window forward.

### M5 — Polish

Detail pane (recent prompts, current tool, child processes), config file (hidden sessions, keybindings), compact layout for small terminals, README.

### Later

Codex and OpenCode providers, history search over finished transcripts, resuming finished sessions, optional desktop notifications. Claude Code hooks, only if the status field proves unreliable. Those would be event files in a state directory, installed by an explicit `flock install-hooks` that shows a diff and asks first.

## Testing approach

- `attention` and transcript parsing are pure functions, tested against recorded fixtures (session files and JSONL). Fixtures are synthetic or redacted, never real transcripts.
- Jump adapters split parsing (unit-tested) from the thin command wrappers (verified by hand), as abtop does.

## Decisions

- No hooks in v1. The session file carries the waiting state and its reason.
- If hooks are ever added, events travel as files, not over a socket.
- GoLand: focusing the project window is enough.

## Open questions

1. **SDK sessions:** do Orca/SDK sessions ever report waiting, or do they stay busy while the host decides on permissions? M2's verification step answers this.
2. **Session identity:** for SDK sessions, which fields best identify the session? Is the derived `name` enough?
