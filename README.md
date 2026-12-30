<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/logo-dark.svg">
    <img alt="lek" src="assets/logo.svg" width="250">
  </picture>
</p>

lek is a terminal dashboard for the AI coding agents running on your machine. It answers three questions about each one — *where is it, what is it doing, and is it waiting for me?* — and jumps you straight to its window when it needs you.

It supports Claude Code today. The agents can run anywhere: terminal panes, IDE terminals, or SDK hosts.

![A session starts waiting for permission, moves to the top of the lek dashboard, and is selected to show the command it asks to run](assets/demo.gif)

## Why lek

Running many agents in parallel turns into a polling chore. You cycle through windows looking for the one blocked on a permission prompt while the others sit idle. lek puts the sessions that need you at the top, as an inbox.

- **Waiting is known, not guessed.** lek reads the status Claude Code records for each session, so a permission prompt never looks like a long build. When that status is missing, lek falls back to transcript heuristics and marks the result as a guess.
- **Search.** Fuzzy search over session names, titles, directories, branches and prompts.
- **Jump.** Enter brings the agent's window to the front: Rex, tmux, Zellij, cmux, iTerm2, Ghostty, kitty, WezTerm, JetBrains IDEs, VS Code, Cursor and desktop apps.
- **Usage at a glance.** Tokens, estimated cost, context fill and distance to auto-compaction for every session.
- **Views.** A flat list, a subagent tree, or sessions grouped by project or by host. Select a subagent in the tree to read its chat: the prompt it was given, its replies and its tool calls, in the detail panel or, with `tab`, the full detail view.
- **Local and read-only.** No network, no API keys, no changes to your Claude Code settings. The only actions that change anything are a confirmed kill, the small file of your pins and nicknames when you set one, if you turn on `track_unread` the small file of what you have seen, and, only if you turn on `[actions] allow_from_dashboard`, answering a permission prompt.

The reasoning behind these choices is in the [design doc](docs/design.md).

![The lek dashboard: usage and context panels, the session table with two sessions waiting for you, and the selected session's details and chat](assets/screenshots/dashboard.png)

| Search | Grouped by project | Full detail view |
| --- | --- | --- |
| ![Fuzzy search narrowing the table to matching sessions](assets/screenshots/search.png) | ![Sessions grouped by project, with per-project cost and how many need you](assets/screenshots/project-view.png) | ![The full detail view with the session's chat log](assets/screenshots/detail.png) |

## Requirements

- macOS or Linux. Which jumps work where is listed under [supported terminals and editors](#supported-terminals-and-editors).
- Claude Code.
- Rust 1.95 or newer to build from source.

## Supported terminals and editors

| Where the agent runs | Enter lands on | macOS | Linux | Needs |
|---|---|---|---|---|
| Rex | the pane | yes | yes | |
| cmux | the workspace | yes | yes | |
| tmux | the pane | yes | yes | |
| Zellij | the pane | yes | yes | Zellij 0.44.1 or newer |
| kitty | the window | yes | yes | kitty 0.27 or newer with [remote control](#kitty-remote-control) |
| WezTerm | the pane | yes | yes | WezTerm 20230408 or newer |
| iTerm2 | the tab | yes | no | |
| Ghostty | the tab | yes | no | Ghostty 1.4 or newer with AppleScript left on (the default) |
| JetBrains IDEs | the project window | yes | no | |
| VS Code, Cursor | the project window | yes | no | |
| Other desktop apps | the app | yes | no | |

- **WezTerm:** on Linux, and between several WezTerm windows or workspaces, you switch to the window yourself.
- **Zellij:** from outside Zellij on macOS, the jump also brings forward the app the session was started from. Inside a VS Code or Cursor terminal, the jump goes to the editor window.
- **VS Code and Cursor:** the project folder is the nearest `.vscode` or `.git` above the agent's directory. It is a guess: if it is not the folder you have open, it opens in a new window and your other windows are left alone.

### kitty remote control

The narrowest setup allows nothing but focusing windows without asking you. Add it to `kitty.conf` and restart kitty:

```conf
allow_remote_control password
remote_control_password "" focus-window
listen_on unix:/tmp/kitty
```

This is not a hard limit on other actions: as always in password mode, a program that sends a password kitty does not know, even one on a remote machine writing to a kitty terminal, makes kitty ask you whether to allow it.

If you already use `allow_remote_control yes`, `socket` or `socket-only` with `listen_on`, that works as it is. With `allow_remote_control password` you need the `remote_control_password ""` line, even if you have named passwords. lek never sends a remote-control password, and it recognises kitty by the default `term xterm-kitty`.

## Install

```sh
brew install rmennes/tap/lek
```

Or build it with Cargo:

```sh
cargo install --git https://github.com/rmennes/lek
```

Or download a prebuilt binary (macOS on Apple silicon, or Linux x86_64) from the
[latest release](https://github.com/rmennes/lek/releases/latest) and put `lek` on your `PATH`.
On an Intel Mac, build it with Cargo.

Or from a clone:

```sh
just install    # or: cargo install --path .
```

### Upgrading from flock

lek was called flock up to version 0.8. It does not read the old folders, so move them once to keep your settings, pins and nicknames:

```sh
mv "${XDG_CONFIG_HOME:-$HOME/.config}/flock" "${XDG_CONFIG_HOME:-$HOME/.config}/lek"
mv "${XDG_STATE_HOME:-$HOME/.local/state}/flock" "${XDG_STATE_HOME:-$HOME/.local/state}/lek"
```

## Usage

```sh
lek                   # open the dashboard
lek --view project    # start in a view: flat, tree, project or host
lek --exit-on-jump    # quit after jumping, for running lek as a popup; stays open to show why a tab was missed
lek --json            # print the current sessions as JSON and exit
```

The `--json` output leaves out prompts, answers, shell commands and the pending request, so it is safe to pipe elsewhere.

When a session waits on a permission prompt, the detail panel leads with what it asks for: the full Bash command with its working directory, the path and line counts of an edit, the URL of a web fetch, or the question and options of a question. A request from a subagent says so. When the transcript cannot tell which of several open tool calls is the prompt, lek says that instead of guessing. With the detail panel hidden (`3`), the footer shows a one-line summary.

When an agent in plan mode finishes a plan, its session shows the `plan` state instead of `permission`, ranked just below permission prompts in the inbox. The detail panel leads with the plan in its own titled box ("Plan · ready for review") holding the first lines, with the usual session details below it; `tab` opens the full detail view with the whole plan in that box, a divider, then the details and chat, scrollable with the keys that view already has. Headings are shown bold and bullets as written. lek reads the plan from the tool call, or, for Claude Code versions that write it to a file, from the plan file in the config directory's `plans` folder that the transcript names; if that file can't be read the box says so. A very long plan is cut at a size cap and ends in `…`. lek shows a session as `plan` only when exactly one open tool call is the plan; otherwise it stays `permission`. With `allow_from_dashboard` on, `a` on a plan opens a small choice and `D` cancels the plan dialog; see [Answering permission prompts](#answering-permission-prompts).

### Keys

| Key | Action |
| --- | --- |
| `j` / `k` (or `down` / `up`) | Move the selection |
| `pgup` / `pgdn` | Move the selection a page |
| `l` / `right` | Expand the selected group or subagent tree |
| `h` / `left` | Collapse it, or select the parent row |
| `+` / `-` | Expand / collapse every group and tree |
| `enter` | Jump to the selected agent |
| `n` / `N` | Next / previous session waiting for you, or unread with `track_unread` |
| `/` | Search |
| `tab` / `i` | Open the full detail view |
| `v` | Cycle the view |
| `space` | Fold or unfold a group or subagent tree |
| `s` / `S` | Cycle the sort column / reverse it |
| `1` `2` `3` | Show or hide the usage, context and detail panels |
| `d` | Dismiss the selected unread session without jumping (needs `track_unread`) |
| `a` / `D` | Allow once / deny the selected session's permission prompt; on a plan, choose how to approve it / cancel it (needs `allow_from_dashboard`) |
| `x` | Kill the selected session, after confirmation |
| `p` | Pin or unpin the selected top-level row (a session in the flat and tree views, a group in the project and host views) |
| `r` | Set a nickname for the selected session; an empty one clears it |
| `o` | Open the selected session's directory with `[actions] open_command` |
| `O` | Open the selected session's pull request in the browser |
| `y` | Copy the path, branch, PR URL or a `cd` command, from a small menu |
| `,` | Edit the settings and save them to the config file (see [Settings](#settings)) |
| `H` | Browse sessions that have ended (see [History](#history)) |
| `?` | Show every key; on a short terminal scroll with `↑`/`↓` and `pgup`/`pgdn` |
| `q` | Quit |

In the full detail view, `j` / `k` scroll by line, `pgup` / `pgdn` by page, `g` / `G` (or `home` / `end`) jump to the top or bottom, `e` shows or hides the messages between the first prompt and the latest ten (the full history loads in the background when the view opens, so it follows a moment later), and `esc`, `tab` or `q` go back. In history, `g` / `G` select the first or last session, `/` filters, `y` copies the command that resumes the selected session, and `esc`, `q` or `H` go back (`esc` first clears an active filter).

The footer shows only the keys that work for the selected row, most useful first, and clips at the end of a narrow terminal; `?` lists every key of the screen you are on. The footer and `?` read the same table of bindings as the key handling, so they always agree. A message about what a key did, such as `copied path`, stays until you press a key or a few seconds pass. A jump or an answer still in flight stays until it finishes.

### Configuration

lek reads an optional config file, which you can also edit from inside lek with `,` (see [Settings](#settings)), at `$XDG_CONFIG_HOME/lek/config.toml`, or `~/.config/lek/config.toml`:

```toml
view = "tree"        # flat, tree, project or host
sort = "attention"   # attention, name, age, compaction, context, tokens or cost
track_unread = false # tell finished-and-unseen sessions apart from idle ones
track_cost = false   # show the cost lek observed over the last 30 days in the header
history_days = 7     # how far back the history screen looks
history_limit = 100  # the most sessions the history screen lists

[columns]
show = ["repo"]          # turn on columns that are off by default
hide = ["dir", "host"]   # never show these, at any width

[panels]
hide = ["usage"]         # start with these panels hidden: usage, context or detail

[notify]
enabled = false          # notify when a session needs you while lek is not in focus
on = ["permission", "plan", "answer", "error"]   # also: "finished" (needs track_unread)
after_secs = 10          # a session must stay in the state this long
bell = false             # also ring the terminal bell
command = ""             # custom command; empty uses the platform default

[actions]
allow_from_dashboard = false  # let a and D answer a permission prompt from the dashboard
open_command = "goland {dir}"  # what `o` runs; empty by default
```

Column names are `state`, `name`, `repo`, `dir`, `branch`, `host`, `model`, `cmp`, `ctx`, `tokens`, `cost`, `age` and `task`. Every column except `repo` is on by default; `state` and `name` can't be hidden. On a narrow terminal the least important columns drop out, and the table's title says how many.

The number keys only change the current session; `[panels]` sets which panels start hidden. A hidden panel's space goes to the session table, and a panel that doesn't fit stays hidden even when switched on.

#### Settings

Press `,` on the dashboard to edit every key of the config file without leaving lek. The popup is grouped like the file (General, Columns, Panels, Notifications, Actions) and starts from what is saved, not from what the dashboard shows right now.

- `j` / `k` move between rows; `h` / `l` change a choice, step a number or flip a switch; `space` flips a switch or steps a choice.
- `enter` edits a text or number in place, or opens a checklist for the columns, hidden panels and `notify.on`. A text that does not parse shows its error beside the row, and saving waits until it is fixed.
- `c` copies the view, sort, columns and panels as they are now into the draft, so you can store an arrangement you reached by hand.
- `s` saves and applies everything at once, with no restart; `esc` discards the draft and writes nothing.
- A row that still has its default value is dimmed, so what you changed stands out.
- Turning on `allow_from_dashboard` asks for confirmation first, because it lets lek answer agents' permission prompts.

Saving edits the file in place: your comments and layout stay, and a key that equals its default is removed rather than written. A file that is not valid config is shown with a warning when the popup opens; saving then copies it to `config.toml.bak` and writes a fresh file. If neither `XDG_CONFIG_HOME` nor `HOME` is set there is nowhere to save, and the popup says so.

#### Notifications

With `[notify] enabled = true`, lek sends a desktop notification when a session has needed you for `after_secs` seconds: waiting for permission, a plan ready for review, waiting for an answer, or errored. A session counts as errored when its last turn ended on an API error, such as an overloaded or rate-limited reply, until you send a new prompt. Add `"finished"` to `on` to be told about finished-and-unseen sessions too; that state only exists with `track_unread = true`.

Notifications only come from a running lek; there is no background mode. Answering a session within the grace period means no notification, and a session notifies once per time it enters the state. Sessions that come due together share one notification, such as "3 sessions need you". Sessions already waiting when lek starts are not notified about.

lek stays silent while its terminal window has focus, whichever row is selected. It learns about focus from the terminal's focus reporting, which iTerm2, Rex, kitty, WezTerm, Alacritty and tmux (with `focus-events on`) send. If your terminal never reports focus, lek counts as unfocused and always notifies.

By default lek uses `osascript` on macOS and `notify-send` on Linux. With `command` set, lek runs it without a shell: the line is split into arguments on whitespace, single or double quotes group words (an unterminated quote is a config error, and the same applies to `[actions] open_command`), and `{name}`, `{state}` and `{count}` are replaced inside each argument, so a session name can't inject anything. A failed notification is shown in the footer.

#### Answering permission prompts

With `allow_from_dashboard = true`, `a` allows and `D` denies the permission prompt of the selected session, without jumping to it. There is no confirmation step, so every answer is guarded, and the footer says why when one is refused.

- `a` presses the first option of the prompt, "Yes", which allows that one call. It never picks "don't ask again" or "allow all edits".
- `D` presses Escape, which rejects the prompt and stops the turn.
- Both work only on a session row in the needs-permission or plan state, running in Rex, tmux or cmux. Other terminals and apps show that they are not supported.
- lek must have identified exactly one pending call. With several pending, or none it can read, the keys do nothing and the footer suggests jumping instead.
- The request must be on screen: in the detail panel or full detail view, or in the footer summary when the panel is hidden.
- If the request was cut off at the size cap, `a` is refused until you open the full detail view with `tab`. `D` always works.
- Just before sending, lek reads the session again. If it no longer waits on the request you saw, nothing is sent and the footer says `request changed — review it`.

The `a allow  D deny` hints appear in the footer only while every guard passes.

##### Plans

A plan is answered differently, because the options of Claude Code's plan dialog differ by terminal, version and mode, and some of them widen what the agent may do. `a` on a `plan` session opens a choice with three options: "approve, manually approve edits" (highlighted when it opens), "approve, use auto mode" and "decline, keep planning". `↑`/`↓` or `j`/`k` move the highlight, `enter` picks the highlighted option, and `1`, `2` or `3` pick one directly. Nothing is sent until you pick; `esc` closes the choice without sending anything, which is different from decline. lek then reads the dialog off the terminal screen, finds the option with that wording and presses its number. If the dialog is not on screen, the option is missing (auto mode is not always offered) or the wording is ambiguous, nothing is sent and the footer says why. The options that bypass permissions or clear context are never offered or pressed. Decline, and `D` directly, press Escape, which closes the dialog and keeps the agent in plan mode, after checking that the plan dialog is the one on screen.

#### Open and copy

`o` runs `open_command` on the selected live session's directory and leaves lek running, so it suits editors and file managers rather than terminal programs. It is split into a program and arguments the same way as `[notify] command` (see above), and `{dir}` is replaced inside each argument, including a quoted one such as `'--folder={dir}'`; no shell is involved, so a path can't inject anything. With no `open_command`, `o` says to set one. `O` opens the session's pull request with `open` on macOS and `xdg-open` on Linux.

`y` opens a menu to copy the path, branch, PR URL or a shell-quoted `cd <path>`; entries the session has no data for are dimmed. Copying uses `pbcopy` on macOS and the first of `wl-copy`, `xclip` and `xsel` found on Linux. The footer reports `copied`, or why it couldn't.

#### Unread sessions

Claude Code reports a session as idle once a turn ends, so an agent that finished, or ended its answer with "Shall I proceed?", looks the same as one you dealt with hours ago. With `track_unread = true`, a session that finished a turn you haven't looked at shows as `unread`, ranked just below errors and above working sessions. `n` / `N` visit unread sessions along with the ones waiting for you.

Jumping to a session marks it seen, and so does `d`, which dismisses an unread session without jumping. It turns unread again the next time it finishes a turn. A trailing `?` in the state (`unread ?`) means the last answer ends in a question; those come first among the unread sessions. That check is a guess, so it only orders and marks.

Only sessions whose state Claude Code reported itself can be unread, never ones lek inferred. The first time you turn the option on, every session that is already idle counts as seen. lek keeps what you have seen in `$XDG_STATE_HOME/lek/seen.json`, or `~/.local/state/lek/seen.json`: session IDs and timestamps, pruned to the live sessions whenever it is written. A file lek can't read is shown in the footer and unread tracking stays off until you fix or delete it. With the option off, lek never touches the file.

#### Pins and nicknames

A pinned row stays above everything else in its view, sessions that need you included, and shows a `★`. Pins belong to a view: a pinned session only counts in the flat and tree views, where it is a top-level row, and a pinned project or host only in its own view. Pinned rows keep the usual order among themselves, `n` / `N` still visit every session, and while a search ranks the rows by relevance the pins wait.

A nickname replaces the name shown in the table, the detail pane and notifications, and search matches it. It wins over the title Claude Code generated and over the directory name. `--json` keeps the real `name` and adds the nickname as `nickname`.

lek keeps both in `$XDG_STATE_HOME/lek/marks.json`, or `~/.local/state/lek/marks.json`, and writes it only when you pin or rename. Session pins and nicknames are pruned to the live sessions on every write; project and host pins stay until you unpin them. A file lek can't read is shown in the footer, pins and nicknames stay off, and the file is left alone.

#### Observed cost

With `track_cost = true`, the top right of the header shows the cost lek has observed over the last 30 days, such as `30d ≈$412.80 · since Dec 9`.

This is not the total cost of your Claude usage. It is only the cost lek could observe:

- It starts at zero when you first turn the option on. The header shows `since <date>` until tracking is 30 days old.
- Spend made while lek was not running is missed, and so is spend a session made before lek first saw it.
- It only covers sessions lek discovered.
- It is an estimate at API list prices, like the cost column. A trailing `+` means some usage had no known price, so the real figure is higher.

lek books each session's growth in cost on the day it saw it, so a restart does not count a running session twice. Days are UTC. The figures live in a small file in lek's state directory, next to the unread-tracking file, and are dropped after 30 days. A file lek can't read or write is shown in the footer. With the option off, lek never touches it, and on a terminal too narrow for the figure the header leaves it out.

#### History

`H` opens a list of sessions that have ended, newest first, read from Claude Code's transcripts. It includes sessions that ended while lek was not running, and leaves out subagents and sessions that are still live. Each row shows the title (or the first prompt), project, branch, duration, how it ended and how long ago. The panel below shows the first prompt, the last answer, the directory, the branch and the pull request when known.

Nothing is read until you press `H`. The list appears at once from file names and times, and rows fill in as lek reads the start and end of each transcript, so a row can show `loading…` for a moment. `/` filters the list by title, first prompt, directory, branch or session id, case-insensitively; `enter` keeps the filter and `esc` clears it. `pgup` and `pgdn` move a page. `y` copies the command that resumes the selected session, `cd <directory> && claude --resume <id>`; lek never runs it. `esc`, `q` or `H` goes back.

How a session ended is a guess from the end of its transcript: `finished` when the last turn ended normally, `errored` when it ended in an API or tool failure, and `interrupted` when it stopped mid-turn. The transcript doesn't say why, so `interrupted` makes no claim about the cause.

Copying uses `pbcopy` on macOS, and `wl-copy`, `xclip` or `xsel` on Linux.

## Development

The common tasks are in the [justfile](justfile):

```sh
just run            # run against the agents on this machine
just demo           # run on fictional sessions, no live agents needed
just test
just fix            # apply the formatter and clippy's automatic fixes
just check          # formatting, clippy, docs and tests, as CI runs them
just coverage       # fail under the line-coverage floor; needs cargo-llvm-cov
just screenshots    # re-record the README screenshots (needs vhs)
just animation      # re-record the README animation (needs vhs)
```

`just demo` builds the example behind the `demo-support` Cargo feature, which exposes fictional sessions that the normal build leaves out.

To report a problem or send a change, see [CONTRIBUTING](CONTRIBUTING.md). Contributors, human or AI, should then read [AGENTS.md](AGENTS.md): the module layout, the rules the architecture test enforces, and the conventions to keep.

Releases are cut by merging the release PR; see [docs/releasing.md](docs/releasing.md).

## Acknowledgements

lek's dashboard layout takes its inspiration from [abtop](https://github.com/graykode/abtop).

## License

[MIT](LICENSE)
