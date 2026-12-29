# Terminals and editors

What a jump does in each place an agent can run. The overview of what is supported where is in the [README](../README.md#supported-terminals-and-editors).

## tmux

lek selects the agent's window and pane, and switches its own client to that session when lek runs inside tmux. It does not bring a terminal window to the front.

## Zellij

From outside Zellij on macOS, the jump also brings forward the app the session was started from. When no terminal shows the session, lek tells you how to attach to it. Inside a VS Code or Cursor terminal, the jump goes to the editor window.

## Rex

Switching the Rex app to the agent's session needs Remote Control turned on in Rex's settings. Without it lek still focuses the pane and says so.

## WezTerm

On Linux, and between several WezTerm windows or workspaces, you switch to the window yourself.

## iTerm2 and Ghostty

lek finds the tab through AppleScript. macOS may ask you to allow lek's terminal to control the app.

## JetBrains IDEs

lek opens the project window of the nearest folder holding `.idea` above the agent's directory. Without one, it only brings the IDE forward.

## VS Code and Cursor

The project folder is the nearest `.vscode` or `.git` above the agent's directory. It is a guess: if it is not the folder you have open, it opens in a new window and your other windows are left alone.

## kitty remote control

The narrowest setup allows nothing but focusing windows without asking you. Add it to `kitty.conf` and restart kitty:

```conf
allow_remote_control password
remote_control_password "" focus-window
listen_on unix:/tmp/kitty
```

This is not a hard limit on other actions: as always in password mode, a program that sends a password kitty does not know, even one on a remote machine writing to a kitty terminal, makes kitty ask you whether to allow it.

If you already use `allow_remote_control yes`, `socket` or `socket-only` with `listen_on`, that works as it is. With `allow_remote_control password` you need the `remote_control_password ""` line, even if you have named passwords. lek never sends a remote-control password, and it recognises kitty by the default `term xterm-kitty`.

## Answering prompts

Answering a permission prompt from the dashboard works in fewer places than jumping; see [Permission prompts and plans](permission-prompts.md#answering-from-the-dashboard).
