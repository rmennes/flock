# Agent concepts

How the figures in lek come about, and why they move. The [glossary](glossary.md) defines each term. This describes Claude Code; lek doesn't show these figures for [OpenCode](opencode.md) sessions.

## Every request sends everything

The model keeps nothing between requests. Every time Claude Code asks it for something, it sends the whole conversation again: its instructions, your project's notes, your messages, the model's replies and everything its tools returned. One message from you can lead to many such requests, one after each round of tool calls.

## The cache

[Prompt caching](https://code.claude.com/docs/en/prompt-caching) is what keeps that affordable.

```mermaid
flowchart LR
    Request[Next request] --> Seen[Unchanged start of the conversation]
    Request --> New[What was added since]
    Seen --> Read[cache rd]
    New --> Write[cache wr]
```

In short, each request reads what is already cached and writes what is new. In a healthy session `cache rd` is therefore by far the largest figure and `input` is tiny.

## When the cache is lost

The cache matches from the start of a request, so a change early on means everything after it is processed again. It also expires when a session sits idle, after minutes or an hour depending on how you pay. The next request then writes the whole conversation to the cache again, which shows up as a jump in `cache wr` and in cost.

Common causes are:

- coming back after a break,
- switching models, and on some setups changing the effort level,
- compacting the conversation.

## A growing context

The context grows with every message and every tool result, and reading large files or long command output fills it fastest. The more a session carries, the more every further request costs, even when most of it is read from the cache.

`cmp` is the figure to watch. On models with a large window, Claude Code compacts well before the window is full, so `cmp` runs ahead of `ctx`.

## Compaction

When the context reaches its limit, Claude Code compacts it and carries on from the summary. Instructions you gave early on are the easiest to lose, so put rules that must survive in your project's `CLAUDE.md`.

Compacting is a large request itself, because the model reads the conversation to summarise it. The detail panel counts how often a session has compacted. A high count suggests one session is carrying too much.

## Subagents

The parent session gets a subagent's result back rather than everything it read, so the parent's context stays smaller. The subagent's tokens still cost money, and lek includes them in the session's total.

## Keeping sessions lean

- Start a new session, or run `/clear`, when you switch to unrelated work.
- Run `/compact` at a natural break, before Claude Code does it in the middle of a task. You can say what to keep.
- Choose the model at the start of a session rather than switching halfway.
- Run `/context` to see what is filling the window.

## Further reading

- [How Claude Code works](https://code.claude.com/docs/en/how-claude-code-works)
- [Manage costs](https://code.claude.com/docs/en/costs)
- [Glossary](glossary.md)
- [Keys and views](keys-and-views.md), for where these figures appear in lek
