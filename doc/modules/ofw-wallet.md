# ofw-wallet

This page covers the stateless foundation of the watch-only wallet engine in
`wallet/crates/ofw-wallet`. The crate parses descriptors, derives addresses, and verifies raw
transactions and block headers. It holds no wallet state, labels, snapshots, or chain sync. Those
layers come later and build on these modules.

The crate builds with `#![forbid(unsafe_code)]`, `#![warn(missing_docs)]`, and a `clippy.toml`
that bans `HashMap`, `HashSet`, and `RandomState`. Every map and set uses `BTreeMap` or `BTreeSet`
so results stay byte-for-byte deterministic.

## Modules

- **`error.rs`, `network.rs`, `units.rs`.** `WalletError` carries sanitized variants with no keys,
  descriptors, addresses, or labels. `WalletNetwork` converts losslessly to and from
  `bitcoin::Network`. It also maps to `bitcoin::NetworkKind` for BIP-32 key-version
  classification. `units` parses exact BTC amounts without floats and computes `u128` ceiling fees.
  A fee by weight uses the BIP-141 virtual size `ceil(weight / 4)`, as Bitcoin Core does.
- **`checksum.rs` and `descriptor/`.** The crate checks and computes BIP-380 eight-character
  checksums. `WalletDescriptor` parses watch-only `tr(...)` and `wpkh(...)` descriptors, including
  BIP-86 multipath, Frostsnap multipath, paired descriptors, and static public keys. It rejects
  uppercase `H` hardened markers. It also rejects a depth-zero key with a non-zero parent
  fingerprint or child number, as BIP-32 test vector 5 and Bitcoin Core do. `to_keychain_string`
  splits a multipath descriptor into the checksummed single-path descriptor of each keychain.
  `attach_descriptor_checksum` refuses a body with `#`, because a parser reads the first `#` as
  the checksum separator.
- **`derive/`.** `DerivationState` uses `Secp256k1<VerifyOnly>` to cache derived scripts up to the
  configured gap limit (`1..=1_000`). A hard ceiling of `65_536` addresses per keychain blocks
  unbounded growth. Static descriptors allow only one reveal without reuse, and `check_address`
  answers ownership without mutating caches.
- **`tx_verify.rs`.** `verify_raw_tx` decodes consensus transactions without trailing bytes and
  refuses 64-byte non-witness `base_size()` payloads (CVE-2017-12842). It enforces
  `base_size() <= 1_000_000`, `weight() <= 4_000_000`, no duplicate inputs, valid coinbase scripts,
  and sums within `MAX_MONEY`. Accepted transactions wrap `tx.compute_txid()` in `VerifiedTx`.
- **`header_chain/`.** `HeaderChain` anchors at a 2016-block-aligned `Checkpoint`. `apply_headers`
  and `apply_headers_at_time` verify parent links, BIP-113 Median-Time-Past, and optional 2-hour
  future timestamps. They also enforce `SetCompact` bounds, network retargets, Testnet4 BIP-94
  timewarp bounds, and Proof of Work. A batch that replaces stored headers commits only when its
  tip has strictly more cumulative work, and then returns `ReorgInfo`.

## Header chain boundary

`header_chain/` holds only the checks that decide whether a header batch is valid, and the
verified chain that those checks need. It holds nothing that wallet sync or snapshots write.

A `Checkpoint` after genesis carries `prior_times`, the timestamps of the ten blocks before it,
oldest first. They are checkpoint context that the caller supplies and trusts together with the
hash, bits, and time, not compaction state. `Checkpoint::new` requires them and refuses height
zero, and the fields are private, so a non-genesis checkpoint without prior times can't exist.
Only `Checkpoint::genesis` has none. `HeaderChain` takes the BIP-113 window from stored headers
and `prior_times`, so it checks Median-Time-Past on every header from `cp + 1` onward. Every
Regtest header carries the bits `0x207fffff`, so a Regtest checkpoint with other bits fails with
`InvalidCheckpoint`.

The wallet state and sync layers will own these parts, so this module leaves them out:

- Checkpoint compaction. Compaction moves the checkpoint forward and builds the new `Checkpoint`
  with the ten timestamps before it.
- SPV Merkle inclusion proofs and the transaction indexes that they report.
- The raw header slot at the checkpoint, which only SPV proofs at the checkpoint height use.
- Snapshot export and restore of stored headers.
- Fork staging for streamed header downloads. `apply_headers` keeps the fork-work check itself.

## Network client boundary

The crate uses only its own types and the `bitcoin` types. The sync branch converts to and from
the Core RPC and Electrum client types at its own boundary. This work moves there:

- Bitcoin Core `importdescriptors` entries. The sync branch builds them from
  `WalletDescriptor::to_keychain_string`, together with the range, `active`, and `internal` flags.
- The mapping between `WalletNetwork` and `ofw_core_rpc::ChainNetwork`.
- Txid and block hash conversions to and from the Core RPC and Electrum hash types. The
  byte-array constructors of both sides keep the internal byte order.

## Security

- **Key refusal.** `WalletDescriptor::parse` rejects extended private keys and WIF secrets with
  `WalletError::PrivateKeyRefused`. The scan covers the whole input and skips only a well-formed
  trailing checksum, so text after any other `#` gets the same scan. `from_pair` scans both inputs
  before it parses either input. The scan decodes a Base58 window only when the window starts
  with a prefix that every key of its kind shares. One scan decodes at most 256 candidates. A scan
  that needs more refuses its input, so decoy text can't hide a later secret. Errors never echo
  input.
- **Proof tokens.** Only `verify_raw_tx` creates `VerifiedTx`, so a caller can't pass an
  unverified transaction as a verified one.
- **Checkpoints and difficulty.** `Checkpoint::default_for_birthday` returns genesis without
  hardcoded post-genesis hashes. A caller that starts at a recent birthday should pass a trusted
  2016-aligned checkpoint with its ten prior timestamps. `HeaderChain` never skips the BIP-113
  check, also on `cp + 1..=cp + 10`.
- **Signet SPV boundary.** On `WalletNetwork::Signet`, 80-byte header checks verify Proof of Work
  and 2016-block retarget continuity only. They don't check the BIP-325 coinbase witness challenge,
  because 80-byte headers carry no block bodies.
- **Privacy in logs.** `WalletDescriptor`, `DerivationState`, `VerifiedTx`, and `HeaderChain`
  implement redacted `Debug`.

## Secrets in memory

`ofw-wallet` is strictly watch-only and never stores, signs with, or exports private keys.
`descriptor/secret.rs` screens descriptors for extended private keys and WIF secrets. It never
constructs `bitcoin::bip32::Xpriv` or `bitcoin::PrivateKey`. Candidate Base58Check tokens decode
into stack arrays (`[u8; 38]` or `[u8; 82]`). Checksum checks use stack `[u8; 32]` SHA-256d
buffers. Before it returns, the checker wipes the decoded array and both digest outputs with
`ofw_secret::wipe`.

This crate borrows caller inputs as `&str` and does not wipe caller buffers or internal
`Sha256::digest` register state. Higher layers that accept clipboard or keyboard input must wipe
their own buffers after refusal.

## Dependencies

This crate adds `bitcoin` `0.32.8` with default features off and `features = ["std"]`, together
with its 14 transitive crates from the frostsnap closure. It also depends on the workspace crates
`ofw-codec` and `ofw-secret`, plus `sha2`. It depends on no network client, so neither
`ofw-core-rpc` nor `ofw-electrum` is in its dependency tree. No RNG crate, `serde`, `rusqlite`,
`miniscript`, or `bdk` enters `wallet/Cargo.lock`.

## Fuzzing

Three fuzz targets in `wallet-tools/fuzz/` exercise the untrusted parsers in this crate.

- `descriptor_parse` feeds arbitrary UTF-8 to `WalletDescriptor::parse` across networks and checks
  canonical round-trips.
- `raw_tx_verify` feeds arbitrary bytes to `verify_raw_tx`. It checks consensus bounds, txid
  consistency, and that each accepted transaction re-encodes to its exact input bytes.
- `header_chain_parse` feeds arbitrary 80-byte headers to `HeaderChain::apply_headers_at_time` and
  `expected_retarget_bits` across networks.

`header_chain_parse` starts at a checkpoint on a difficulty boundary and applies at most 64
headers, so it never reaches a retarget header. The unit tests in `header_chain/pow_tests.rs`
check the retarget rules at a boundary.
