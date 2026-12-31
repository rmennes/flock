# Keys and views

How to read the dashboard and move around in it. For how tokens, the cache, context and compaction work, see [agent concepts](concepts.md).

![The lek dashboard: usage and context panels, the session table with two sessions waiting for you, and the selected session's details and chat](../assets/screenshots/dashboard.png)

## Session states

The state column says whether a session is waiting for you.

| State | Meaning |
| --- | --- |
| `permission` | A permission prompt is open |
| `plan` | A plan is ready for review |
| `question` | The agent waits for an answer |
| `error` | The last turn ended on an API error |
| `unread` | A turn finished that you have not looked at; only with [unread tracking](configuration.md#unread-sessions) |
| `working` | The agent is busy |
| `background` | The turn is over, but a background command or async agent is still running |
| `idle` | Nothing is going on |

A `?` directly after a state, such as `working?`, means lek guessed it because Claude Code did not report one.

## Views

`v` cycles four views: a flat list, a tree that unfolds each session's subagents, and sessions grouped by project or by host. Select a subagent in the tree to read its chat: the prompt it was given, its replies and its tool calls, in the detail panel or, with `tab`, the full detail view. An MCP tool call reads as `server › tool` followed by its arguments, with long values shortened, nested ones collapsed, and values whose names look like secrets masked. The request a session is waiting on is never masked, so you see what you are approving.

## Dashboard keys

| Key | Action |
| --- | --- |
| `j` / `k` (or `down` / `up`) | Move the selection |
| `pgup` / `pgdn` | Move the selection a page |
| `l` / `right` | Expand the selected group or subagent tree |
| `h` / `left` | Collapse it, or select the parent row |
| `+` / `-` | Expand / collapse every group and tree |
| `space` | Fold or unfold a group or subagent tree |
| `enter` | Jump to the selected agent; on a group of several sessions or a `+N earlier` row, unfold it |
| `n` / `N` | Next / previous session that needs you: waiting, errored or unread |
| `/` | [Search](#search) |
| `tab` / `i` | Open the [full detail view](#full-detail-view) |
| `v` | Cycle the view |
| `s` / `S` | Cycle the sort column / reverse it |
| `1` `2` `3` | Show or hide the usage, context and detail panels |
| `d` | Dismiss the selected unread session without jumping (needs `track_unread`) |
| `a` / `D` | [Allow once / deny](permission-prompts.md#answering-from-the-dashboard) the selected session's permission prompt; on a plan, choose how to approve it / cancel it (needs `allow_from_dashboard`) |
| `x` | Kill the selected session; `y` confirms, any other key cancels (not yet for [OpenCode](opencode.md)) |
| `p` | [Pin or unpin](#pins-and-nicknames) the selected top-level row |
| `r` | [Set a nickname](#pins-and-nicknames) for the selected session |
| `o` | [Open the directory](#open-and-copy) of the selected session |
| `O` | Open the selected session's pull request in the browser |
| `y` | [Copy](#open-and-copy) from a small menu |
| `,` | [Edit the settings](configuration.md#settings-popup) |
| `H` | [Browse Claude Code sessions that have ended](#history) |
| `?` | Show every key, with a [glossary](glossary.md) on a second tab (`tab`); on a short terminal scroll with `up` / `down` and `pgup` / `pgdn`, close with `?`, `q` or `esc` |
| `q` | Quit (`ctrl-c` quits from anywhere) |

The footer shows only the keys that work for the selected row, most useful first, and clips at the end of a narrow terminal; `?` lists every key of the screen you are on. Both read the same table of bindings as the key handling, so they always agree. A message about what a key did, such as `copied path`, stays until you press a key or a few seconds pass. A jump or an answer still in flight stays until it finishes.

## Search

`/` narrows the list as you type, ranked by relevance. `up` / `down` (or `ctrl-p` / `ctrl-n`) and `pgup` / `pgdn` move the selection, `enter` jumps to it and `esc` closes the search.

## Full detail view

`j` / `k` scroll by line, `pgup` / `pgdn` by page, and `g` / `G` (or `home` / `end`) jump to the top or bottom. `e` shows or hides the messages between the first prompt and the latest ten; the full history loads in the background when the view opens, so it follows a moment later.

`f` follows the newest messages: the view jumps to the bottom and stays there as messages arrive, and the bottom border says `following`. Scrolling to the bottom, or `G` / `end`, starts following too; scrolling up, or `g` / `home`, stops it. [`[detail] follow`](configuration.md#detail-view) makes the view open that way. While the view is scrolled past the start of a [pending request](permission-prompts.md), by following or by hand, the footer summarises it.

`enter` jumps to the agent, the session keys (`o`, `O`, `y`, `x`, `a`, `D`) work here too, and `esc`, `tab` or `q` go back.

## Pins and nicknames

A pinned row stays above everything else in its view, sessions that need you included, and shows a `★`. Pins belong to a view: a pinned session only counts in the flat and tree views, where it is a top-level row, and a pinned project or host only in its own view. Pinned rows keep the usual order among themselves, `n` / `N` still visit every session, and while a search ranks the rows by relevance the pins wait.

A nickname replaces the name shown in the table, the detail panel and notifications, and search matches it. It wins over the title Claude Code generated and over the directory name. `enter` saves it, `esc` discards it, and an empty one clears it. `--json` keeps the real `name` and adds the nickname as `nickname`.

Session pins and nicknames are dropped once the session is gone; project and host pins stay until you unpin them. lek writes [its marks file](configuration.md#files-lek-writes) only when you pin or rename. A file it can't read is shown in the footer, pins and nicknames stay off, and the file is left alone.

## Open and copy

`o` runs [`open_command`](configuration.md#open-command) on the selected live session's directory and leaves lek running. With no `open_command`, `o` says to set one. `O` opens the session's pull request with `open` on macOS and `xdg-open` on Linux.

`y` opens a menu: `p` copies the path, `b` the branch, `u` the PR URL and `c` a shell-quoted `cd <path>`. Entries the session has no data for are dimmed, and `esc`, `q` or `y` close the menu. Copying uses `pbcopy` on macOS and the first of `wl-copy`, `xclip` and `xsel` found on Linux. The footer reports `copied`, or why it couldn't.

## History

`H` opens a list of sessions that have ended, newest first, read from Claude Code's transcripts. It includes sessions that ended while lek was not running, and leaves out subagents and sessions that are still live. Each row shows the title (or the first prompt), project, branch, duration, how it ended and how long ago. The panel below shows the first prompt, the last answer, the directory, the branch and the pull request when known. How far back it looks and how many sessions it lists are [settings](configuration.md#config-file).

Nothing is read until you press `H`. The list appears at once from file names and times, and rows fill in as lek reads the start and end of each transcript, so a row can show `loading…` for a moment.

| Key | Action in history |
| --- | --- |
| `j` / `k`, `pgup` / `pgdn` | Move the selection |
| `g` / `G` | Select the first or last session |
| `/` | Filter by title, first prompt, directory, branch or session id, ignoring case; `enter` keeps the filter, `esc` clears it |
| `y` | Copy the command that resumes the session, `cd <directory> && claude --resume <id>`; lek never runs it |
| `esc`, `q` or `H` | Go back; `esc` first clears an active filter |

How a session ended is a guess from the end of its transcript: `finished` when the last turn ended normally, `errored` when it ended in an API or tool failure, and `interrupted` when it stopped mid-turn. The transcript doesn't say why, so `interrupted` makes no claim about the cause.
