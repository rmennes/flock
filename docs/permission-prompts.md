# Permission prompts and plans

What lek shows when a session waits for you, and how to answer without leaving the dashboard.

## What a waiting session shows

When a session waits on a permission prompt, the detail panel leads with what it asks for: the full Bash command with its working directory, the path and line counts of an edit, the URL of a web fetch, every argument of any other tool call, or the question and options of a question. A request from a subagent says so. When the transcript cannot tell which of several open tool calls is the prompt, lek says that instead of guessing. With the detail panel hidden (`3`), or with the [full detail view](keys-and-views.md#full-detail-view) scrolled past the start of the request, the footer shows a one-line summary.

## Plans

When an agent in plan mode finishes a plan, its session shows the `plan` state instead of `permission`, ranked just below permission prompts in the inbox. The detail panel leads with the plan in its own titled box ("Plan · ready for review") holding the first lines, with the usual session details below it. `tab` opens the full detail view with the whole plan in that box, a divider, then the details and chat, scrollable with the keys that view already has. Headings are shown bold and bullets as written.

lek reads the plan from the tool call, or, for Claude Code versions that write it to a file, from the plan file in the config directory's `plans` folder that the transcript names; if that file can't be read the box says so. A very long plan is cut at a size cap and ends in `…`. lek shows a session as `plan` only when exactly one open tool call is the plan; otherwise it stays `permission`.

## Answering from the dashboard

This is off by default. With `allow_from_dashboard = true` under [`[actions]`](configuration.md#config-file), `a` allows and `D` denies the permission prompt of the selected session, without jumping to it. There is no confirmation step, so every answer is guarded, and the footer says why when one is refused.

- `a` presses the first option of the prompt, "Yes", which allows that one call. It never picks "don't ask again" or "allow all edits".
- `D` presses Escape, which rejects the prompt and stops the turn.
- Both work only on a session row in the needs-permission or plan state, running in Rex, tmux or cmux. Other terminals and apps show that they are not supported.
- lek must have identified exactly one pending call. With several pending, or none it can read, the keys do nothing and the footer suggests jumping instead.
- The request must be on screen: in the detail panel or full detail view, or in the footer summary when the panel is hidden or the full detail view is scrolled past the start of the request.
- If the request was cut off at the size cap, `a` is refused until you see it in the full detail view: open it with `tab`, or press `g` if you have scrolled down in it. `D` is not affected.
- Just before sending, lek reads the session again. If it no longer waits on the request you saw, nothing is sent and the footer says `request changed — review it`.

The footer offers `a allow` and `D deny` (`a approve plan` and `D cancel plan` for a plan) for each answer that currently passes these guards, and gives the reason for one that does not.

## Approving a plan

A plan is answered differently, because the options of Claude Code's plan dialog differ by terminal, version and mode, and some of them widen what the agent may do. `a` on a `plan` session opens a choice with three options:

1. approve, manually approve edits (highlighted when it opens)
2. approve, use auto mode
3. decline, keep planning

`up` / `down` or `j` / `k` move the highlight, `enter` picks the highlighted option, and `1`, `2` or `3` pick one directly. Nothing is sent until you pick. `esc` closes the choice without sending anything, which is different from decline.

lek then reads the dialog off the terminal screen, finds the option with that wording and presses its number. If the dialog is not on screen, the option is missing (auto mode is not always offered) or the wording is ambiguous, nothing is sent and the footer says why. The options that bypass permissions or clear context are never offered or pressed. Decline, and `D` directly, press Escape, which closes the dialog and keeps the agent in plan mode, after checking that the plan dialog is the one on screen.
