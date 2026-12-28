# ofw-sync

This crate checks Bitcoin Core wallet history and hands one complete batch to
[`ofw-wallet`](ofw-wallet.md). It implements the Core path in the
[sync protocol](ofw-wallet-sync-protocol.md). Use a trusted Core node. Its block reports
do not provide Merkle proofs.

## API

Construct `CoreSync::new(backend)` with a `CoreRpcClient<C>` or another implementation
of `CoreBackend`. Call `sync(&mut wallet, &mut store, &limits)`. The store must atomically
save the candidate and leave the old snapshot intact on error. The caller authenticates
stored bytes before restoring a wallet. A successful call returns a `SyncReport`.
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
| `max_tx_bytes_per_sync` | 64 MiB | Every raw transaction reply, including cache hits |
| `max_rpc_calls_per_sync` | 2,097,182 | Typed backend calls, including failures |
| `max_conflict_ids_per_sync` | 4,067,200 | Distinct wallet conflict IDs of each transaction, once per read |
| `max_widening_retries` | 3 | Additional import attempts after range errors or partial imports |
| `max_scan_attempts` | 2 | Attempts to find a stable tip |

The defaults allow two reads per tip for discovery and one change of tip. Each read
allows a full 16 MiB snapshot of raw bytes. A snapshot holds at most 209,715 headers
or transaction records at a lower bound of 80 bytes each. Each attempt allows one hash
lookup per old item. Each read allows a transaction and a hash lookup per fresh item.
Add five calls per attempt, four per read and two per widening retry.

Core repeats a transaction's conflict list in each history entry and in the transaction
reply. The adapter keeps and counts each ID once per transaction. An ID takes at least 66 bytes in a
64 MiB history reply, so one read holds at most 1,016,800 listed IDs, or 31 MiB of txids. The
default allows four such reads. The reply limit therefore always comes first. The whole
budget is 124 MiB of txids, which bounds a node that adds other IDs to its transaction replies.

The [RPC client](ofw-core-rpc.md) bounds individual responses. Only `listsinceblock`
and `listunspent` can use 64 MiB and 2,097,152 JSON values each. Pass lower fields in
`RpcLimits` to the client to set stricter ceilings. An oversized list returns
`BackendFailed`. The [protocol](ofw-wallet-sync-protocol.md#3-failure-points-and-recovery)
gives measured entry counts. Loading a wallet and
importing with a rescan are compound operations. Each counts as one backend call even
when the client makes several requests. `SyncIncomplete` covers exhausted call, byte,
conflict or tip budgets. A history that exceeds a fixed budget on every attempt needs
a higher limit. Exhausted import retries return the import error.
Pending payments count against the byte budget even if the wallet would evict them.
[Residual 8](ofw-wallet-sync-protocol.md#3-failure-points-and-recovery) describes the effect.

## Forks and restarts

Keep a `CoreSync` bound to one trusted node. Start a new session if the node changes.
Core supplies no proof of work here. For a fork at or below the wallet's height, the
session's `last_tip()` must match both the height and hash of the wallet tip. Only a
successful commit sets it. After an app restart or a wallet switch, such a fork returns
`InsufficientChainWork` until the node's chain is higher. A longer fork can proceed in a
fresh session. A refresh at the unchanged tip needs no fork.

For each attempt the adapter asks for one active hash per distinct wallet height the
node reaches. It checks the checkpoint, retained headers, stored anchors and wallet tip.
It skips gaps between known heights. A binary search would assume all the blocks link
to one another. Sparse anchors have no such links, so a mismatch could hide a higher
match. Checking every known height finds the highest match and rules out any change
at or below it. A mismatch at or below the checkpoint returns `ReorgBelowCheckpoint`.

Each new confirmation height also costs at most one hash lookup. The adapter reuses the
answers across transactions and gap discovery at this tip. A change of tip discards
the observations and starts another attempt within the same call and byte limits.

## Checks and commit

1. **C1.** Check the network, initial download, height and known blocks
   before sending descriptors. `convert.rs` keeps hashes in internal byte order.
2. **C2.** Check that Core loaded a watch-only descriptor wallet. Compare canonical descriptors and
   both installed ranges, including Core's automatic extensions. Recheck them after
   an ambiguous import.
   A fresh session rescans even if the descriptors survived a crash. Recompute the start
   height against pruning on each retry. Rescan if the node can now start below the
   previous scan floor. Probe stored and fresh outputs together until no
   newly derived script extends the gap. Repeat discovery if coverage grew.
   If the node is still below the wallet birthday, import the descriptors and scan only the
   tip block. Read the mempool and known history as usual. The rescan stays due and
   repeats this one block on each sync until the node reaches the birthday. Then it runs from the birthday.
   This is no prune warning.
3. **C3.** Request full change-inclusive history and unspent outputs down to zero
   confirmations. Fetch every distinct transaction once per round. Reuse a verified
   transaction only for identical bytes. Always recheck current metadata, depths,
   outpoints, amounts and scripts. Check confirmations against the active hashes and
   read the chain status again before committing. Ignore only the `headers` count.
   Every other `ChainInfo` field must match, including the pruning state and initial
   download flag. Retry a changed round at most once by default.
4. **C4.** Combine the change and transaction reports for abandonment, orphaned rewards,
   replacement and conflict evidence. A pending spend of a reported unspent output loses.
   For a reported wallet conflict, a confirmation outweighs pending trust. Trust
   outweighs an unspent output alone. Confirmed spends of reported unspent outputs
   fail the round. The engine checks wallet funding before granting local trust.
   Pass the whole graph to the engine for conservation checks before relevance filtering.
   Check omissions only for records in `WalletState::transactions()`. Keep missing active
   wallet confirmations below the scan floor. Refuse omissions of active wallet
   confirmations within the scan. Mark missing pending wallet transactions conflicted.
   Core can omit foreign records from another backend. Keep their active anchors and
   clear stale mempool and trust flags. A listed pending child makes its unanchored
   foreign ancestors pending too, even after a stored conflict or a disconnection.
   Leave other foreign conflicts intact.
   A coinbase can never be pending. If neither its own block nor a confirmed descendant
   proves it, report every listed descendant as conflicted until Core confirms one.
   After a lower fork, a confirmed coinbase can be immature again. Core drops its spend from the
   mempool but still lists it. The wallet holds back such a spend if it already stores it. Report
   a spend that the wallet has never stored as conflicted, with its listed descendants. The next
   sync finds it stored and reports it as pending.
   `rewards.rs` applies both rules.
5. **C5.** Call `apply_sync_update` once on a private clone. Use `SyncUpdate::core` when
   every known block remains active. Otherwise pass the highest match to
   `SyncUpdate::core_reorg`. The wallet disconnects all higher anchors before applying
   the new reports. An absent disconnected wallet payment becomes conflicted. A payment confirmed in
   another block becomes `CoreConfirmed` and loses its old SPV position.
   The engine keeps unchanged SPV positions and checkpoint timestamps, resets the suffix,
   resolves conflicts, evicts eligible records and checks the 16 MiB cap. Build the cache
   from surviving records. Save once, then publish the wallet, tip and cache together.
   No fallible operation follows a successful save.

## Warnings

When pruning pushes a rescan past the wallet birthday, the session keeps the original
birthday through failures, including a failed save. A new scan that reaches the birthday
clears the pending warning. Otherwise the next successful commit reports
`SyncWarning::ClampedFromBirthday { birthday_height }` once and clears the pending warning.
Tell the user that older payments may be missing from history and balance. The same session
can recover them once the node has those blocks again.

A disconnected payment loses the protection of its confirmation. The storage limit can
evict it in that same commit. `EvictedUntrusted` counts the removal. Each sync reads the
full wallet history again, so a later confirmation can restore the payment.

## Tests

`tests/mock.rs` supplies an in-memory backend. `tests/fault.rs` numbers the calls,
candidate preparation, publication and the nested save. `tests/sweep.rs` injects an error
before and a crash after every point. A crash just after saving leaves the old wallet and
cache in memory and the new snapshot in the store. A restart loads that snapshot into a
fresh session. Each healthy replay must finish within 32 backend calls. The sweep
includes a fork with disconnected payments. Separate tests cover longer, level and
lower forks, a mid-scan fork, retained SPV evidence, eviction and warning delivery.
