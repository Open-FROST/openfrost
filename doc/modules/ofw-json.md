# ofw-json

[`ofw-json`](../../wallet/crates/ofw-json/) parses and prints JSON.
`Limits` bounds input bytes, value count and nesting depth. The parser
rejects duplicate object keys and lone UTF-16 surrogates.

`decode_escape` reads one escape from a leading backslash with the same
string parser, including both halves of a surrogate pair. It returns the
scalar and bytes consumed, or `None` for an invalid or incomplete escape.

## Secrets in memory

`parse_extract` streams one top-level string to the caller. Nostr uses
this path for event content that can include coordinator randomness.
The parser borrows plain fragments from the input. Each escape uses a
four-byte stack buffer. A drop guard calls `ofw_secret::wipe` on the
whole buffer after the callback, including during panic unwinding.

The caller owns the input and any saved fragments. Discard fragments on
parse failure. Ordinary JSON strings in `Value` have no wipe guarantee.
The guard cannot erase register copies or run after a process abort.
