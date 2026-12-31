# Configuration

lek works without any configuration. This page covers the command-line flags, the config file and the opt-in features it turns on.

## Command-line flags

```sh
lek                   # open the dashboard
lek --view project    # start in a view: flat, tree, project or host
lek --exit-on-jump    # quit after jumping, for running lek as a popup; stays open to show why a tab was missed
lek --json            # print the current sessions as JSON and exit
```

The `--json` output leaves out prompts, answers, chat, shell command arguments and the pending request. It still holds session titles, directories and branches, so check it before you share it.

## Config file

lek reads an optional config file at `$XDG_CONFIG_HOME/lek/config.toml`, or `~/.config/lek/config.toml`. You can also edit it from inside lek with the [settings popup](#settings-popup). An unknown key is reported instead of ignored. This example changes several things:

```toml
view = "tree"        # flat, tree (default), project or host
sort = "attention"   # attention (default), name, age, compaction, context, tokens or cost
track_unread = false # tell finished-and-unseen sessions apart from idle ones
track_cost = false   # show the cost lek observed over the last 30 days in the header
hide_idle_after_mins = 0 # leave out sessions idle longer than this; 0 shows them all
history_days = 7     # how far back the history screen looks
history_limit = 100  # the most sessions the history screen lists

[columns]
show = ["repo"]          # turn on columns that are off by default
hide = ["dir", "host"]   # never show these, at any width

[panels]
hide = ["usage"]         # start with these panels hidden: usage, context or detail

[detail]
follow = false           # open the full detail view at the newest messages and stay there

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

## Hiding idle sessions

Sessions you are done with pile up at the bottom of the table. Set `hide_idle_after_mins` to a number of minutes and an idle session leaves the table once it has been idle for longer than that. It is off by default. The table's title says how many sessions are hidden, and it returns as soon as it starts working or needs you.

Only the `idle` state is hidden. These also stay:

- A pinned session, so pin the ones you want to keep in sight.
- A session lek can't tell the idle time of.
- The session open in the detail view.

Searching looks through hidden sessions too, so `/` is the way to reach one. With `track_unread = true`, a finished session stays until you have seen it.

## Columns and panels

Column names are `state`, `name`, `agent`, `repo`, `dir`, `branch`, `host`, `model`, `cmp`, `ctx`, `tokens`, `cache`, `cost`, `age` and `task`. Every column except `repo` and `cache` is on by default; `state` and `name` can't be hidden, and `agent` only appears when the list holds more than one agent. On a narrow terminal the least important columns drop out, and the table's title says how many.

The number keys only change the current session; `[panels]` sets which panels start hidden. A hidden panel's space goes to the session table, and a panel that doesn't fit stays hidden even when switched on.

## Detail view

With `[detail] follow = true`, the [full detail view](keys-and-views.md#full-detail-view) opens at the newest messages and stays there as the chat grows, instead of opening at the top. `f` still toggles following in the open view.

## Settings popup

Press `,` on the dashboard to edit every key of the config file without leaving lek. The popup is grouped like the file (General, Columns, Panels, Detail view, Notifications, Actions) and starts from what is saved, not from what the dashboard shows right now.

- `j` / `k` move between rows; `h` / `l` change a choice, step a number or flip a switch; `space` flips a switch or steps a choice.
- `enter` edits a text or number in place, or opens a checklist for the columns, hidden panels and `notify.on`. A value that does not parse shows its error beside the row, and saving waits until it is fixed.
- `c` copies the view, sort, columns and panels as they are now into the draft, so you can store an arrangement you reached by hand.
- `s` saves and applies everything at once, with no restart; `esc` discards the draft and writes nothing.
- A row that still has its default value is dimmed, so what you changed stands out.
- Turning on `allow_from_dashboard` asks for confirmation first (`y` or `n`), because it lets lek answer agents' permission prompts.

Saving edits the file in place: your comments and layout stay, and a key that equals its default is removed rather than written. A file that is not valid config is shown with a warning when the popup opens; saving then copies it to `config.toml.bak` and writes a fresh file. If lek can't work out where the config file belongs, the popup cannot save.

## Notifications

With `[notify] enabled = true`, lek sends a desktop notification when a session has needed you for `after_secs` seconds: waiting for permission, a plan ready for review, waiting for an answer, or errored. A session counts as errored when its last turn ended on an API error, such as an overloaded or rate-limited reply, until you send a new prompt. Add `"finished"` to `on` to be told about finished-and-unseen sessions too; that state only exists with `track_unread = true`.

Notifications only come from a running lek; there is no background mode. Answering a session within the grace period means no notification, and a session notifies once per time it enters the state. Sessions that come due together share one notification, such as "3 sessions need you". Sessions already waiting when lek starts are not notified about.

lek stays silent while its terminal window has focus, whichever row is selected. It learns about focus from the terminal's focus reporting, which iTerm2, Rex, kitty, WezTerm, Alacritty and tmux (with `focus-events on`) send. If your terminal never reports focus, lek counts as unfocused and always notifies.

By default lek uses `osascript` on macOS and `notify-send` on Linux. With `command` set, lek runs it without a shell: the line is split into arguments on whitespace, single or double quotes group words (an unterminated quote is a config error), and `{name}`, `{state}` and `{count}` are replaced inside each argument, so a session name can't inject anything. A failed notification is shown in the footer.

## Open command

`open_command` is what `o` runs on the selected session's directory. It suits editors and file managers rather than terminal programs. It is split into a program and arguments the same way as `[notify] command`, and it must contain `{dir}`, which is replaced inside each argument, including a quoted one such as `'--folder={dir}'`. No shell is involved, so a path can't inject anything.

## Unread sessions

An agent is reported idle once its turn ends, so one that finished, or ended its answer with "Shall I proceed?", looks the same as one you dealt with hours ago. With `track_unread = true`, a session that finished a turn you haven't looked at shows as `unread`, ranked just below errors and above working sessions. `n` / `N` visit unread sessions along with the ones waiting for you.

Jumping to a session marks it seen, and so does `d`, which dismisses an unread session without jumping. It turns unread again the next time it finishes a turn. A trailing `?` in the state (`unread ?`) means the last answer ends in a question; those come first among the unread sessions. That check is a guess, so it only orders and marks.

Only sessions whose state the agent reported itself can be unread, never ones lek inferred. The first time you turn the option on, every session that is already idle counts as seen, and so do an agent's idle sessions the first time lek lists any of them. The seen file holds session IDs, timestamps and agent names. A file lek can't read is shown in the footer and unread tracking stays off until you fix or delete it. With the option off, lek never touches the file.

## Observed cost

With `track_cost = true`, the top right of the header shows the cost lek has observed over the last 30 days, such as `30d ≈$412.80 · since Dec 9`.

This is not the total cost of your Claude usage. It is only the cost lek could observe:

- It starts at zero when you first turn the option on. The header shows `since <date>` until tracking is 30 days old.
- Spend made while lek was not running is missed, and so is spend a session made before lek first saw it.
- It only covers sessions lek discovered.
- It is an estimate at API list prices, like the cost column. A trailing `+` means some usage had no known price, so the real figure is higher.

lek books each session's growth in cost on the day it saw it, so a restart does not count a running session twice. Days are UTC, and figures are dropped after 30 days. A file lek can't read or write is shown in the footer. With the option off, lek never touches it, and on a terminal too narrow for the figure the header leaves it out.

## Files lek writes

Besides the config file, lek keeps its state in `$XDG_STATE_HOME/lek/`, or `~/.local/state/lek/`.

| File | Holds | Written when |
| --- | --- | --- |
| `marks.json` | Pins and nicknames | You pin or rename |
| `seen.json` | Which finished turns you have seen | `track_unread` is on |
| `observed_cost.json` | Observed cost per day | `track_cost` is on |
