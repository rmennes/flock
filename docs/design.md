# lek — design

lek is a terminal dashboard that answers three questions about every AI coding agent running on this machine: *where is it, what is it doing, and is it waiting for me?* It then lets you jump straight to the agent's window to answer it.

## The problem

Running many Claude Code sessions in parallel — in Rex panes, in a GoLand terminal, as SDK workers — turns into a polling chore. You cycle through windows to find the one blocked on a permission prompt or a question, while the others sit idle for minutes.

abtop solves the *overview* part well, and lek takes it as its main inspiration. It leaves three gaps:

- **Waiting is guessed, not known.** abtop infers "waiting" from how long the transcript has been quiet, so a long build looks the same as a permission prompt.
- **No search.** With a dozen or more sessions, scrolling a list stops working.
- **Jumping covers only some terminals.** Rex and JetBrains IDE terminals aren't supported.

## Mental model

lek is a read-mostly observer. Each refresh, it combines several local signals into a single view of every session. It does not write to an agent's input unless the user opts into [answering permission prompts](#answering-permission-prompts); the only other thing it does to an agent is an explicit, confirmed [action](#actions) such as killing it.

The refresh runs on a background thread, once a second and right away when the file watcher sees a change, so the UI keeps drawing and handling keys while it reads processes and transcripts. Refreshes never overlap: a request that arrives during one merges into a single follow-up. The first frame draws before the first result arrives. Answering a permission prompt is the one exception, since it must re-read the session before sending anything. It reads only the agent that owns the session, so at most it waits for that agent's part of a running refresh and never for another agent's server.

```mermaid
flowchart LR
  P[Process scan] --> M[Session model]
  S[Claude session files] --> M
  T[Transcript tail] --> M
  M --> A[Attention state]
  A --> UI[TUI: inbox, list, search]
  UI --> J[Jump]
```

The process scan says which agents are alive. Claude Code's per-process session files supply identity and the agent's own status, including *why* it is waiting. The transcript adds detail: current tool, prompts, tokens. The **attention state** is what the UI is organised around.

## Attention states

Every live session is in exactly one attention state. The UI sorts by it: anything that needs you floats to the top as the **inbox**.

```mermaid
stateDiagram-v2
  [*] --> Working
  Working --> NeedsPermission: tool approval prompt
  Working --> NeedsPlan: plan mode finished a plan
  Working --> NeedsAnswer: question or elicitation
  Working --> Idle: turn finished
  Working --> Background: turn finished, background task running
  Background --> Working: task reported back
  Idle --> Unread: finished since last seen
  Unread --> Idle: jumped to or dismissed
  Unread --> Working: new prompt
  NeedsPermission --> Working: approved or denied
  NeedsPlan --> Working: plan confirmed or revised
  NeedsAnswer --> Working: answered
  Idle --> Working: new prompt
  Working --> Errored: turn ended on an API error
  Errored --> Working: new prompt
```

`Errored` is inferred from the transcript: the last main-thread entry is an API error reply, the same signal history uses for an ending in failure. It shows when Claude Code reports `idle` (or reports nothing), because the session file has no field for failures. A new prompt or any later reply clears it, a reported `busy` overrides it, and a pending permission or question outranks it. A failed tool call does not count: tools fail routinely and the agent reacts to it, while a trailing failed tool result only means failure once the session has ended, which is what history looks at. There is no `Ended` state for live sessions: a session whose process is gone drops out of the table, and finished sessions live in [history](#history-of-finished-sessions).

`NeedsPlan` is a permission prompt that lek can tell apart: Claude Code reports the same waiting reason when plan mode finishes a plan, and the one open tool call is the plan hand-off. Confirming a plan is a different decision from allowing a tool call, so it gets its own state, colour and notification. With several open calls, or a request lek cannot read, the session stays a plain permission prompt rather than being guessed into a plan.

`NeedsPermission`, `NeedsPlan` and `NeedsAnswer` make up the inbox, and the count in the header: those are the sessions holding a request you can answer. An errored session has nothing to answer, so it is not counted there, but it ranks right below the inbox, can be notified about, and is a stop for the next-waiting keys. `Idle` is worth showing separately (the agent finished and wants a follow-up), but it ranks lower.

Claude Code reports `idle` the moment a turn ends, even while a background command or async agent is still running. lek reads the transcript for those: a background start result opens a task, and its queued task notification with a terminal status closes it. A fast command can log its notification before its start result, so a task that already finished never opens. An open task turns a reported `idle` into `Background`, ranked just below working. The state is shown without the guess mark because the transcript states it outright, and it is never unread. When the task finishes, Claude Code starts a turn to handle the notification and reports `busy` again.

`Unread` exists only when `track_unread` is on. It is derived in the app after each refresh, not reported by the provider: an idle session whose own reported status time is newer than the last time you saw it through lek. That is a fact about the session, so it ranks between errored and working. A session without a status time or with an inferred state is never unread, since a wrong unread mark costs more than a missed one.

Whether an unread session ended in a question is a guess from the last line of its answer. The guess never makes a session unread. It only marks the state and orders the question-asking sessions first within unread.

Seen times live in a small file under the XDG state directory, written when you jump or dismiss, when the file is first created, and when lek first lists a session of an agent. The first run records every already-idle session as seen, so enabling the feature doesn't flood the list, and each write drops sessions that are gone, which keeps the file to the live sessions. An agent added to lek later is new in the same way to someone who already has the file, so the file remembers which agents have been through that first listing. An agent that has not listed any session yet, such as one whose server is not running, has not been through it.

Within a state, order follows when the session entered it. The inbox is first come, first served, so the longest wait is never buried under new prompts. Every other state shows its newest change first, so the agent that just finished sits at the top of the idle sessions instead of among ones you already dealt with.

## Where the waiting signal comes from

Recent Claude Code versions record their own UI state in the per-process session file. The file has a status of *busy*, *idle* or *waiting*, and when it is waiting, a short reason. A tool approval shows up as a permission prompt, a question or elicitation as input needed, and an open dialog as dialog open. Claude Code updates the file whenever the state changes. That is the same information a hook would deliver, already on disk, so lek reads it directly.

This field is undocumented, so lek treats it as optional. When it's missing (older versions, or hosts that don't write it), lek falls back to abtop-style transcript heuristics. Those are an unanswered tool call, a prompt with no reply yet, and active child processes. The UI marks states that came from a heuristic, so a guess is never presented as fact.

abtop doesn't read this field. It infers status from the transcript and child-process CPU alone. An unanswered tool call reads as *executing*, so a session blocked on a permission prompt looks busy rather than waiting. That is exactly the case lek exists to surface.

### Why not hooks

Claude Code hooks (a notification hook for permission prompts, stop and prompt-submit hooks at turn boundaries) were the original plan for the exact signal. The session file now carries the same information without changing the user's Claude settings. Hooks stay on the shelf as a fallback, for the case where the status field disappears or proves unreliable.

## OpenCode sessions

Claude Code writes its state to files, one process per session. OpenCode runs one background server that owns every session, and its windows are only clients of it. So for OpenCode the server says which sessions exist and what each is doing, the process list says which windows are open, and lek has to pair the two itself.

```mermaid
flowchart LR
  S[OpenCode server] -->|sessions and states| P[Provider]
  W[Window processes] -->|directory and location| P
  P --> M[Session model]
```

lek only connects to a server that is already running. It never starts one and changes no OpenCode settings, and it refuses a server address that is not on this machine, since it would send the server's password there. No server means OpenCode is not in use, which is silent. A server that is there but cannot be read is reported in the footer while the other agents' rows still show.

### Which sessions get a row

A server remembers far more sessions than are in use. A session that is working or waiting on you always has a row, window or not, because it is blocked or spending and nothing else would tell you. An idle or errored one needs a window, and a session that was never prompted has none. Subagents are sessions of their own on the server; lek counts what they do and ask for on the session you started.

### Pairing windows and sessions

A window started to resume a session names it, and that wins, however old the session is: one the server's listing leaves out is asked for by name. Otherwise a window can only be matched by directory. With one OpenCode window in a session's directory, it is that window. With several, lek says it cannot tell, says how many there are and jumps nowhere, instead of picking the closest match.

For idle sessions, a window that names none claims the session in its directory whose turn finished last since the window started, and a window started to continue the last session claims the most recently updated one until then. No two windows claim the same session.

Closing a window can make lek unsure where a session is, but never removes a row that a window still open could hold. While lek runs it remembers which windows could have shown each session's last turn. Once one of them closes, the others have not shown that they run the session, so lek keeps the row and refuses to jump until the session finishes another turn. A window that was not there before counts if it names the session or continues the last one. It is recognised by being new, not by its start time, which is too coarse to compare with the moment lek noticed the close. The memory is not written to disk.

A row kept that way lasts until a turn finishes in the directory, which is when a window moving on would have ended it anyway. Claims ignore that memory: a window claims its latest session whether or not another window closed, so closing one never hands it an older session in its place.

The server also records when a session was last viewed, which looked like the better signal. It is not: live testing showed it records when a turn ended, and switching to or reopening a session does not move it. So a session opened from inside a window has no row until it finishes a turn there.

Some cases stay wrong. A session whose window closed while it kept working is taken by another window in its directory once the turn ends. A window closed before lek started was never seen, and a run without a window that finishes in an open window's directory is taken for that window's. And a window that resumed a session and then started a new one is still taken to show the first once the new one is idle.

### What OpenCode sessions lack

lek reads no conversation for them, so there are no tokens, cost, context, chat log or request detail, and no history, answering of prompts or kill. The panels say so instead of showing zeros. A waiting reason names only the kind of request, because it is exported in `--json`. Support is experimental.

## Search

`/` opens incremental fuzzy search over the session name, nickname and title, working directory, git branch, first and latest prompt, and current task. The match is fuzzy and ranked, narrows the list live, and Enter jumps to the selected session. Live search only covers live sessions.

The [history screen](#history-of-finished-sessions) has its own, simpler filter: a case-insensitive substring match over the session id, title, first prompt, branch and directory. Rows load lazily, so a row that has not been read yet matches only on its id.

## Jumping to an agent

Enter brings the agent's window to the front. Where the agent lives is read from the agent process's **environment**, which it inherits from whatever launched it. That works without any cooperation from the terminal itself.

Jumping is two steps. First, lek **locates** the agent once: it reads the process environment and, when that carries no marker, the nearest ancestor's, and ends up with a single location. Then one decision on that location picks the way to bring the window forward. There is no chain of adapters tried in turn.

- **Rex**: the process carries its Rex block ID. lek focuses that block, so the jump lands on the exact pane, then asks the Rex app to show the block's session.
- **cmux** and **tmux**: the workspace or pane is found the same way abtop does it.
- **Zellij**: the pane is focused in its session, and Zellij switches tabs as needed. From another Zellij session, lek moves its own terminal there, because focusing cannot cross sessions. With several terminals attached, Zellij moves only the most recently used one. When lek is outside Zellij and the session has none, the jump says how to attach instead: the environment names the app that created the session, which says nothing about where it is shown now. Markers inherited by an app started from a pane are ignored for agents without a terminal; a terminal inside such an app cannot be told apart from a real pane. Where tmux markers are present too, tmux wins, since the environment does not say which of the two is inner.
- **JetBrains IDEs** (GoLand and friends): the process carries the IDE's bundle identifier and a JetBrains terminal marker. lek brings forward the IDE window for the session's project directory. Selecting the exact terminal tab inside the IDE is out of scope.
- **VS Code and Cursor** (integrated terminal or extension): lek opens the project folder, the nearest one above the working directory holding `.vscode` or `.git`, in the editor, which raises its window. The home directory never counts, because its `.vscode` holds installed extensions. The guess is wrong when a parent folder is what's open, so the jump always says the folder was guessed, and it asks for a new window so that a wrong guess never replaces an open one. The exact terminal tab is out of scope. The editor's terminal can carry the environment of the terminal that launched the editor, so the git extension's variables identify which editor it is, and in a terminal they win over inherited multiplexer variables. Zellij run inside the editor's terminal therefore resolves to the editor window, because its variables look the same as an editor started from a Zellij pane.

- **iTerm2**: matched on the controlling TTY.
- **Ghostty** (macOS): matched on the controlling TTY through AppleScript. The terminal marker alone is not trusted, because apps started from a Ghostty shell inherit it, so the bundle identifier has to be Ghostty's as well. When the tab cannot be reached, Ghostty is still brought forward and lek says why. A jump never launches Ghostty.
- **kitty**: the process carries its window ID and, when the user set up remote control, the socket address. lek asks kitty to focus that window, which also selects its tab and raises its OS window. It never sends a remote-control password, because a password kitty does not know makes it prompt inside kitty and leaves the jump waiting. An inherited kitty marker only counts with kitty's own terminal type and a controlling TTY. A multiplexer such as Zellij keeps that terminal type, so multiplexers are checked first.
- **WezTerm**: the process carries its pane ID and the socket of the instance that owns it, so lek asks that instance's CLI to select the pane and its tab. The CLI can neither raise a particular window nor switch workspaces; when that matters, the jump says what is left to do. Panes started by WezTerm pass their markers on to any app launched from them, so a session only counts when it has a terminal and nothing marks another one, and the jump refuses a pane that runs on a different terminal than the agent. The agent's environment never picks the program lek runs.
- **Desktop apps** (Claude Desktop, SDK hosts): the owning app is activated as a best effort.

A multiplexer only counts when the agent has a controlling terminal. An app started from a pane, such as an editor whose extension hosts the agent, inherits the pane's variables, and a permission answer sent there would reach the wrong pane.

Bringing an app to the front uses the macOS `open` command. The Rex and cmux jumps end with that step on macOS and skip it elsewhere, since their own CLIs have already focused the pane, so they work on Linux too. JetBrains, VS Code, Cursor, iTerm2, Ghostty and desktop-app jumps need macOS. A kitty jump works on Linux too, though a Wayland compositor may decline to raise the window. tmux and Zellij use their own commands and work wherever those do; a Zellij jump from outside Zellij also brings the hosting app forward on macOS.

Sessions with no reachable window, such as headless SDK workers, are marked as non-jumpable instead of failing silently.

## Usage, cost and context

Each session shows how much it has consumed and how close it is to its context limit, so you can spot a runaway agent or one about to compact.

- **Tokens** are summed from the usage the transcript records on every reply, including subagent transcripts. Replies split over several transcript lines are counted once.
- **Cost** is an estimate: tokens at API list prices per model. On a subscription it reads as "what this would have cost", not as a bill. Claude Code writes its own exact cost total only when a session ends or a turn finishes, so lek can't rely on it for live sessions. It is used as a cross-check where it exists.
- **Context** is the size of the latest reply's input relative to the model's context window. Compactions are counted, so a session that has compacted several times stands out.
- **Compaction** is the same input relative to the auto-compact window: the point where Claude Code compacts, which on large-window models sits well below the full window. It matches the percentage in Claude Code's own status line. lek takes the window from the user's settings or environment where it can. Otherwise a model with a smaller window compacts near its full window, and for a natively 1M model lek assumes Claude Code's client default and marks the figure with `~`, because the server can push a different default that lek cannot see.

### Observed cost

Live sessions cannot answer "what did I spend this month", and scanning every historical transcript is too slow, so with `track_cost` on lek keeps its own small daily ledger of the cost it has watched grow. Session cost is cumulative, so lek remembers per session how much is already counted and books only the increase on the day it is seen. A session met for the first time sets its starting point without adding cost, which keeps a restart, or a session that predates lek, from being counted in full. A cost that drops, because a reply was removed, lowers the starting point and never subtracts from past days. Entries older than the 30-day window are dropped when the ledger is saved. The header shows the window total, with the same lower-bound marker as the cost column when some usage had no price, and says since when it has been tracking until that reaches 30 days. It is an opt-in feature, like unread tracking, because it writes a file, and it is deliberately framed as observed cost rather than total cost. See [observed cost](configuration.md#observed-cost).

## Session summary

Claude Code already writes a short generated title for each session into the transcript, and a title the user sets with a rename takes precedence. lek shows that title as the session's summary. Unlike abtop, it never calls a model to summarise, so watching costs nothing.

## Layout

The layout borrows abtop's shape: a dense, btop-style dashboard rather than a plain list.

- **Header**: session count, how many need you, and the combined estimated cost of all live sessions.
- **Overview band**, shown when the terminal is tall enough:
  - A usage panel with total tokens by kind and a token-rate sparkline.
  - A context panel with a bar per session showing how close it is to compacting, plus how full its whole window is. It is ordered by compaction percent, highest first, whatever the table's sort, so a session about to compact is never in the hidden rows.
  - The context bars here and in the detail pane run from green to red in the terminal theme's own colours. Blending them takes their actual values, which lek asks the terminal for at startup; on a terminal that doesn't report them or lacks truecolor, the bars step between the three colours instead.
- **Session table**, sortable. Attention order is the default: sessions waiting for you on top, then errored, then unread (when tracked), then working, with idle sessions at the bottom. `s` cycles the sort column (name, age, compaction, context, tokens, cost), and `S` reverses it. Less important columns drop out on narrow terminals; compaction outlasts context. The panel title says how many columns a narrow terminal dropped, so nothing disappears silently.
  - Idle sessions can be left out once they have been idle for a chosen time. It is off by default, since a dashboard that drops sessions unasked looks broken. Only the idle state is ever hidden, a search still reaches what is hidden, and the panel title counts it.
  - A **model** column shows each session's model as family and version, coloured by family but subdued so it never competes with the attention colours. A subagent on its session's model shows a ditto mark, so the rows that differ stand out, and a folded session counts its subagents on another model.
  - An optional **repo** column names the repository the project view groups by, so the two always agree. A git worktree counts as part of its main repository and is marked as a worktree; a submodule stays a repository of its own.
  - An optional **cache** column shows the share of a session's prompt tokens that were read from the cache, over the whole session; a low figure points at tokens paid for again. It is red below 70% and yellow below 90%.
  - The config file chooses the columns: it can turn on columns that are off by default and hide others at any width. A hidden column's width goes to the rest, and state and name can't be hidden because a row would no longer say what it is.
- **Detail pane** for the selected session: title, where it runs, model, compaction and context gauges, tokens with a per-turn sparkline, cost, compactions, PR link, and a **chat log**.
- **Full detail view**, opened from the pane, showing the chat tail in full and scrollable.

## Views

Like htop's tree mode, the table can be arranged in several **views**, cycled with a key. The default view comes from a small config file.

- **Flat**: one row per session.
- **Subagent tree**: each session can fold out the subagents it spawned, nested by who spawned whom. A folded session shows a summary (how many subagents, how many running). An unfolded one shows the running subagents and the most recent finished ones. Running subagents are listed above finished ones at every level (a finished subagent with a running child counts as running), newest first within each, with older finished ones behind a "+N earlier" row at the bottom.
- **By project**: sessions grouped under their repository (worktrees under their main repository), each group foldable, with its own count, cost and number of sessions needing you.
- **By host**: sessions grouped by where they run (an IDE, a Rex session, a tmux session, and so on).

Sorting applies within each group, and groups are ordered by their most urgent member, so anything waiting for you still floats to the top. Search keeps the group headers of matching sessions. Enter on a subagent or group row jumps to the owning session.

Top-level sessions record no parent session, so there is no tree across sessions. Grouping is the closest substitute.

### Pins and nicknames

Attention order answers "what needs me", but some rows matter regardless: the long-running session you keep an eye on, the project you are in today. A **pin** lifts a top-level row above everything else, inbox included. Pins are per view because "top-level" differs by view: a session is top-level in the flat and tree views, a group in the project and host views. Carrying a pin across views would mean guessing, for example whether pinning a session should lift its whole project.

Session pins and nicknames are pruned to live sessions, since their IDs never return. Group pins persist, because a project or host reappears and the user's intent to keep it on top still holds.

A **nickname** is a name the user chose, so it outranks the one Claude Code generated and the directory name. It is a separate field rather than a replacement for the real name, so exports still say what the session is called by the agent. Both live in their own small state file, written only on a key press.

## Pending request

A session waiting on you is more urgent when you know what it asks for, so the detail pane leads with the request, and the footer summarises it when the pane is hidden, or when the full detail view is scrolled past its start.

The transcript has no field for the prompt on screen, only tool calls without a result. lek gathers those across the main thread and every running subagent, ignoring the calls that spawn a subagent: those stay open while the subagent runs, and no prompt waits on them. Exactly one candidate is the request. With several, the terminal shows one prompt at a time and the transcript does not say which, so lek reports the count instead of choosing. Wrong attribution is worse than none, and the same rule applies when nothing is readable.

What is captured depends on the tool, and always with a size cap that records when it cut text, so a later approve action can refuse requests it only half shows. Edits show a path and line counts rather than an excerpt of the change. A plan is the exception: it is the whole point of the request, so it is captured under a much larger cap than other requests, and the panel shows only its first lines while the full detail view shows all of it. Older Claude Code versions put the plan in the tool call; newer ones write it to a plan file and call the tool with nothing in it. lek then reads the file the transcript names, fresh on every refresh so an edited plan is never shown stale, and only when it sits directly in the config directory's plans folder, so a path named in a transcript can never make it read anything else. A plan call counts as a plan even when its text cannot be found; the block then says why instead of showing nothing. A session waiting for an answer shows a question tool call when there is one; otherwise it shows the reason Claude Code reported, verbatim, never the tail of the last answer. The request is kept out of `--json`, like prompts and commands.

## Chat log

The detail pane shows the conversation the way abtop does: the first prompt, a dim `+N messages` row counting what is left out, then the most recent messages, one line each, newest at the bottom. The count in the heading is the true total, dropped messages included. Each line is labelled as you, the agent, or a tool call, so you can read the flow at a glance (asked, answered, then what it ran). The full detail view shows the same first prompt, omitted row and tail wrapped and scrollable. Tool calls are kept whole there, the tool name plus the entire argument (every line of a command, the full path) up to a size cap marked with an ellipsis, while the pane shows only the first line of each. The table's current task keeps its own short one-line form.

The full detail view of a session goes beyond that tail. Keeping every message of every session in memory would grow without bound, so the tail stays small and the whole conversation is loaded only for the view that is open: opening it starts a background read of the session's transcript, which sends one event back, and the result lives in the view's own state and is dropped when the view closes. The read uses the same parser as the live tail, so its entry count equals the tail's total; each entry keeps its size cap, and a hard ceiling on entries keeps the first prompt and the newest ones, with an `older messages not shown` marker when it cut. Until the read arrives the view shows the tail layout with a loading hint. Afterwards it shows the prompt, a `+N messages` row and the latest ten, and `e` expands the messages between and collapses them again. If the tail's total changes while the view is open (the transcript grew), the view reads again and keeps showing the previous history meanwhile. A transcript that cannot be read shows the error in the view next to the tail, never an empty list, and is not retried until the view is reopened. Subagents keep only their tail.

Reading an agent as it works means watching the newest messages, so the full detail view can follow them: it is put at the bottom each time its content is measured, which happens before the frame is drawn, so grown content is never a frame behind. Scrolling up is the way to say you want to stay put, and reaching the bottom again is the way back. Following is a property of the open view; only the configured default outlives it.

A selected subagent gets the same log: the prompt its parent gave it, its replies and its tool calls, read from its own transcript. Every chat keeps a bounded tail, its first entry plus the latest ones (about ten for a session, more for a subagent) with the ones in between dropped but counted, so dozens of them stay cheap. Text that joins an open reply is not a new message. It is read-only and not searchable, and Enter still jumps to the owning session.

## Actions

Besides jumping, lek can act on the selected session, the way abtop can. Actions are for the agent you can see is wrong from the dashboard, such as one stuck in a loop or burning tokens, without hunting for its window first.

**Kill** ends a session's process. It asks for confirmation first and names the session and process it is about to end, because it can't be undone. It sends a polite termination signal, so Claude Code can shut down cleanly, rather than a forced kill. Subagents run inside their session's process and can't be killed on their own, so killing from a subagent row targets the owning session, the same way a jump does.

Before signalling, lek checks that the process ID still belongs to the process it discovered. A process that exited in the meantime may have had its ID reused, and lek must never signal an unrelated process. The result appears on the status line, and the session drops out of the table on the next refresh.

**Open and copy** hand the selected live session's details to the rest of your desktop without leaving lek. Opening the directory runs a command you configure, and opening the pull request uses the platform's default browser opener; both start detached and lek keeps running, which is why terminal programs are out of scope. Copying goes through the platform's native clipboard tool and reports a failure on the status line rather than dropping it.

Nothing runs through a shell. The configured command is split into arguments before the directory is substituted, so a path with spaces or shell syntax stays inside one argument, and the copied `cd` command is quoted for the shell it will be pasted into.

### Answering permission prompts

A plan is answered through a choice rather than a single key. The plan dialog has no stable first option: its numbering and wording vary by terminal, version and mode, and some options are far more consequential than a plain yes, such as bypassing permissions. So `a` on a plan opens a popup with exactly two approvals and a decline, the safer approval highlighted first, and nothing is sent until the user picks one. Closing the popup is not declining: closing sends nothing, declining cancels the dialog. lek then reads the dialog off the screen, finds the option by its wording and presses that option's number. A dialog that is not showing, an option that is missing or a wording that matches twice means nothing is sent. Options that widen the agent's authority are never matched. Cancelling a plan presses Escape, but only after confirming the plan dialog is the one on screen. Reading the screen happens in the background like sending, so the UI never waits on the terminal.

Jumping to a window just to press "yes" is the most common reason to leave the dashboard, so an opt-in setting lets the user allow or deny the selected session's prompt in place. It is the only case where lek writes to an agent's input, which is why it is off by default and why it has no confirmation step but several guards instead.

The answer is a single key sent to the terminal host the agent runs in, to the same located window jumping uses. Allow presses the prompt's first option, so it can only ever allow one call; widening options such as "don't ask again" are never chosen. Deny presses Escape, which rejects the prompt and stops the turn, rather than trying to find a numbered "No".

The guards exist because the transcript does not say which call a prompt belongs to, and the terminal moves on without warning:

- Exactly one pending call must be identified; otherwise lek does not guess.
- The user must be able to read the request, in the panel, the full detail view or the footer summary. A full detail view scrolled past the start of the request shows only the summary, so it is held to the footer's rules.
- A request cut off at the size cap cannot be allowed until the full detail view shows it. Denying is always safe, so it stays available.
- Just before sending, the session is read again and must still wait on the same call the user saw.

Every outcome, including a refusal or a delivery failure, shows in the footer.

## History of finished sessions

The dashboard is about live agents, so a session that ended while lek was closed would otherwise vanish. The history screen brings back recently ended sessions so you can find one and pick it up again. It is a separate screen, so the live table and inbox stay untouched.

History comes from the transcripts Claude Code leaves on disk, not from anything lek recorded. That covers sessions that ended while lek was not running, and it needs no background bookkeeping. Subagent transcripts and sessions that are still live are left out.

Transcripts add up to gigabytes, so the screen is stat-first and lazy. Listing only looks at file names and modification times, which is enough to show rows immediately, newest first. A background worker then reads just the beginning of each transcript (first prompt, title, directory) and its end (last answer, branch, how it stopped), a chunk at a time, and only as far as the selection has scrolled. Nothing loads until the screen is opened, and the UI never waits on a read. Last lines can be huge or half-written, so the end is read with that in mind and an unparseable last line is skipped.

How a session ended is inferred from the last entries and labelled as inferred, because a transcript records what happened, not why it stopped. Only three outcomes are claimed: the last turn ended normally, it ended in an API or tool failure, or it stopped mid-turn. Telling a session that was waiting for you from one whose tool was killed is not possible from a transcript, so lek does not try.

lek never resumes a session itself. It copies the shell command that does, and you run it where you want the session to live.

## Settings

The settings popup edits the config file and applies the result to the running dashboard, so changing a preference never needs a restart or a trip to an editor.

### The popup edits the starting config

The draft is loaded from the saved file, not from the live dashboard. The file describes how lek starts; the live view and sort are a session's wandering. Editing the starting config keeps "what I saved" and "what I see" separate, and one explicit action copies the live arrangement into the draft when that is what the user wants stored.

Saving applies the whole config in both directions: features turn on and off, the history window changes, the notifier is rebuilt. Startup applies the same config through the same path, so a saved setting and a started setting cannot drift apart.

### Why the file is edited in place

Config files are written by hand and carry comments. Regenerating one from the parsed values would erase them on the first save. The writer instead parses the existing file as a document, changes only keys whose meaning differs from what was loaded, and removes keys that equal their default, so the file stays minimal. A file that cannot be edited as config is copied to a backup before it is replaced, so a typo never costs the user their original text.

### Why the notifier is reconfigured in place

A notifier holds the record of which sessions it already announced. Replacing it on every save would forget that record and announce everything again. Settings that change when and how it notifies are handed to the running notifier instead, and it is created or dropped only when notifications are switched on or off.

### Validation shares the parser's rules

Text rows are checked with the same functions the file parser uses, so the popup cannot accept a value the next start would reject. Rows that fail show their error beside them and block saving; the popup never writes a config it could not read back.

## Key decisions

- **New codebase, abtop as reference.** lek is about attention, search and jumping, not quota and port monitoring. A small codebase built for that focus is easier to evolve than a fork. abtop's documented parsing quirks are still reused: transcript offset tracking, partial lines, PID reuse checks.
- **One provider per agent.** Provider logic sits behind a provider trait, which is also the seam tests use. It is not a promise of a plugin system. A session records which agent it belongs to and actions on it dispatch on that agent. Claude Code is the main agent and [OpenCode](#opencode-sessions) is experimental; a provider that fails leaves the others' rows on screen.
- **Alerts live in the TUI, with opt-in notifications.** The inbox count and highlighting are the alert. Desktop notifications are off by default and only run inside the open dashboard: no daemon, so lek stays passive unless asked. They wait out a grace period, stay silent while the terminal has focus, and coalesce sessions that come due together. Commands run without a shell so session names are never interpreted as syntax.
- **No hooks.** The session file already reports why an agent is waiting, so lek needs no changes to the user's Claude settings.
- **Local, and read-only unless asked.** No network beyond this machine and no API keys. Actions on an agent happen only on an explicit key press: confirmed for a kill, guarded for the opt-in permission answers. Pins and nicknames are lek's own state and are written only when set, and the config file is written only when the user saves the settings. Prompt and answer text appear only in the TUI (detail pane, detail view and search), never in exported snapshots.
- **Estimated cost, labelled as such.** A live per-message estimate beats an exact number that only appears after the session ends.

## Out of scope for now

Agents other than Claude Code and OpenCode (see [key decisions](#key-decisions)), Claude Code hooks, a background notification daemon, fuzzy search over finished sessions, resuming dead sessions, selecting a terminal tab inside an IDE, quota/rate-limit panels, remote/SSH hosts.

## Related

- abtop architecture notes: https://github.com/graykode/abtop/blob/main/AGENTS.md
