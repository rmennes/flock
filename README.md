<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/logo-dark.svg">
    <img alt="lek" src="assets/logo.svg" width="250">
  </picture>
</p>

lek is a terminal dashboard for the AI coding agents running on your machine. It answers three questions about each one — *where is it, what is it doing, and is it waiting for me?* — and jumps you to its window when it needs you.

It supports Claude Code, and [OpenCode](#opencode-experimental) experimentally. The agents can run anywhere: terminal panes, IDE terminals, or SDK hosts.

![A session starts waiting for permission, moves to the top of the lek dashboard, and is selected to show the command it asks to run](assets/demo.gif)

| Search | Grouped by project | Full detail view |
| --- | --- | --- |
| ![Fuzzy search narrowing the table to matching sessions](assets/screenshots/search.png) | ![Sessions grouped by project, with per-project cost and how many need you](assets/screenshots/project-view.png) | ![The full detail view with the session's chat log](assets/screenshots/detail.png) |

## Why lek

Running many agents in parallel turns into a polling chore. You cycle through windows looking for the one blocked on a permission prompt while the others sit idle. lek puts the sessions that need you at the top, as an inbox.

- **Waiting is known, not guessed.** lek reads the status Claude Code records for each session, so a permission prompt never looks like a long build. When that status is missing, lek falls back to transcript heuristics and marks the result as a guess.
- **See what is asked.** The command, edit, question or plan a session waits on is shown in the dashboard, and in some terminals you can [answer it there](docs/permission-prompts.md).
- **Jump and search.** Enter takes you to the agent's pane, tab or window. Fuzzy search covers names, titles, directories, branches and prompts.
- **Usage at a glance.** Tokens, estimated cost, context fill and distance to auto-compaction for every session.
- **Local.** No network, no API keys, no changes to your Claude Code settings. lek writes only its own config and state files, and acts on an agent only when you press a key.

Claude Code has a built-in [agent view](https://code.claude.com/docs/en/agent-view) (`claude agents`) for your background sessions, which it can also start and manage. Interactive sessions open in other terminals don't appear there until you background them. lek watches those sessions where they already run.

The reasoning behind lek's choices is in the [design doc](docs/design.md).

## OpenCode (experimental)

OpenCode sessions appear in the same table as Claude Code sessions. It is experimental: expect gaps, and changes when OpenCode changes.

lek asks OpenCode's background server which sessions exist and what each one is doing. lek connects only to a server that is already running on this machine and never starts one, so without it there are no OpenCode rows. A server that is running but cannot be read is reported in the footer.

### What shows

| OpenCode session | Row |
| --- | --- |
| Working or waiting for you | Always, even with no window |
| Idle, with a window | Yes |
| Idle or errored with no window, or never prompted | No |

The states are `working`, `permission`, `question`, `idle` and `error`, plus `unread` with `track_unread`. A waiting session says what kind of request it is, not what the request contains. A subagent's request shows on the session that started it; subagents get no rows of their own. Once the list holds both agents, an `AG` column marks each row `cc` (Claude Code) or `oc` (OpenCode), and the detail panel names the agent.

### Which window a session is in

OpenCode's server does not say which window shows a session, so lek pairs them. It knows the window when the window was started with `--session`, or when it is the only OpenCode window in the session's directory. With several, the host column says `unclear`, and `enter` says how many windows there are instead of picking one. Windows started with `--server` or `--standalone` talk to another server and are ignored, and `--fork` starts a session the command line does not name.

An idle session has a row only when lek can tell that a window shows it: the window names it with `--session`, or a turn finished in that directory since the window started, or the window was started with `--continue`. A session you open from inside a window, for example from the session list, has no row until it finishes a turn there. A window started with `--session` keeps being paired with that session: a new one you start in it with `/new` shows while it works or waits, but not once it is idle.

Closing a window can leave lek unsure where a session is. If another window could also have run its last turn, the row stays and `enter` says it can't tell whether the window here runs this session, until the session finishes another turn. A window opened afterwards counts only if it names the session with `--session` or was started with `--continue`. Closing a window does not by itself remove the row of a session that a window still open could be showing. Such a row goes once any session in that directory finishes a turn, unless a window can still be paired with it.

Three cases are wrong, and in each lek pairs a session with a window that does not show it:

- A session keeps working after you close its window. Once it finishes the turn, another OpenCode window in the same directory is taken for it.
- You closed the window before lek started, so lek never saw it.
- An `opencode run` finishes in the directory of an open window, which is then taken for its session.

### Not available yet

- Stopping a session: `x` says it is not supported.
- Tokens, cost, context, the chat log and what a permission prompt asks for. The header total counts Claude Code only, with a `+` to say so.
- Answering permission prompts from the dashboard, and [history](#history).

## Install

You need macOS or Linux, and Claude Code.

```sh
brew install rmennes/tap/lek
```

Or build it with Cargo, which needs Rust 1.95 or newer:

```sh
cargo install --git https://github.com/rmennes/lek
```

Or download a prebuilt binary (macOS on Apple silicon, or Linux x86_64) from the [latest release](https://github.com/rmennes/lek/releases/latest) and put `lek` on your `PATH`. On an Intel Mac, build it with Cargo. From a clone, run `just install` or `cargo install --path .`.

### Upgrading from flock

lek was called flock up to version 0.8. It does not read the old folders, so move them once to keep your settings, pins and nicknames:

```sh
mv "${XDG_CONFIG_HOME:-$HOME/.config}/flock" "${XDG_CONFIG_HOME:-$HOME/.config}/lek"
mv "${XDG_STATE_HOME:-$HOME/.local/state}/flock" "${XDG_STATE_HOME:-$HOME/.local/state}/lek"
```

## First run

Run `lek`. Your running Claude Code sessions appear, with the ones that need you on top.

| Key | Action |
| --- | --- |
| `j` / `k` or `down` / `up` | Move the selection |
| `enter` | Jump to the selected agent |
| `n` / `N` | Next / previous session that needs you |
| `/` | Search |
| `tab` | Open the full detail view |
| `v` | Cycle the view: flat, tree, project, host |
| `,` | Edit the settings |
| `?` | Show every key |
| `q` | Quit |

## Supported terminals and editors

| Where the agent runs | Enter lands on | macOS | Linux | Needs |
|---|---|---|---|---|
| Rex | the pane | yes | yes | |
| cmux | the workspace | yes | yes | |
| tmux | the pane | yes | yes | |
| Zellij | the pane | yes | yes | Zellij 0.44.1 or newer |
| kitty | the window | yes | yes | kitty 0.27 or newer with [remote control](docs/terminals.md#kitty-remote-control) |
| WezTerm | the pane | yes | yes | WezTerm 20230408 or newer |
| iTerm2 | the tab | yes | no | |
| Ghostty | the tab | yes | no | Ghostty 1.4 or newer with AppleScript left on (the default) |
| JetBrains IDEs | the project window | yes | no | |
| VS Code, Cursor | the project window | yes | no | |
| Other desktop apps | the app | yes | no | |

Some of these have limits, such as what tmux, Zellij or WezTerm leave you to do yourself; see the [terminal notes](docs/terminals.md).

## Guides

- [Keys and views](docs/keys-and-views.md): every key, the views, session states, search, pins and history.
- [Configuration](docs/configuration.md): command-line flags, the config file, the settings popup, notifications, unread tracking and observed cost.
- [Permission prompts and plans](docs/permission-prompts.md): what lek shows for a waiting session, and answering from the dashboard.
- [Terminals and editors](docs/terminals.md): notes per terminal and kitty setup.

## Development and contributing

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

To report a problem or send a change, see [CONTRIBUTING](CONTRIBUTING.md). Contributors, human or AI, should then read [AGENTS.md](AGENTS.md): the module layout, the rules the architecture test enforces, and the conventions to keep. Releases are cut by merging the release PR; see [docs/releasing.md](docs/releasing.md).

## Acknowledgements

lek's dashboard layout takes its inspiration from [abtop](https://github.com/graykode/abtop).

## License

[MIT](LICENSE)
