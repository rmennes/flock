# Contributing to lek

Bug reports, ideas and pull requests are welcome. lek is young, so a report about a terminal or setup it has not met is as useful as code.

## Reporting a problem

Open an issue and pick the template that fits. The one for unsupported terminals asks what lek needs to know before it can jump somewhere new: where the agent runs and whether that program can be told to focus a window from the command line.

Issues are public. Session names, prompts, paths and transcripts can reveal private work, so remove them from anything you paste or attach. Screenshots of the demo, which only shows fictional sessions, are always safe.

## Sending a change

Open an issue first for anything larger than a small fix, so the approach is agreed before you spend time on it.

Run `just check` before you push. It runs what CI runs. [AGENTS.md](AGENTS.md) describes how the code is laid out and the conventions to keep, and the [design doc](docs/design.md) explains why lek works the way it does.

Pull request titles follow [Conventional Commits](https://www.conventionalcommits.org/), such as `fix: keep the selection after a refresh`. Releases and the changelog are generated from them.
