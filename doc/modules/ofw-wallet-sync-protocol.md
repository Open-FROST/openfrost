# ofw-wallet sync protocol

This page defines the state, invariants, commit rules, failure recovery, and fault tests for
`ofw-wallet` sync across Core RPC, Electrum polling, and Electrum pushes. Every backend uses one
stage, validate, and commit boundary. Each call leaves a restorable wallet and has a bounded work budget.

Stage 1 defines the durable state and the fault sweep. Stage 2 adds the two network adapters,
their sessions, and explicit rescans. The rule tests come before the code they cover.
The Core RPC calls for C2 to C4 live in the separate `ofw-core-rpc` crate.

## 1. State and invariants

Sync touches durable `WalletState`, which `WalletStore` saves as one canonical snapshot, and
ephemeral wallet-bound session state (`CoreSession`, `ElectrumSession`).

| Owner | State | Durable | Writer |
| --- | --- | --- | --- |
| `WalletState` | `tip` (`tip_height`, `tip_hash`), `HeaderChain` (`checkpoint`, `prior_times`, headers), `DerivationState`, `txs` (raw bytes, `TxAnchor` with provenance and `tx_index`, conflict, disproof, mempool and trust flags), `LabelStore`, derived views (`utxos`, `summaries`, `balance`), canonical snapshot | Yes (`<= 16 MiB`) | Atomic commit only (`I5`) |
| `CoreSession` | `bound_wallet`, `wallet_ready`, `imported_range_end`, `pending_rescan_from`, `pending_clamped_from`, `pruned_horizon`, `last_tip`, immutable `raw_cache` | No | `CoreSync` |
| `ElectrumSession` | `bound_wallet`, `headers_subscribed`, committed `subscribed`, `statuses`, `histories`, `broadcast_txids`, `pending_tip`, `pending_dirty`, resumable `staged_chain`, `staged_fork`, `staged_probe`, `staged_histories` | No | `ElectrumSync` |

Every invariant below holds after every sync, poll, drain, or error call.

- **I1 (Snapshot validity and cap).** `to_snapshot_bytes().len()` stays within `MAX_SNAPSHOT_BYTES`
  (`16 MiB`), and `from_snapshot_bytes` round-trips identically. A retained header suffix
  must end at the wallet tip. Only a chain reduced to its checkpoint may trail the wallet.
  Across the tip, retained headers, checkpoint and anchors, each height has one hash and
  each hash has one height. No anchor exceeds `tip_height`. No unconfirmed non-conflicted
  coinbase exists.
- **I2 (Tip floor across backends).** `tip_height` stays in `[checkpoint.height, u64::MAX - 1]`.
  No backend regresses `tip_height` below `wallet.tip().0` except through a verified reorg.
  Switching backends never lowers `wallet.tip().0`. Only a verified header fork or a
  [verified Core fork](#verified-core-fork) can replace the tip or lower it.
- **I3 (Anchor immutability and provenance).** Confirmed anchors record `SpvVerified { tx_index }`
  or `CoreConfirmed`. No sync drops, demotes, or moves any anchor at or below `checkpoint.height`,
  or omits or demotes an active-chain anchor. A verified fork disconnects every anchor above the
  common height and none at or below it. An explicit rescan (`R1`) is the only exception. It
  disconnects an anchor that contradicts its header chain. The new branch never inherits a
  `tx_index`, so an SPV anchor that Core confirms again in another block becomes `CoreConfirmed`. Re-confirming the same
  `(height, block_hash)` keeps the stored raw bytes and any `SpvVerified { tx_index }` evidence.
  Electrum never upgrades `CoreConfirmed` without a Merkle proof. A txid does not commit to the
  witness. Keep the first stored bytes of an unanchored record when a later report has no anchor.
  The first report with an anchor replaces them once. Every confirmed coinbase reserves position
  zero. Anchored rewards take their blocks first. Visit implied rewards by increasing latest
  possible height and take the earliest free block for each, from height one up. The genesis block
  can hold no wallet reward. Reject if any misses its deadline on sync or reload. A spend of an
  implied reward matures no earlier than one maturity interval after the first height from one up
  that has no anchored coinbase. The spend's own position check treats each implied reward alone. It
  does not see that two of them compete for one height. These placements never become anchors or
  change the confirmation bounds. Every non-coinbase transaction needs a distinct slot at or above
  one. Each same-block parent must fit before its child, including when Core supplies no position
  for a parent or an intermediate transaction. Inferred positions never become proof evidence.
- **I4 (Header chain and MTP continuity).** `headers.checkpoint` advances only inside a full commit,
  stays 2016-aligned, and retains `>= max(2016, max_reorg_depth)` blocks plus ten pre-checkpoint
  `prior_times`. Every Core update resets the suffix, even at the same tip, and keeps `prior_times`.
  After a rescan (`R1`) or a start at a recent checkpoint, fewer blocks can remain, because the
  checkpoint never moves back. A fork below it then fails, even within `max_reorg_depth`.
  Electrum forward and fork validation both enforce the two-hour wall-clock future bound.
- **I5 (Atomic commit boundary).** Sync stages state and cache diffs on clones and verifies every
  cap, consensus rule, compaction step, and exact snapshot length. Sync then swaps `WalletState` and
  commits caches together. Any error leaves `WalletState` and committed caches unchanged.
- **I6 (Wallet-bound resumable staging).** Multi-pass catch-up headers, candidate forks, partial gap
  probes, pending rescans, and prune warnings live in session state bound to
  `(network, canonical_descriptor, birthday_height)`. Switching wallets clears session state.
- **I7 (Canonical transactions and value).** Only canonical records claim inputs and
  contribute coins. Every stored ancestor of an anchored transaction is implied confirmed.
  Its latest possible height is bounded by each confirmed child. For a coinbase, subtract
  the maturity interval from the child's height. Reject contradictory confirmed spends,
  impossible heights and unconfirmed live coinbases. Never invent a proof or a block hash.
  - Check known input indices, maturity, input sums and conservation before filtering.
    Fresh invalid claims fail the batch. Only an impossible index or amount on a stored
    or conflicted claim sets `disproved`. It survives pending updates and reload. Only
    an anchor for that transaction clears the bit. Derive `Immature` for a stored spend
    that cannot enter the next block yet. Check again on every rebuild, including restore.
  - A fork clears disconnected anchors, trust and mempool flags and sets `server_conflicted`
    unless the update replaces that status. An implied confirmation overrides a server
    conflict while the descendant proof holds. Keep the original report for a later fork.
    Check confirmed inputs even when the server reported a conflict.
  - Start a greedy pass with the disproved, effectively server-conflicted, immature and
    value-excluded records and their descendants outside the canonical set. If several of these
    reasons apply to a record, history shows the first in this order. Visit undecided
    transactions in descending order of confirmation, active mempool status, source trust and txid.
    Settle the undecided stored ancestors of each candidate before the candidate, and take
    rival parents in the same descending order. Accept a record once all its stored parents
    are canonical, then reject all other spenders of its inputs and their descendants. A
    record that lost never becomes canonical. Each decision is final for the pass.
  - A candidate can lose while the pass settles its ancestors, because two of them, or the
    candidate and one of them, spend one input. The pass still settles its other
    ancestors with the priority of the candidate, but it does not read through a lost record.
    An ancestor that it can reach only through one keeps its own turn and priority. History
    shows a conflict for the candidate. Such a candidate can never confirm, so only a hostile report contains one. The
    reporter gains nothing, because a possible child gives the same priority.
  - One pass takes each record's input list at most once to find its parents, once to claim
    its inputs and once to check maturity. It follows each spender and child entry at most
    once. The work of a selection therefore grows with the stored inputs, up to the cost of
    ordered lookups and sorting, and never with the product of children and parent inputs.
    A pending chain has no length limit.
  - History gives a reason for every non-canonical record. Active mempool status, source
    trust and trusted wallet inputs are all necessary for local trust in pending change.
    Only the user's own Core node can give source trust. A header batch that contains a
    transaction with this flag fails with `UntrustedSource`. A header batch that leaves out
    a transaction keeps the trust that Core gave it.
    Confirmed totals above `MAX_MONEY` fail sync and restore, even if a pending spend hides
    the excess. If the canonical total is too high, order the positive untrusted
    canonical gains (wallet inflow less wallet inputs) by descending amount and txid.
    Exclude roots in that order until the total fits. Subtract the net value of each
    removed canonical branch, counting shared descendants once. Repeat selection with
    these exclusions so rivals can claim the released inputs.
  - If the new winners still overflow, reserve the confirmed total. Allocate the remaining
    room to positive pending gains by ascending amount and txid, including alternatives
    that might become active. Charge every rival for one input, although only one can win. The
    winners are among the charged gains, so their sum cannot pass the limit. Ignore pending debits
    in this bound. Exclude excess gains and run one final greedy pass. This can leave room unused
    when a rival loses, but bounds each rebuild to three selections. Recompute exclusions on sync
    and restore. Never serialize them.
- **I8 (Bounded eviction).** Filter only incoming components unrelated to both the wallet
  and the stored index. Keep foreign evidence connected through ancestors, descendants
  and competing spends. A stored confirmation survives loss of its last wallet descendant.
  - Limit eligible raw bytes to `2 MiB` by default. Protect confirmations, locally trusted
    transactions, broadcasts, explicit transaction, input and output labels and output
    flags. Prefer an unconfirmed live spend if every input spends a trusted wallet output, but do
    not protect it. Follow wallet inputs to keep their funding even for a losing broadcast. A source
    trust flag alone gives no protection. Unverified receipt and spend pairs, mixed spends and
    foreign ancestors count against both limits unless explicitly protected. A broadcast alone gives
    no protection to unverified foreign parents.
  - Count every eligible record, including receipts supporting a value exclusion. Measure
    the full snapshot with the encoder. Visit eligible excluded roots first, then ordinary
    candidates, then payments to labeled addresses, then the preferred live spends. The last
    group starts with the largest raw transaction. The others use ascending txid order.
    While over either limit, remove a root with its eligible descendants. Stop at a
    protected child. Subtract each removed record's raw and encoded size once. The
    transaction count has fixed width.
  - A kept transaction that was non-canonical and loses an ancestor to eviction stays
    non-canonical, also after a rebuild or reload, until a new report for it arrives. Set
    `server_conflicted` and clear its mempool and trust flags. This applies to any reason
    except its own disproof, which already lasts. A canonical transaction keeps its report.
    An anchored or implied confirmed transaction is always canonical, so it never gets the mark.
  - Repeat I7 once after all removals. A rival can now win and a prior value exclusion
    can disappear. Except for a lost ancestor, never turn a local decision into a server report.
    Count each removal once in `EvictedUntrusted`. If protected history alone exceeds `16 MiB`,
    return `SnapshotFull` and leave the committed state untouched.
- **I9 (Liveness).** Stale or unworkable push tips clear `pending_tip` immediately. Resumable
  session staging guarantees multi-pass headers, forks, and gap discovery advance on retry. Pending
  Core rescans re-clamp against advancing `prune_height`. Rescan when the available start
  falls below the last scan floor, including when the node stops pruning.

## 2. Commit rules and mutation order

### Tip floor across backends

| Path | Tip floor | Failure action |
| --- | --- | --- |
| Core (`C1`) | `max(cp.height, wallet.tip().0)` on backend switch, `cp.height` on a [verified Core fork](#verified-core-fork) of the same backend, and `IBD == false` | Fail closed with `ReorgBelowCheckpoint`, `InsufficientChainWork`, or `BackendFailed` |
| Electrum poll (`E1`) | `max(cp.height, wallet.tip().0, headers.tip().0)`, or a verified higher-work fork when `headers.tip() == wallet.tip()` | Fail closed with `ReorgBelowCheckpoint` or `InsufficientChainWork` |
| Electrum push (`N1` to `N2`) | Same floor as `E1` before any history commit | Drop stale `pending_tip`, then run strict `E1` before reconciling `pending_dirty` |

### Verified Core fork

`SyncUpdate::core` never lowers the tip, changes its hash at the same height or moves an anchor.
`SyncUpdate::core_reorg(tip, common_height, txs)` can do all three. The wallet can't check proof of
work on this path, so the adapter must prove each point before the call.

1. **Active chain.** `IBD` is false and the checkpoint hash matches. `tip` is the tip of the
   node's active chain, and every confirmation in `txs` is in that chain. Read all of them at
   this one tip, and check that the tip is unchanged at the end (`C3`).
2. **Common height.** Ask the node for its active hash at the height of the wallet tip, each
   retained header and each stored anchor, as far as its chain reaches. `common_height` is the
   highest of these heights with an equal hash. The checkpoint always matches, or the sync stops.
   No wallet block above `common_height` may be active.
3. **Same backend.** A fork at or below `wallet.tip().0` requires the current Core session's
   `last_tip` to equal `wallet.tip()`. After a restart such a fork returns
   `InsufficientChainWork` until the node's chain is higher. A higher tip needs no such proof.
4. **Complete batch.** `txs` holds every wallet transaction that the node confirms above
   `common_height` or still has in its mempool. A disconnected wallet transaction that
   is missing becomes conflicted, and its value leaves the balance.

The wallet checks what it can before it changes the candidate.

| Check | Error |
| --- | --- |
| `common_height` and the new tip are at or above the checkpoint | `ReorgBelowCheckpoint` |
| `common_height` is at or below the old tip and the new tip | `BrokenHeaderChain` |
| The new tip keeps the known hash at a shared height, and is no known block above it | `BrokenHeaderChain` |
| Each anchor in `txs` meets the same two rules | `InvalidTransaction` |

The known blocks are the old tip, the retained headers and the stored anchors. The wallet then
drops the headers above `common_height` and disconnects the anchors above it with the code that a
header fork uses (`I7`). The rest of the batch follows the normal Core rules, and the header suffix
resets as in `C5`. There is no depth limit. The checkpoint is the limit.

### Strict mutation order

1. Stage backend responses and verify proofs and consensus on clones while `WalletState` stays untouched.
2. Apply reorg clears, transaction updates (preserving `tx_index`), and derivation expansion to the cloned `WalletState`.
3. Compact `HeaderChain` for Electrum or reset post-checkpoint headers while keeping `prior_times` for Core, then resolve conflicts and local trust.
4. Complete the I7 value passes. Apply I8 to eligible branches and repeat I7 after removal.
   Verify the exact snapshot size and rebuild coins and balances.
5. Swap `*wallet = candidate`, commit adapter caches (`CoreSession` or `ElectrumSession`), clear delivered warnings and notifications, and return `SyncReport`.

### Core RPC commit rule (`C1` to `C5`)

| Step | Rule | Calls and checks |
| --- | --- | --- |
| `C1` Pre-check | Bind `CoreSession` (`I6`) and enforce tip floor (`I2`). | Call `getblockchaininfo` and `getblockhash` once per reachable known height, including the checkpoint. Reject `IBD`, `blocks == u64::MAX`, a bad checkpoint hash or cross-backend rollback. Find the highest match and reject a mismatch below it. |
| `C2` Prepare | Cover Core `TopUp` ranges and pending rescans. | Call `ensure_watch_wallet`, `listdescriptors` (or up to three widening retries across `Rpc` and `PartialImport`), and `rescanblockchain` to tip (re-clamping `prune_height`, `I9`). Probe gap across stored and fresh transactions. Keep `pending_clamped_from` until `C5` or a new scan from the birthday. Below the birthday, scan only the tip block, set no `pending_clamped_from` and keep `pending_rescan_from` until the node reaches the birthday. |
| `C3` Scan | Fetch one change-inclusive round at a single tip. | Combine change-inclusive `listsinceblock` (`include_change`) and `listunspent` outpoints. Read `gettransaction` under one per-sync byte cap, reusing immutable `raw_cache`. Verify `confirmations == blocks - height + 1` and the active hash at each confirmation height. Reuse `C1` hashes. Read `getblockchaininfo` again. Ignore only the `headers` count. Every other `ChainInfo` field must match (two attempts by default). |
| `C4` Classify | Apply Core conflict and orphan rules before filtering. | Mark `abandoned` items, `orphan` coinbases, `replaced_by_txid`, `mempool_conflicts`, beaten `wallet_conflicts`, and unconfirmed spends of `listunspent` outpoints conflicted. Run `I7` conservation before relevance filtering. Check omissions only for wallet history. Protect active wallet anchors below `max(birthday, pruned_horizon)`. |
| `C5` Commit | Run strict mutation steps 1 to 5 (`I1`, `I3` to `I5`). | Use `core_reorg` if a known block is no longer active, and `core` otherwise. Reject anchor changes at or below `cp.height`. Keep `tx_index` on unchanged `(height, hash)` and `prior_times` on header reset. Swap `WalletState`, and update `last_tip`. Add `SyncWarning::ClampedFromBirthday` to the report if `pending_clamped_from` is set, then clear it. The wallet never creates this warning. |

Core lists only transactions that touch the wallet. For `C4`, use `WalletState::transactions()`
to distinguish those from foreign records in `txs()`. Keep omitted foreign anchors through
the common height. Clear stale mempool and trust flags on omitted foreign records. A listed
pending transaction supersedes a stored conflict or disconnection on an omitted foreign
ancestor. Send that ancestor as pending without either flag. Keep other foreign conflicts.
A confirmed child still implies confirmation under `I7`.

A coinbase without a surviving anchor or a confirmed descendant can't be pending (`I1`).
Core can still list a payment that descends from it, because Core never knew the foreign
coinbase or has not dropped the payment. Leave the coinbase conflicted and send each listed
descendant as conflicted, whether the wallet already stores it or not. The value stays out of
the balance. Once Core confirms a descendant, it implies the coinbase and both leave the conflict.

A lower fork can also leave a coinbase confirmed but immature. Core then drops an unconfirmed
spend from its mempool and keeps listing it. The engine derives `Immature` for a stored spend and
refuses a fresh one (`I7`), which would stop every sync until maturity. So send a fresh spend of an
immature coinbase, and its listed descendants, as conflicted. The next sync finds them stored
and sends them as pending. They don't count in the balance before maturity.

### Electrum polling commit rule (`E1` to `E5`)

| Step | Rule | Calls and checks |
| --- | --- | --- |
| `E1` Headers | Enforce tip floor (`I2`) and stage headers in session (`I6`). | Call `subscribe_headers`. Stream forward headers into `staged_chain` and competing forks into `staged_fork` with `now_unix` (`I4`) under one per-sync `max_headers_per_sync` cap. On `BudgetReached`, retain session progress and return `SyncIncomplete`. |
| `E2` Scripts | Converge gap rounds in session staging (`I6`, `I9`). | Call `subscribe_scripthash` and `get_history`. Recompute `StatusHash` locally (max one retry) and refresh siblings on height mismatch or removal. Enforce global `max_history_items_per_sync` and `max_txs_per_sync`. On `max_gap_rounds`, retain `staged_probe` and `staged_histories` and return `SyncIncomplete`. |
| `E3` Verify | Prove every transaction and guard active anchors (`I3`, `I7`). | Fetch the checkpoint header under the header budget and `get_transaction` under `max_tx_bytes_per_sync`. Verify `get_merkle` for `h >= cp.height`. Reject omitted or demoted active-chain or pre-checkpoint anchors (`I3`) and unknown `< cp` items (`TxBelowCheckpoint`). |
| `E4` Stage | Build, compact, rebuild, and size-check the candidate (`I1`, `I4`, `I8`). | Clone `WalletState`, install `staged_chain`, apply updates and derivation, run `compact_headers` keeping ten `prior_times`, rebuild views, apply `I8`, and check exact `<= 16 MiB` snapshot bytes. |
| `E5` Commit | Swap state and cache atomically (`I5`). | Swap `*wallet = candidate`, commit `subscribed`, `statuses`, and `histories`, clear session staging and `pending_*`, and count only freshly verified transactions in `verified_txs`. |

### Proven confirmation

`StoredTx::spv_confirmed(verified, proof, chain)` is the only constructor of a record with
`SpvVerified` provenance. Restoring an authenticated snapshot is the only other source.
`SpvProof` holds the height, position, branch and raw header that a server claims.

| The wallet checks | When |
| --- | --- |
| The hash of the raw header is the hash of `chain` at the claimed height. A block below the checkpoint or above the tip has none. | Constructor |
| The branch leads from the txid at the claimed position to the root in that header, with no duplicate subtree (CVE-2012-2459). | Constructor |
| The leaf is not a 64-byte transaction (CVE-2017-12842). `VerifiedTx` can't hold one. | `verify_raw_tx` |
| No node of the branch has the shape of a 64-byte transaction, so a miner can't add a false level below one. | Constructor |
| The chain of the batch holds the same block at the same height. A record that was proved in a replaced block fails here. | Commit |
| Only a coinbase takes position zero, no two records share a position, and parents come first (`I3`). | Commit |

The adapter keeps these duties.

- Start `chain` at a checkpoint the user trusts, and pass the clock to `apply_headers_at_time` (`I4`).
- Fetch the raw header of a checkpoint after genesis for a proof in that block. The chain keeps
  only its hash. `HeaderChain::header_bytes_at` has the header of every later block.
- Leave a stored confirmation below the checkpoint out of the batch. An omitted record stays
  unchanged. A payment below the checkpoint that the wallet doesn't know needs `R1`.
- Detect missing history (`E2`, `E3`). A proof never shows that a server left something out.

### Electrum push notification rule (`N1` to `N3`)

| Step | Rule | Behavior |
| --- | --- | --- |
| `N1` Filter | Drop stale or unworkable pushed tips (`I2`, `I9`). | Fold queued pushes into `pending_tip` and `pending_dirty`. Clear `pending_tip` immediately if its height is below `cp.height`, `wallet.tip().0`, or `active_chain.tip().0`, if fork depth exceeds `max_reorg_depth`, or if work does not exceed `active_chain`. |
| `N2` Floor | Never reconcile histories against a lagging tip (`I2`). | Before reading `pending_dirty`, run strict `E1` (`subscribe_headers`) whenever `pending_tip` was dropped or absent, or `staged_chain.tip().0 < wallet.tip().0`. |
| `N3` Commit | Run `E2` to `E5` unchanged (`I1` to `I5`). | Notifications never bypass the tip floor, anchor guards, compaction order, exact snapshot cap, or atomic commit. |

### Explicit rescan (`R1`)

Only the user can start `rescan_from(checkpoint)`. To find a co-signer's activity from before
the compacted checkpoint, take an earlier 2016-aligned checkpoint with its prior timestamps.
Rebuild headers from it and run discovery again in session staging. Check the old anchors and
commit by the same atomic rule (`I5`). An interrupted rescan leaves the committed wallet intact.
Plain sync never starts this recovery on its own.

The wallet side is `SyncUpdate::rescan(chain, max_reorg_depth, txs)`. `chain` starts at the earlier
checkpoint. No call lowers the checkpoint before the commit, so the saved wallet never waits for a
rescan to finish. Bitcoin Core doesn't need this update. A Core batch can already confirm a payment
below the checkpoint.

| Part | Effect of the commit |
| --- | --- |
| Headers | `chain` replaces them. The usual compaction then runs, and the checkpoint ends no lower than before (`I4`). |
| Tip | It stays or moves up on the same chain (`I2`). |
| Stored anchor that contradicts `chain` | The transaction is disconnected, as after a fork. `txs` can prove it again or report another status. |
| Stored transactions, labels, freeze flags, birthday | They stay. The normal batch rules and storage limits apply (`I3`, `I7`, `I8`). |
| Used addresses | The cursors stay or move up. |

The wallet checks these points before it changes anything.

| Check | Error |
| --- | --- |
| The checkpoint of `chain` is on the wallet's network | `WrongNetwork` |
| It is lower than the committed checkpoint, not equal to it | `InvalidCheckpoint` |
| `chain` holds the committed tip, so a rescan never follows a fork | `InsufficientChainWork` |
| `chain` holds the committed checkpoint | `BrokenHeaderChain` |
| Every new anchor has a proof in `chain` | `InvalidTransaction` |

**Wrong old confirmations.** Core can confirm a payment below the checkpoint on its word alone. If
that block is wrong, plain sync can't change it (`I3`). A rescan can. `chain` holds the committed
checkpoint, so it is the only possible history below it, and an anchor that contradicts it is
wrong. The same can happen between the checkpoint and the tip after a Core sync has reset the
headers there, and the rescan repairs it in the same way.

- An omitted transaction becomes a conflict. Its value and its pending descendants leave the
  balance, and a coin that it spent comes back. A confirmed descendant still implies it (`I7`).
- An omitted reward becomes an orphan.
- The transaction loses the protection of a confirmation (`I8`). Its address stays used.
- An anchor in the right block stays, also if the batch omits it.
- The wallet can't check an anchor below the earlier checkpoint. It stays, unless `chain` has its
  block at another height. If `txs` reports that transaction in another block or status, the
  commit fails with `ReorgBelowCheckpoint`. Start again from a checkpoint at or below its height.

The report has no warning for a disconnection, as for a fork. The user must learn of it, because
the balance can change. The app compares the history before and after the rescan and shows each
transaction that lost its confirmation.

**Forks below the checkpoint.** A rescan can't recover from a fork below the committed checkpoint,
because `chain` must hold that checkpoint. The user needs a new `WalletState` that starts at a
trusted checkpoint below the fork and needs a complete sync. Build it from a clone of the old
`derivation()`, so that used addresses stay used, and keep the old birthday, labels and freeze flags.

The adapter keeps these duties.

- Start only on the user's request, with a checkpoint and prior times that the user trusts.
- Run a plain sync first, so the committed tip is on the active chain.
- Check the rebuilt headers against the clock (`I4`).
- Drop the session's cached statuses and histories, and run discovery for every address again.
  Without this, the commit succeeds and finds nothing.
- Pass `broadcast_txids` again, as for every update. The wallet doesn't store these marks. An
  unconfirmed record without protection can be evicted in the same commit (`I8`).

## 3. Failure points and recovery

| Failure point | State after failure | Next call |
| --- | --- | --- |
| RPC or transport error | `WalletState` and committed caches stay unchanged (`I5`). Valid session staging stays intact. | Retry `sync` or `poll_notification`. |
| Bad proof, header, `StatusHash`, or `IBD` or lagging tip | `WalletState` stays unchanged. Invalid batch drops and stale `pending_tip` clears (`N1`). | Retry against a healthy server or poll the next notification. |
| Header, fork, or gap budget hit (`SyncIncomplete`) | `WalletState` stays unchanged (`<= 16 MiB`, restorable). Verified progress stays in `ElectrumSession` (`I6`). | Repeat `sync` on the same session until done (`I9`). |
| Core `RescanPending` or `PartialImport` | `WalletState` stays unchanged. `pending_rescan_from` and `pending_clamped_from` stay in `CoreSession`. | Retry `sync`. Core re-clamps `prune_height` and widens ranges (`C2`). |
| Reorg deeper than `max_reorg_depth` or `<= cp.height` | `WalletState` stays unchanged. Poll returns `BrokenHeaderChain` or `ReorgBelowCheckpoint`, and push clears `pending_tip` (`N1`). | A real fork below the checkpoint needs a new wallet from a checkpoint below the fork (see `R1`). If a rescan returned `ReorgBelowCheckpoint`, start it at or below the stored confirmation instead. Push polling continues. |
| `core_reorg` contradicts a known block or its height limits | `WalletState` stays unchanged. The call returns an error from the [verified Core fork](#verified-core-fork) table. | Read the active chain again and retry. A fork below `cp.height` needs a new wallet from a checkpoint below the fork (see `R1`). |
| Stored confirmation below `cp.height` in a wrong block | Plain sync keeps it (`I3`). | Rescan from a checkpoint at or below its height (`R1`). |
| Rescan interrupted or refused | `WalletState` keeps its headers, checkpoint and history (`R1`). | Start the rescan again, after a plain sync if the tip was replaced. |
| Candidate snapshot exceeds `16 MiB` | `I8` evicts eligible untrusted records first. If still over `16 MiB`, `WalletState` stays unchanged and sync returns `SnapshotFull`. | Wallet stays saveable at the prior tip. The user may trim labels. Confirmed history alone can fill the snapshot. |
| Crash before `WalletStore::save` | Disk keeps the prior sealed snapshot, and ephemeral session state disappears. | Reload snapshot (`I1`) and sync from the committed tip. |
| Crash during `WalletStore::save` | `WalletStore` atomic rename keeps either the prior or new sealed snapshot, and both satisfy `I1`. | Reload snapshot and resume sync. |

**Residuals.**

1. **Crash during deep catch-up.** A crash mid-catch-up from genesis loses ephemeral session headers
   and restarts catch-up unless the caller provides a recent 2016-aligned checkpoint.
2. **Confirmed history over `16 MiB`.** `I8` evicts eligible unconfirmed records only. Honest
   confirmed history exceeding `16 MiB` hits the single-snapshot ceiling.
   The [roadmap](../roadmap.md) tracks separate storage of raw transaction bytes.
3. **Padded witnesses.** A Merkle proof covers the txid but not the witness. A server can pad the
   witness of a confirmed, broadcast or labeled transaction before the wallet first stores it.
   Protected records count in full, so a few of them can still cause `SnapshotFull`.
4. **Competing implied rewards.** Two unanchored coinbases can need the same free height. The slot
   check rejects them if any deadline fails, but the position check of a spend looks at one
   reward at a time. It can accept a spend that a full schedule would rule out.
5. **Disconnected history under storage pressure.** A fork removes the anchor that protects a
   transaction. If the unprotected records then exceed the raw byte budget, `I8` can evict it in the
   same commit, unless a label, a broadcast or a confirmed descendant protects it. The report counts it in
   `EvictedUntrusted`. This applies to header forks, Core forks and rescans. Core reads the full wallet
   history on each sync and can recover the payment when the node confirms it again.
6. **Core history in one reply.** Each `listsinceblock` and `listunspent` reply must fit
   64 MiB and 2,097,152 JSON values. In `ofw-core-rpc/tests/history_limits.rs`, a compact
   receive entry takes 744 bytes and 21 values. The reply fits 90,078 such entries. An
   unspent output takes 599 bytes and 14 values, so 111,848 fit. These examples include
   the reply envelope and separators in the totals. Longer labels, descriptors, conflict
   lists and stricter caller limits reduce capacity. One payment can produce several entries.
   An oversized reply returns `SyncError::BackendFailed` with an HTTP body or JSON size
   error. The user sees the last saved balance and tip. New payments stay missing and
   retrying the same reply fails again, even if the snapshot would fit.
7. **Many replacements of one payment.** Core keeps replaced transactions in its wallet and
   lists every rival in each of their entries, so the reply grows with the square of their
   number. About 1,000 replacements of one payment fill the 64 MiB `listsinceblock` reply. The
   calculated limit is 995 for a compact entry of 705 bytes, 67 bytes per rival and one mempool conflict.
   A sender can do this on purpose for the price of the replacement fees.
   The user sees the same result as in residual 6, `BackendFailed` with the last saved balance
   and tip. A confirmation doesn't end it, because Core still lists the replaced payments.
   - *Recovery.* A new watch-only wallet in Core should end it. The adapter derives the wallet name
     from the network, birthday and descriptor, so unload the old wallet and move its directory
     away first. The next sync then creates a blank wallet with the same name, imports the
     descriptors and rescans from the birthday. The saved OpenFROST wallet and its labels stay.
   - *Verified.* `load_or_create_watch_wallet` creates a wallet when `loadwallet` returns `-18`, and
     `prepare` imports and rescans when the descriptors are missing. A test checks that sync
     recovers once the replaced payments are gone from the reply.
   - *Not verified.* No test here ran a live node. The recovery relies on Core's rescan, which reads
     blocks and the current mempool and so shouldn't find replaced payments again. A pruned node
     can't list payments below its prune height again. The saved wallet keeps those it already has.
     A sender can repeat the attack.
8. **Raw bytes of evictable payments.** The adapter counts each raw transaction against 64 MiB
   per sync before `I8` can evict it. Pending and replaced payments that the wallet would drop
   count on every read. The budget allows four reads of 16 MiB. A wallet near the snapshot cap
   that also has such payments can exceed it when discovery and a tip change need all four
   reads. A later sync that needs fewer reads can succeed. About 64 MiB of such payments
   exceed it in a single read. Every sync then returns `SyncIncomplete`, and the user sees the
   last saved balance and tip. This can last, because Core's wallet also keeps payments that
   left its mempool. A caller can raise `max_tx_bytes_per_sync`.

9. **An honest node that looks like a transaction.** The wallet refuses a tree node with the shape of
   a 64-byte transaction, as other light wallets do. By chance an honest node has that shape less
   than once in a trillion. A miner who also controls the neighboring transaction could build one
   on purpose. The payment below it then has no valid proof. It loses no coins, and a Core
   backend still confirms it.

## 4. Fault-test plan

### Harness

`src/sync/tests_fault.rs` uses a local adapter and an in-memory `FaultWalletStore`. A thread-local
plan numbers each `rpc.<method>` call, candidate preparation for `apply_sync_update`,
`state+cache.commit` and the nested `store.save` call. The commit point covers the actual
assignment of both live fields. A recoverable commit error precedes the save. A crash after
the save leaves the new snapshot and the old live pair. A crash after publication leaves
both live fields updated. Nothing fallible runs between save and publication.

[`ofw-sync`](ofw-sync.md) uses `FaultCoreClient`. The Electrum adapter will add `FaultElectrumClient`.
Each operation runs once cleanly to count `N` points, then reruns for every `k` from `1` to `N`. One run
fails call `k` with a recoverable error. A second run crashes right after point `k` and reloads from
`FaultWalletStore` into a fresh adapter. The sweep checks three conditions after every fault and reload.

1. `to_snapshot_bytes().len() <= MAX_SNAPSHOT_BYTES` and `from_snapshot_bytes` round-trips (`I1`).
2. `WalletState` equals either the pre-call or post-call state with no partial commit (`I5`).
3. Repeating sync against a healthy mock finishes in bounded calls without looping (`I9`).

### Canonical set properties

The seeded test compares 2,000 stores with up to 40 transactions over up to 12 input
outpoints. It shuffles and splits updates, compares the selected set to an independent
reference resolver and verifies input uniqueness and canonical ancestry. It repeats disproved
claims, evicts both winning and losing branches and reloads snapshots. It checks every
retained report and compares each new decision with the reference resolver after
each pressure step. A second seeded test replaces the header suffix, changes reports and
evicts records. It rebuilds a fresh wallet from the surviving reports after each fork and
compares stored evidence, history and balances with the live and reloaded wallets.

The bound tests count each transaction visited by an ancestry walk, each input read and each
record the snapshot encoder writes. They cover children that fail against wide, dense or
rival ancestors, on sync and on restore. They also cover repeated updates, oversized
competing spends, growing batches and protected exclusions with many supporting receipts.
They check the snapshot cap on each update.

### Core fork properties

`src/sync/reorg_tests.rs` checks each rule of the verified Core fork, and that each refusal keeps
the exact snapshot, balance and coins. A seeded test forks a simulated node at random heights with
lower, equal and higher tips. After each step it compares the snapshot, history and balance with a
new wallet that only receives the final reports, and reloads the wallet.

### Core coverage in stage 2

The Core sweep in `ofw-sync` covers initial sync with `TopUp` widening and a pruned
rescan, a pending rescan, a compacted checkpoint and forks with and without disconnected
payments. It checks both sides of the save and publication boundary and reloads at every
fault point.

Longer, level and lower forks each cover a payment confirmed again, one back in the
mempool, one replaced and one missing. Tests also cover a restart, a second fork during
the scan, SPV anchors on both sides of the common height, a disconnected coinbase and
its child, and recovery after eviction. Other cases check wallet changes, gap discovery,
active hashes and call limits, conflicts, snapshot pressure, advancing pruning and
one-time delivery of the birthday warning after a failed save.

### Pending in stage 2

The Electrum sweep covers multi-pass catch-up, a fork reorg, a Core-to-Electrum switch
and push notifications with normal tips, stale tips and dirty scripts. The complete
Electrum, Core, Electrum round trip also needs the Electrum adapter.

### One test case per rule

Stage 1 tests I1 to I5, I7, I8 and the wallet side of a Core fork at the wallet boundary. The
Core cases use the adapter and in-memory store. The wallet side of a proven confirmation and of R1
has tests too. The E and N cases, and the session and convergence checks of E, N and R, remain
pending.

- **I1, C5, E4.** Combine `11 MiB` labels, `6 MiB` txs, and uncompacted headers. Assert cap failure
  keeps state untouched, while a compacted fit commits matching live and reloaded views.
- **I2, C1.** Sync Core with `IBD == true` and with a tip below Electrum's `wallet.tip()`. Assert
  both fail closed without clearing anchors.
- **I3, C5, E3.** Run an Electrum, Core, Electrum round-trip after compaction. Assert `tx_index`
  stays intact, and omitting or demoting active-chain or below-cp anchors fails closed.
  `src/sync/proof_tests.rs` covers the wallet side: a proof at each position, each wrong part of a
  proof, the checkpoint block, a block that a fork replaced and a switch between both sources.
- **I4, E1, C5.** Compact headers, switch to Core, and reload snapshot. Assert ten `prior_times`
  survive, and forward and fork headers beyond two hours fail `with_clock`.
- **I5, E5.** Inject errors before preparation, publication and save. Assert that headers,
  tip and committed caches stay at pre-call values. Stop just after save and again just after
  publication. Check the durable snapshot and both live fields before restarting and retrying.
- **I6.** Reuse one `CoreSync` or `ElectrumSync` on wallet B after wallet A. Assert session state
  resets cleanly with no leaked histories or trust flags.
- **I7, C4.** Feed unconfirmed coinbases, immature coinbase spends, OOB `vout`s, `MAX_MONEY` input
  sums, foreign-parent inflation, and pre-floor reorged txs. Assert clean classification and reload.
- **I8.** Feed `4 MiB` per sync of untrusted unconfirmed Electrum dust. Assert bounded eviction keeps
  sync alive and snapshots under `16 MiB`. Check the warning count and preserve labeled transactions
  and broadcasts. Check that small spends of trusted wallet outputs outlast large ones. Check that
  address labels and foreign ancestors cannot fill the snapshot. Check `SnapshotFull` when confirmed
  history alone exceeds the cap.
- **I9, E1, E2.** Run multi-pass forward headers, tiny-budget fork download, and `max_gap_rounds = 1`
  gap discovery, plus advancing Core `prune_height`. Assert bounded convergence on retry.
- **C2, C5.** Model asymmetric Core `TopUp` (`[0, 1000]` external, `[0, 1001]` internal) returning
  `PartialImport` and a post-rescan RPC error. Check that widening succeeds and that
  `SyncWarning::ClampedFromBirthday` arrives once on commit, including after a failed save.
- **C3, C4.** Test spent change-only consolidation (`A -> B -> C`), an `abandoned` or evicted spend,
  and an `orphan` coinbase after fresh restore. Assert exact UTXOs and balances.
- **N1, N2, N3.** Push tips `< cp.height`, `< wallet.tip().0`, lower-work orphans, and deep orphans
  alongside dirty scripts. Assert `pending_tip` clears with no polling wedge and no anchor wipe.
- **R1.** Discover a co-signer payment below the compacted checkpoint. Check that plain sync
  refuses it. Interrupt and retry an explicit rescan from an earlier checkpoint. Check that only
  the final commit installs the payment and its chain. `src/sync/rescan_tests.rs` covers this at
  the wallet boundary, with each refusal, a failed save, a reload after each step and a later
  update from each backend. `src/sync/rescan_repair_tests.rs` covers wrong old confirmations.

## 5. Findings mapping

These are the sync findings from the first five rounds of `wallet-p2d`. The letters A to E distinguish
reviews in a round that used the same finding numbers.

| Finding | Summary | Rule |
| --- | --- | --- |
| `#254 A-C1`, `#248 #1`, `#262 #2` | Electrum omits or demotes active-chain confirmed tx and resurrects spent UTXO | `I3`, `E3` |
| `R5 A-F1`, `B-F6`, `C-F5` | Core erases compacted `tx_index` and Electrum wipes or bricks below-cp anchor | `I3`, `C5`, `E3` |
| `R5 A-F2`, `B-F2` | Core mempool-evicted or `abandoned` spend hides confirmed UTXOs | `C3`, `C4` |
| `R5 B-F1` | Core `listtransactions` omits spent change-only transfers | `C3` |
| `R5 B-F3`, `C-F1`, `D-F1`, `E-F1`, `#254 A-I15` | Electrum push notification bypasses tip floor and wipes confirmed anchors | `I2`, `I3`, `N1` to `N3` |
| `R5 B-F14`, `C-F2`, `E-F2` | `commit_staged` or Core reconciliation mutates state before cap check fails | `I5`, `C5`, `E4`, `E5` |
| `#254 A-I3`, `#262 #1`, `#262 #6`, `R5 A-F5`, `B-F8` | Partial header commit regresses tip, mismatches hash, or livelocks on reorg | `I1`, `I2`, `I5`, `I6`, `E1` |
| `#254 A-I1`, `#247 #1`, `#248 #2` | Header compaction runs before tx discovery (`TxBelowCheckpoint`) | `I4`, `I5`, `E1`, `E4` |
| `R5 B-F7`, `#247 #1` (late discovery) | Undiscovered co-signer address below compacted checkpoint fails sync | `R1` |
| `#254 A-I2`, `#245 I-1`, `#247 #5`, `R5 A-F4`, `B-F5`, `E-F4` | Core `[0, end]` import fails on symmetric or asymmetric `TopUp` (`PartialImport`) | `C2` |
| `#209 I-11`, `R3 C-F4`, `D-F4`, `R2 D-F3` | Core skips `getblockhash(cp.height)` or accepts sub-checkpoint tips | `I2`, `C1` |
| `#254 A-I4`, `#254 A-I5` | Core skips retained `hash_at`, exact confirmations, and round hash uniqueness | `C3` |
| `#254 A-I6` | Core overwrites or drops confirmed anchors at or below checkpoint | `I3`, `C5` |
| `#254 A-I7`, `R5 A-F6` | Reorg clears anchor without marking absent or pre-floor tx conflicted | `I7`, `C5` |
| `#254 A-I8` to `A-I12` | Immature coinbase trust, OOB `vout`, `MAX_MONEY`, mempool coinbase, foreign-parent drop | `I7`, `C4` |
| `R5 B-F4` | Core `orphan` coinbase triggers `InvalidTransaction` on later sync | `C4` |
| `#254 A-I13`, `#254 A-I14`, `R5 B-F9` | Header or fork budget exhaustion discards progress and loops `SyncIncomplete` | `I6`, `I9`, `E1`, `E3` |
| `R5 B-F10` | Electrum `max_gap_rounds` exhaustion discards probe and loops forever | `I6`, `I9`, `E2` |
| `R5 B-F11` | `ElectrumCache` leaks cached histories and trust across unrelated wallets | `I6` |
| `#254 A-I16`, `R2 D-F4`, `R5 B-F21` | Compaction or Core switch drops ten pre-checkpoint MTP `prior_times` | `I4`, `C5`, `E4` |
| `#254 A-I17` | Core gap probe ignores preserved pruned `stored_txs` | `C2` |
| `#254 A-I18` | Pending Core rescan fails to re-clamp on advanced `prune_height` | `I9`, `C2` |
| `#254 A-I19` | Core per-tip cache reuses stale mutable confirmation metadata | `C3` |
| `R2 C-F4/F6/F7`, `D-F1/F2/F5/F7`, `R3 C-F5`, `D-F1` | Unbounded raw-tx, history, or notification budgets across rounds | `C3`, `E1` to `E3` |
| `#254 A-I20`, `#262 #12`, `R2 C-F8`, `R5 A-F7`, `B-F12`, `E-F5` | Combined labels, headers, and txs exceed `16 MiB` snapshot cap | `I1`, `C5`, `E4` |
| `R5 B-F13`, `C-F3`, `E-F5` | Multi-pass uncompacted headers exceed `16 MiB` snapshot | `I1`, `I5`, `I6`, `E1`, `E4` |
| `R5 D-F2` | `16 MiB` cap lacks eviction (dust DoS, `listtransactions` page cap, huge history) | `I8` (dust DoS), `C3` (page cap), `SnapshotFull` (residual 2) |
| `#262 #4` | Two-hour wall-clock future header bound unwired in Electrum sync | `I4`, `E1` |
| `R5 B-F20` | Core drops `clamped_from_birthday` warning after post-rescan failure | `I6`, `C2`, `C5` |
| `R5 C-F9` | Lagging or `IBD` Core node accepted and wipes SPV anchors | `I2`, `C1` |
