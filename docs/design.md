# flock — design

flock is a terminal dashboard that answers three questions about every AI coding agent running on this machine: *where is it, what is it doing, and is it waiting for me?* It then lets you jump straight to the agent's window to answer it.

## The problem

Running many Claude Code sessions in parallel — in Rex panes, in a GoLand terminal, as Orca/SDK workers — turns into a polling chore. You cycle through windows to find the one blocked on a permission prompt or a question, while the others sit idle for minutes.

abtop solves the *overview* part well, and flock takes it as its main inspiration. It leaves three gaps:

- **Waiting is guessed, not known.** abtop infers "waiting" from how long the transcript has been quiet, so a long build looks the same as a permission prompt.
- **No search.** With a dozen or more sessions, scrolling a list stops working.
- **Jumping covers only some terminals.** Rex and JetBrains IDE terminals aren't supported.

## Mental model

flock is a read-mostly observer. Each refresh, it combines several local signals into a single view of every session. It never sends anything to the agents.

```mermaid
flowchart LR
  P[Process scan] --> M[Session model]
  S[Claude session files] --> M
  T[Transcript tail] --> M
  M --> A[Attention state]
  A --> UI[TUI: inbox, list, search]
  UI --> J[Jump adapters]
```

The process scan says which agents are alive. Claude Code's per-process session files supply identity and the agent's own status, including *why* it is waiting. The transcript adds detail: current tool, prompts, tokens. The **attention state** is what the UI is organised around.

## Attention states

Every live session is in exactly one attention state. The UI sorts by it: anything that needs you floats to the top as the **inbox**.

```mermaid
stateDiagram-v2
  [*] --> Working
  Working --> NeedsPermission: tool approval prompt
  Working --> NeedsAnswer: question or elicitation
  Working --> Idle: turn finished
  NeedsPermission --> Working: approved or denied
  NeedsAnswer --> Working: answered
  Idle --> Working: new prompt
  Working --> Errored: API or tool failure
  Errored --> Working: new prompt
  Working --> Ended
  Idle --> Ended
  Ended --> [*]
```

`NeedsPermission` and `NeedsAnswer` make up the inbox. `Idle` is worth showing separately (the agent finished and wants a follow-up), but it ranks lower.

## Where the waiting signal comes from

Recent Claude Code versions record their own UI state in the per-process session file. The file has a status of *busy*, *idle* or *waiting*, and when it is waiting, a short reason. A tool approval shows up as a permission prompt, a question or elicitation as input needed, and an open dialog as dialog open. Claude Code updates the file whenever the state changes. That is the same information a hook would deliver, already on disk, so flock reads it directly.

This field is undocumented, so flock treats it as optional. When it's missing (older versions, or hosts that don't write it), flock falls back to abtop-style transcript heuristics. Those are an unanswered tool call, a prompt with no reply yet, and active child processes. The UI marks states that came from a heuristic, so a guess is never presented as fact.

abtop doesn't read this field. It infers status from the transcript and child-process CPU alone. An unanswered tool call reads as *executing*, so a session blocked on a permission prompt looks busy rather than waiting. That is exactly the case flock exists to surface.

### Why not hooks

Claude Code hooks (a notification hook for permission prompts, stop and prompt-submit hooks at turn boundaries) were the original plan for the exact signal. The session file now carries the same information without changing the user's Claude settings. Hooks stay on the shelf as a fallback, for the case where the status field disappears or proves unreliable.

## Search

`/` opens incremental fuzzy search over the session name, working directory, git branch, first and latest prompt, and current task. The match narrows the list live, and Enter jumps to the selected session. Only live sessions are searched. History search across finished transcripts is out of scope for v1.

## Jumping to an agent

Enter brings the agent's window to the front. Where the agent lives is read from the agent process's **environment**, which it inherits from whatever launched it. That works without any cooperation from the terminal itself.

A chain of **jump adapters** is tried from most specific to least specific. Each one either declines, succeeds, or fails with a message:

- **Rex** — the process carries its Rex block ID. flock focuses that block, so the jump lands on the exact pane.
- **cmux** and **tmux** — the workspace or pane is found the same way abtop does it.
- **JetBrains IDEs** (GoLand and friends) — the process carries the IDE's bundle identifier and a JetBrains terminal marker. flock brings forward the IDE window for the session's project directory. Selecting the exact terminal tab inside the IDE is out of scope.
- **iTerm2** — matched on the controlling TTY.
- **Desktop apps** (Claude Desktop, SDK hosts) — the owning app is activated as a best effort.

Sessions with no reachable window, such as headless SDK workers, are marked as non-jumpable instead of failing silently.

## Key decisions

- **New codebase, abtop as reference.** flock is about attention, search and jumping, not quota and port monitoring. A small codebase built for that focus is easier to evolve than a fork. abtop's documented parsing quirks are still reused: transcript offset tracking, partial lines, PID reuse checks.
- **Claude Code only in v1.** Provider logic sits behind a provider abstraction, so Codex and OpenCode can follow. Claude is the only agent with an authoritative waiting signal today.
- **Alerts stay inside the TUI.** The inbox count and highlighting are the alert. There are no desktop notifications, which keeps flock passive and non-intrusive.
- **No hooks in v1.** The session file already reports why an agent is waiting, so flock needs no changes to the user's Claude settings.
- **Local and read-only.** No network and no API keys. Prompt text is shown only in the detail pane and search, never in exported snapshots.

## Out of scope for v1

Codex/OpenCode, Claude Code hooks, desktop notifications, history search over finished sessions, resuming dead sessions, selecting a terminal tab inside an IDE, quota/rate-limit panels, remote/SSH hosts.

## Related

- [Implementation plan](plan.md)
- abtop architecture notes: https://github.com/graykode/abtop/blob/main/AGENTS.md
