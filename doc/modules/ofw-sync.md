# ofw-sync

This crate checks Bitcoin Core wallet history and hands one complete batch to
[`ofw-wallet`](ofw-wallet.md). It implements the Core path in the
[sync protocol](ofw-wallet-sync-protocol.md). Use a trusted Core node. Its block reports
do not provide Merkle proofs.

## API

Construct `CoreSync::new(backend)` with a `CoreRpcClient<C>` or another implementation
of `CoreBackend`. Call `sync(&mut wallet, &mut store, &limits)`. The store must atomically
save the candidate and leave the old snapshot intact on error. The caller authenticates
stored bytes before restoring a wallet. A successful call returns the engine's `SyncReport`.
`session().last_tip()` gives the last tip this session published.

`CoreSession` binds progress to the network, canonical descriptor and birthday height.
Changing any one resets the session before the first call to Core. A separate watch wallet
on Core has the 64-character SHA-256 hex name of the UTF-8 text
`network:birthday:descriptor`, using the wallet's network spelling, decimal birthday and
checksummed canonical descriptor. Core sees public descriptors. Treat the name as a stable
wallet identifier. Only the client holds credentials. The adapter omits RPC messages from
both `Debug` and `Display` for `SyncError`. Avoid logging the underlying RPC error.

## Budgets

Each `CoreLimits` field has a matching `DEFAULT_MAX_*` constant. All rounds in a call share
the limits. A fresh call starts a fresh budget.

| Field | Default | Counts |
| --- | --- | --- |
| `max_tx_bytes_per_sync` | 32 MiB | Every raw transaction reply, including cache hits |
| `max_rpc_calls_per_sync` | 65,536 | Typed backend calls, including failures |
| `max_conflict_ids_per_sync` | 262,144 | Wallet conflict IDs across history and transaction replies |
| `max_widening_retries` | 3 | Additional import attempts after range errors or partial imports |
| `max_scan_attempts` | 2 | Attempts to find a stable tip |

The [RPC client](ofw-core-rpc.md) bounds individual responses. Loading a wallet and
importing with a rescan are compound operations. Each counts as one backend call even
when the client makes several requests. `SyncIncomplete` covers exhausted call, byte,
conflict or tip budgets. A history that exceeds a fixed budget on every attempt needs
a higher limit. Exhausted import retries return the import error.

## Checks and commit

1. **C1.** Check the network, initial download, height, wallet tip and checkpoint hash
   before sending descriptors. `convert.rs` keeps hashes in internal byte order.
2. **C2.** Check that Core loaded a watch-only descriptor wallet. Compare canonical descriptors and
   both installed ranges, including Core's automatic extensions. Recheck them after
   an ambiguous import.
   A fresh session rescans even if the descriptors survived a crash. Recompute the start
   height against pruning on each retry. Probe stored and fresh outputs together until no
   newly derived script extends the gap. Repeat discovery if coverage grew.
3. **C3.** Request full change-inclusive history and unspent outputs down to zero
   confirmations. Fetch every distinct transaction once per round. Reuse a verified
   transaction only for identical bytes. Always recheck current metadata, depths,
   outpoints, amounts, scripts, retained hashes and the final chain status.
4. **C4.** Combine the change and transaction reports for abandonment, orphaned rewards,
   replacement and conflict evidence. A pending spend of a reported unspent output loses.
   For a reported wallet conflict, a confirmation outweighs pending trust. Trust
   outweighs an unspent output alone. Confirmed spends of reported unspent outputs
   fail the round. The engine checks wallet funding before granting local trust. Pass the whole graph to the engine
   for conservation checks before relevance filtering. Check the block hash of each
   missing confirmation older than the scan floor. Refuse other missing confirmations.
5. **C5.** Call `apply_sync_update` once on a private clone with `SyncUpdate::core`.
   The engine keeps unchanged SPV positions and checkpoint timestamps, resets the suffix,
   resolves conflicts, evicts eligible records and checks the 16 MiB cap. Build the cache
   from surviving records. Save once, then publish the wallet, tip and cache together.
   No fallible operation follows a successful save.

## Current limits

The wallet engine refuses Core changes to an existing anchor, a lower tip or a different
block at the same tip height. A longer replacement branch above the last retained anchor
can commit. Disconnecting anchored records needs a verified Core fork update in the engine.
The session retains a pruned birthday through failures. The wallet report currently has
only an eviction warning, so delivery and clearing of the prune warning remain pending.

## Tests

`tests/mock.rs` supplies an in-memory backend. `tests/fault.rs` numbers the calls,
candidate preparation, publication and the nested save. `tests/sweep.rs` injects an error
before and a crash after every point. A crash just after saving leaves the old wallet and
cache in memory and the new snapshot in the store. A restart loads that snapshot into a
fresh session. Each healthy replay must finish within 32 backend calls.
