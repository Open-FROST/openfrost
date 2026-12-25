# ofw-core-rpc

This page covers the Bitcoin Core JSON-RPC client in `wallet/crates/ofw-core-rpc`. The crate talks
to Bitcoin Core over `ofw-http` with wiped credentials, fixed-point bitcoin amounts, and strict
watch-only checks. It depends on `ofw-codec`, `ofw-http`, `ofw-json`, and `ofw-secret`. It forbids
unsafe code and bans default-hasher maps in `clippy.toml`.

The client targets Bitcoin Core 28.0, 29.0, and 30.0. Those versions provide `testnet4`,
`mempoolconflicts`, `headers: -1`, `listsinceblock` `include_change`, `listdescriptors`
`next_index`, and `details[].abandoned`. The `include_change` and `listdescriptors` parsers also
stay compatible with Bitcoin Core 24.0 through 27.0, including the older `next` alias.

## Auth and secrets (`auth.rs`, `cookie_open.rs`, `client.rs`)

- `RpcAuth` holds the username and password in separate fixed-capacity `Secret` buffers. Replacing
  or dropping `RpcAuth` wipes both buffers.
- `RpcAuth::read_cookie_file` refuses symlinks, FIFOs, and files over 512 bytes. It reads the file
  straight into one 513-byte `Secret` buffer that wipes on drop.
- With `AuthSource::CookieFile`, `CoreRpcClient` reloads `.cookie` once after HTTP 401.
  If the reload fails, the client wipes the cached credentials and returns the error.
  If the reload succeeds, the client retries the request once.
  The client wipes cached credentials on `BrokenPipe` or `ConnectionReset` during the initial
  request or the retry. A second HTTP 401 also makes the client wipe the refreshed credentials.
  The client keeps the refreshed credentials if the retry returns a structured RPC error.
- `RpcAuth`, `AuthSource`, `CoreRpcClient`, `ImportDescriptor`, `ListedDescriptor`,
  `WalletTxEntry`, `SinceBlock`, and `CoreUtxo` omit credentials, labels, or descriptor text from
  `fmt::Debug`. Compile-fail doctests guard `RpcAuth` against gaining `Clone` or `Display`, while
  `RpcAuth` implements redacted `fmt::Debug`.

## Framing, transport, and amounts (`rpc.rs`, `transport.rs`, `amount.rs`)

- `CoreRpcClient` sends one JSON-RPC 2.0 request per HTTP/1.1 connection over any `Connector`.
  `TcpConnector` enforces separate connect and aggregate exchange deadlines.
- `send_rpc_once` rejects batches, missing or mismatched `id` values, `method` fields, and mixed
  `result` and `error` replies. RPC error text filters down to 160 printable ASCII bytes.
- `RpcLimits::DEFAULT` lets each method use its full budget. Headers are limited to 16 KiB.
  Only `listsinceblock` and `listunspent` use `RpcLimits::HISTORY` (64 MiB, 2,097,152 JSON
  values, depth 32). Ordinary calls use `RpcLimits::STANDARD` (10 MiB, 262,144 values,
  depth 32). `RpcLimits::SMALL` caps scalar and status calls at 64 KiB, 2,048 values and depth 16.
- The client takes the smaller of each method limit and the matching field passed to
  `CoreRpcClient::new`. To keep the old ceilings on all calls, pass `RpcLimits::STANDARD`.
  For a custom cap, start with `RpcLimits::DEFAULT` and lower the fields you need, such as
  `http.max_body_bytes`, `json.max_bytes` or `json.max_values`. Larger fields cannot raise a
  method's budget.
- `encode_wallet_path` percent-encodes wallet names up to 64 bytes and refuses empty names, `.`,
  and `..`.
- `parse_sats_u64`, `parse_sats_i64`, and `parse_feerate_sat_per_kvb` parse exact decimal and
  scientific notation from `ofw_json::Number::as_str` with integer arithmetic. They never use
  floats and enforce `MAX_MONEY` (`2_100_000_000_000_000` satoshis).

## Chain, wallets, and descriptors (`client.rs`, `rescan_ops.rs`, `import_codec.rs`, `descriptors.rs`)

- `get_blockchain_info` enforces `expected_net`, maps `headers: -1` to `None`, and refuses `blocks`
  above `i32::MAX` or `prune_height` above `blocks`.
- `get_block_hash` accepts heights up to `i32::MAX` and decodes 64 RPC hex digits into internal
  Bitcoin wire byte order.
- `ensure_watch_wallet` loads or creates a blank watch-only descriptor wallet and checks that
  `private_keys_enabled` is `false` and `descriptors` is `true`.
- `import_descriptors_and_rescan` validates descriptor fields pre-flight, sends `timestamp: "now"`,
  and rescans from an exact height chosen under `PrunePolicy`. It reports `PartialImport`,
  `ImportStatusUncertain`, and `RescanFailedAfterImport` distinctly.
- `rescan_blockchain` and `rescan_blockchain_to_tip` run height-based rescans and return
  `RescanIncomplete` when `stop_height` is `null`. `rescan_blockchain_to_tip` also enforces that
  `stop_height` reaches at least `min_stop`.
- `list_descriptors` sends `private: false` under client `RpcLimits` and verifies that
  `wallet_name` matches the requested wallet. Each `ListedDescriptor` requires non-empty `desc` and
  requires `internal` iff `active` is `true`. Active descriptors must be ranged (`*`). Ranged
  entries require inclusive `range` within `0..=2^31 - 1` and `next_index` (or a matching `next`
  fallback) within `start..=end + 1`, while inactive non-ranged entries omit all three.

## Transactions, UTXOs, fees, and broadcast (`wallet_ops.rs`, `parse_tx.rs`, `tx_types.rs`)

- `list_transactions` enforces `count + skip <= i32::MAX` and parses `WalletTxEntry` items under
  client `RpcLimits`.
- `list_since_block` calls `listsinceblock` with `blockhash` (`null` for `None`),
  `target_confirmations` (`1..=i32::MAX`), `include_watchonly: true`, `include_removed`, and
  `include_change`. It shares strict `WalletTxEntry` parsing with
  `list_transactions`.
  - Bitcoin Core lists transactions after the cursor block or the common ancestor of a detached
    block and the tip. At the tip, the reply can still include unconfirmed transactions.
    Bitcoin Core sets `lastblock` to the hash of the block `target_confirmations - 1` blocks
    back from the tip. A target of one selects the tip. A target of two selects its parent.
    A target beyond the chain length selects the genesis block.
  - The client requires `removed` when `include_removed` is true. Otherwise it rejects non-empty
    `removed` arrays. A transaction from a detached block can have positive confirmations in
    `removed` if the active chain includes the transaction again.
  - `include_change` controls change outputs in both arrays. Bitcoin Core reports paired `send`
    and `receive` entries for internal change consolidations.
- `WalletTxEntry` parses `category` into `TxCategory` (`Send`, `Receive`, `Generate`, `Immature`,
  `Orphan`), plus optional `abandoned`, `replaced_by_txid`, deduplicated `wallet_conflicts` and
  `mempool_conflicts`, and `trusted`. Bitcoin Core 26.0 and newer report `abandoned` on all
  categories, while 24.0 and 25.0 report that flag only on `send` entries. Parsing enforces
  `Orphan` at `confirmations <= 0`, `Immature` at `1..=100`, `Generate` above `100`, block presence
  only when `confirmations > 0`, and `abandoned == Some(true)` only when `confirmations == 0`.
- `get_wallet_transaction` fetches `WalletTxRaw` from `/wallet/<name>` even for pruned blocks and
  verifies reported `txid` equality. It reads `abandoned` from `details[]` entries (matching an
  optional top-level flag if present) and rejects conflicting or non-zero-confirmation abandoned
  states. Bitcoin Core omits change-only outputs from `gettransaction` `details[]`, so
  `WalletTxRaw::abandoned` stays `None` on abandoned change-only consolidations. Callers must hash
  `raw_tx` themselves.
- `list_unspent` checks `min_conf..=max_conf`, refuses duplicate outpoints, and checks per-output
  and cumulative `MAX_MONEY` overflow.
- `get_raw_transaction` maps pruned block errors to `BlockPruned`. `estimate_smart_fee` checks
  targets in `1..=1008` blocks, and `send_raw_transaction` refuses empty bytes.

## Tests

- `tests/history_limits.rs` measures compact history entries and checks both list calls
  with 20,000 entries, stricter caller limits and oversized replies.
- Unit tests in `src/auth_tests.rs` verify `.cookie` and `RpcAuth` wipe behavior through
  `ofw-secret`'s test drop hook.
- Integration tests in `tests/amounts.rs`, `tests/auth_wipe.rs`, `tests/rpc_framing.rs`,
  `tests/slow_loris.rs`, `tests/tx_and_rescan_invariants.rs`, `tests/hardening_regressions.rs`, and
  `tests/core_api_additions.rs` cover fixed-point amounts, cookie security, framing, slow-loris
  deadlines, rescan recovery, and conflict metadata.
- Loopback TCP mock tests in `tests/loopback_wallet.rs`, `tests/loopback_tx_fields.rs`,
  `tests/loopback_since_block.rs`, and `tests/loopback_list_descriptors.rs` run real HTTP exchanges.
  They cover pruned watch-only flows, `TxCategory`, `abandoned`, `listsinceblock`,
  `listdescriptors`, malformed replies, and response caps.
- `tests/loopback_mock/bounds.rs` checks the 64-header limit over TCP. It checks the request
  reader directly to verify that the server rejects lengths above 1 MiB before reading the body.
- `wallet-tools/fuzz` holds the `core_rpc_parse` fuzz target in a separate workspace.
  Its library tests call the same redaction checks with addresses that contain `label:` or `desc:`.
  Run `cargo test --locked --lib` in `wallet-tools/fuzz` to check these cases.
  Run the target there with `cargo +nightly fuzz run --fuzz-dir . core_rpc_parse`.
