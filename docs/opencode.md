# OpenCode (experimental)

OpenCode sessions appear in the same table as Claude Code sessions. It is experimental: expect gaps, and changes when OpenCode changes.

lek asks OpenCode's background server which sessions exist and what each one is doing. lek connects only to a server that is already running on this machine and never starts one, so without it there are no OpenCode rows. A server that is running but cannot be read is reported in the footer.

## What shows

| OpenCode session | Row |
| --- | --- |
| Working or waiting for you | Always, even with no window |
| Idle, with a window | Yes |
| Idle or errored with no window, or never prompted | No |

The states are `working`, `permission`, `question`, `idle` and `error`, plus `unread` with `track_unread`. A waiting session says what kind of request it is, not what the request contains. A subagent's request shows on the session that started it; subagents get no rows of their own. Once the list holds both agents, an `AG` column marks each row `cc` (Claude Code) or `oc` (OpenCode), and the detail panel names the agent.

## Which window a session is in

OpenCode's server does not say which window shows a session, so lek pairs them. It knows the window when the window was started with `--session`, or when it is the only OpenCode window in the session's directory. With several, the host column says `unclear`, and `enter` says how many windows there are instead of picking one. Windows started with `--server` or `--standalone` talk to another server and are ignored, and `--fork` starts a session the command line does not name.

An idle session has a row only when lek can tell that a window shows it: the window names it with `--session`, or a turn finished in that directory since the window started, or the window was started with `--continue`. A session you open from inside a window, for example from the session list, has no row until it finishes a turn there. A window started with `--session` keeps being paired with that session: a new one you start in it with `/new` shows while it works or waits, but not once it is idle.

Closing a window can leave lek unsure where a session is. If another window could also have run its last turn, the row stays and `enter` says it can't tell whether the window here runs this session, until the session finishes another turn. A window opened afterwards counts only if it names the session with `--session` or was started with `--continue`. Closing a window does not by itself remove the row of a session that a window still open could be showing. Such a row goes once any session in that directory finishes a turn, unless a window can still be paired with it.

Three cases are wrong, and in each lek pairs a session with a window that does not show it:

- A session keeps working after you close its window. Once it finishes the turn, another OpenCode window in the same directory is taken for it.
- You closed the window before lek started, so lek never saw it.
- An `opencode run` finishes in the directory of an open window, which is then taken for its session.

## Not available yet

- Stopping a session: `x` says it is not supported.
- Tokens, cost, context, the chat log and what a permission prompt asks for. The header total counts Claude Code only, with a `+` to say so.
- Answering permission prompts from the dashboard, and [history](keys-and-views.md#history).
