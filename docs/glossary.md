# Glossary

The terms behind lek's figures. The help popup in lek shows these same entries, and [agent concepts](concepts.md) explains how they fit together.

## token

The unit a model reads and writes, roughly a few characters of text. Usage limits and API prices are counted in tokens.

## input

Text sent to the model that was neither read from nor written to the cache, at the base price. It is normally tiny.

## output

What the model wrote, including its thinking and tool calls. It costs well above input.

## cache rd

Text the API reused from the cache instead of processing it again. It costs a small fraction of input.

## cache wr

Text the API processed and stored in the cache for later requests. It costs somewhat more than input.

## cache%

The share of all the text sent to the model that was reused from the cache. Higher is cheaper.

## context

Everything sent with a session's latest request, cached or not. The context window is the most a model can take in.

## ctx

How full the model's whole context window is.

## cmp

How close the context is to the point where Claude Code compacts. A ~ means lek had to assume where that point is.

## compaction

Claude Code replacing the conversation with a summary to free room. Detail can be lost.

## subagent

A helper with its own conversation, context and cache that does part of a session's work and returns the result.

## cost

An estimate: tokens at API list prices. On a subscription it is not a bill.
