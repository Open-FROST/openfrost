# ofw-wallet

The watch-only engine in `wallet/crates/ofw-wallet` parses descriptors, derives addresses,
verifies transactions and headers, and reads and writes BIP-21 payment URIs, BIP-329 labels and
public wallet cards. It also holds wallet state and saves it as one canonical snapshot.
The network adapters and disk storage are separate work.

The crate builds with `#![forbid(unsafe_code)]`, `#![warn(missing_docs)]`, and a `clippy.toml`
that bans `HashMap`, `HashSet`, and `RandomState`. Every map and set uses `BTreeMap` or `BTreeSet`
so results stay byte-for-byte deterministic.

See the [wallet sync protocol](ofw-wallet-sync-protocol.md) for the state invariants, commit
order, recovery rules and fault tests.

## Modules

- **`error.rs`, `network.rs`, `units.rs`.** `WalletError` carries sanitized variants with no keys,
  descriptors, addresses, or labels. `WalletNetwork` converts losslessly to and from
  `bitcoin::Network`. It also maps to `bitcoin::NetworkKind` for BIP-32 key-version
  classification. `units` parses exact BTC amounts without floats and computes `u128` ceiling fees.
  A fee by weight uses the BIP-141 virtual size `ceil(weight / 4)`. Bitcoin Core rounds the
  weight the same way.
- **`checksum.rs` and `descriptor/`.** The crate checks and computes BIP-380 eight-character
  checksums. `WalletDescriptor` parses watch-only `tr(...)` and `wpkh(...)` descriptors, including
  BIP-86 multipath, Frostsnap multipath, paired descriptors, and static public keys. The parser
  rejects uppercase `H` hardened markers. It also rejects a depth-zero key with a non-zero parent
  fingerprint or child number. BIP-32 test vector 5 lists such keys as invalid, and Bitcoin Core
  refuses such keys. An extended key must end in a `/*` wildcard, so a fixed-path key such as
  `tr(xpub/0/0)` fails with `InvalidDescriptor`. The design asks for one-key `tr()` wallets, and a
  static key covers a single address. `to_keychain_string` splits a multipath descriptor into the
  checksummed single-path descriptor of each keychain. `attach_descriptor_checksum` refuses a
  body with `#`. A parser reads the first `#` as the checksum separator.
- **`derive/`.** `DerivationState` uses `Secp256k1<VerifyOnly>` to cache derived scripts up to the
  configured gap limit (`1..=1_000`). A hard ceiling of `65_536` addresses per keychain blocks
  unbounded growth. Static descriptors allow only one reveal without reuse, and `check_address`
  answers ownership without mutating caches.
- **`tx_verify.rs`.** `verify_raw_tx` decodes the entire transaction without trailing bytes.
  Its canonical consensus serialization must match the input byte for byte.
  The verifier refuses 64-byte non-witness `base_size()` payloads (CVE-2017-12842). It enforces
  `base_size() <= 1_000_000`, `weight() <= 4_000_000`, no duplicate inputs, valid coinbase scripts,
  and sums within `MAX_MONEY`. Accepted transactions wrap `tx.compute_txid()` in `VerifiedTx`.
- **`header_chain/`.** `HeaderChain` anchors at a 2016-block-aligned `Checkpoint`. `apply_headers`
  and `apply_headers_at_time` verify parent links, BIP-113 Median-Time-Past, and optional 2-hour
  future timestamps. They also enforce `SetCompact` bounds, network retargets, Testnet4 BIP-94
  timewarp bounds, and Proof of Work. A batch that replaces stored headers commits only when its
  tip has strictly more cumulative work, and then returns `ReorgInfo`.
- **`pay.rs`.** `check_payable` checks one output script against
  [the payment rules](ofw-script-policy.md). `WalletError::PaymentRefused` holds only the
  `PayRefusal` and displays its exact text. `refuse_unsafe_outputs` checks a transaction in
  output order and returns the first refusal with its zero-based index. The crate re-exports
  `ofw_script_policy` for callers with disclosed scripts. Address ownership, label imports
  and raw transaction checks for history grant no permission to pay.
- **`bip21/`.** `Bip21Uri` parses and encodes `bitcoin:` URIs for one network. Both `parse`
  and `new` call `check_payable` after the secret scan and network check. Raw query names and
  values must hold only BIP-21 `qchar` bytes, so a raw `=` in a value or a non-ASCII byte fails. The
  parser decodes percent-encoded query keys before it checks `req-*` keys and duplicates. It refuses
  hidden controls, secrets, mixed-case Bech32, and encodings over `MAX_BIP21_LEN`. The secret scan
  covers the address and every query name and value, known or unknown, before any other check. It
  skips empty query parts, so `bitcoin:<address>?` and a trailing `&` parse. A part with a value and
  no name, such as `=value`, still fails. An amount may use every spelling of the BIP-21 grammar,
  such as `00.50`, `.5`, or `5.`, also with percent escapes such as `0%2E5`. The parser decodes the
  amount first. It then removes only zeros without value, so the eight-decimal precision check and
  the `MAX_MONEY` check still apply.
- **`text.rs`.** `has_hidden_controls` is the one check of hidden characters for every free-text
  field. It finds Unicode control characters and bidirectional embeddings, overrides, isolates, and
  marks. BIP-21 labels and messages, BIP-329 labels, and every card text field use the check. Each
  format refuses such text with its own error. A BIP-329 label first goes through
  `fold_line_breaks`, which turns each run of line breaks and tabs into one space.
- **`bip329/`.** `LabelStore` imports and exports the BIP-329 record types `tx`, `addr`, `pubkey`,
  `input`, `output`, and `xpub` as JSON Lines. It skips unknown string types. The current BIP-329
  text also defines `spscan` for silent payments. The store skips `spscan` records too, because
  design 20 puts silent payments after 1.0. It accepts the optional BIP-329 fields, such as the
  `heights` history of an address, and keeps only the label, the origin, and the `spendable` flag. A
  line may hold as many JSON values as its `512 KiB` byte cap allows. The JSON of a line nests at
  most 4 levels deep. A record in a wallet card takes the limits of the card in place of these line
  limits. The store keeps only the three fields, so each line of an export still fits the line
  limits.
  - **Network.** `LabelStore::new` binds a store to one network for life. Every write and every
    lookup checks address and extended key references against that network. Each export therefore
    re-imports into a store of the same network.
  - **Freeze flags.** The store keeps `spendable` flags in step across origins. A new record for an
    outpoint that already has a flag takes that flag, so the records of one outpoint always agree.
    An import or a card merges all its records first. It then gives each touched outpoint one flag,
    the last explicit flag or else the old flag. The caps check runs once at the end. It skips each
    record that already holds the new flag, and it serializes each changed record at most twice. The
    serialization work therefore grows linearly with the imported records and the records that they
    change. Two more costs fall outside that bound. `import_jsonl` first copies the whole store with
    its label write order, so a failed import changes nothing. Settling a flag also visits every
    record of the touched outpoint, also a record that keeps its flag. A small import into a large
    store therefore costs time and memory in proportion to the store.
  - **Label text.** Each run of line breaks and tabs in a label becomes one space. A line break is a
    carriage return, a line feed, a next-line control, or a Unicode line or paragraph separator.
    These are U+000D, U+000A, U+0085, U+2028, and U+2029. Some JSON Lines readers split a line at
    each such character. The fold applies when a label is set, imported, or read from a card. A
    multi-line label from another wallet therefore doesn't fail a whole import. Every other hidden
    control still fails the label. An export holds the folded label, so each later export of the
    store re-imports to the same bytes. A label that is blank after the fold clears the record as
    `set_label` does, also in an import or a card. The clear also clears the origin-free label, so
    the fallback of `label_for` stays empty. A record without a label field keeps its stored label.
    The store never keeps a record without a label and without a freeze flag, and an origin alone
    doesn't keep a record. The rule holds for `set_label`, imports, and cards. A line without a
    label and without a `spendable` flag never creates a record. The flag of an outpoint keeps only
    the output records that the store already holds. In an import, each output record sees the flag
    of its outpoint at its own point in the batch. An import therefore gives the same store as its
    lines split over several imports, when each of those imports succeeds. A split can fail where
    the whole import fits, because each import must fit the caps on its own. An addition before a
    removal on a full store is such a case.
  - **Origins.** An origin must be an abbreviated descriptor with only key origins, such as
    `wpkh([d34db33f/84'/0'/0'])`. The supported forms are `pkh`, `wpkh`, `tr`, `multi`, and
    `sortedmulti`, inside `sh` and `wsh` where descriptors allow such nesting. A multisig holds at
    most 3 keys bare, 15 keys directly inside `sh`, and 20 keys inside `wsh`. The store keeps one
    canonical spelling, with a lowercase fingerprint and `'` for hardened steps. The canonical
    spelling of `sortedmulti` also sorts its key origins, because every order of the same keys gives
    the same script. A `multi` keeps the order of its keys. An origin over the `2 KiB` cap fails
    with `InvalidLabelRecord`.
  - **Lookups.** Writes and lookups normalize the reference and the origin through one shared
    function. A lookup therefore finds a record under every spelling that a write accepts.
    `label_for` takes the asking wallet's origin, which `WalletDescriptor::abbreviated_origin`
    gives. It returns the record with that origin first and a record without an origin as the
    fallback. It never returns a record of another origin, so one account never shows another
    account's label. `get` returns only the record with exactly the given origin and has no
    fallback. `recent_labels` follows the rule of `label_for`. It takes the wallet's origin and
    suggests up to 32 distinct labels of that origin or of no origin, newest write first. The
    suggestions come only from labels that records hold now. The store orders the labeled records of
    each origin by their last label write. No other origin can therefore push out the suggestions of
    a wallet. A cleared or replaced label leaves the suggestions. `set_label`
    takes the same origin and writes only that origin's record. Clearing also clears the origin-free
    record, so the fallback can't bring a cleared label back.
  - **Caps.** The caps are `16 MiB` for a document, `64 KiB` for a label, and `100_000` records and
    `12 MiB` for the store. The document cap applies before JSON decoding. The JSON decoder can copy
    a string once before the wallet checks the string. The secret scan of every string comes next.
    Each field then passes its length cap before the store decodes the field or copies the field
    again. An `addr` reference over 90 bytes fails before address decoding, and a `pubkey` reference
    must have 64, 66, or 130 hex digits. An `xpub` reference at depth zero must have the master
    fields of BIP-32, as in a descriptor. The store counts each record as its exact compact JSON
    line, escapes and synced `spendable` flags included. The record and byte caps apply to the store
    after the merge of an import or a card, and never to its line count. An import that clears
    records therefore fits a full store when the result fits. The document cap bounds the records of
    one import. An edit or an import that would pass a cap fails and changes nothing, so every
    export re-imports. The label write order holds about two copies of each labeled record key, so
    the store caps also bound the order.
- **`card/`.** `WalletCard` parses, validates, and encodes version-1 public wallet cards. A card
  holds the name, network, descriptor, optional threshold, birthday height, signers, and optional
  labels. Each signer holds a slot, a name, a kind, a manufacturer, a stable id, and an optional
  fingerprint. A card with a `t`-of-`n` threshold must name all `n` signers. The manufacturer and
  the id must be ASCII. No two signers may share a manufacturer and an id, compared without case and
  outer spaces. ASCII lowercase is a complete caseless comparison, so a threshold never counts one
  device twice. Embedded labels follow the JSON Lines rules, so a card skips unknown BIP-329 types
  too. `to_json` is the only public encoder. It checks every card invariant before it encodes the
  card. It then checks the `2 MiB` cap on the encoded card. No public path therefore writes a card
  that `parse_json` refuses. The section "Wallet card format, version 1" specifies the JSON of a
  card.

## Wallet state and commits

`WalletState::new` takes the derivation state, birthday height and a trusted checkpoint on
the descriptor's network. Both derivation cursors can survive removal of a transaction.
`replace_labels` accepts a replacement store on the same network. It updates frozen balances
and checks the complete snapshot size before publishing the change.

`WalletState::apply_sync_update` consumes the changes from a trusted adapter. The adapter checks
backend claims, missing history, proof coverage, the clock and session budgets. The state layer
receives verified transaction bytes and the resulting statuses. A missing entry in the batch
leaves the stored entry alone unless a verified fork disconnected it. The adapter must reject
a missing active confirmation in a server response before building this batch.

- `state/apply.rs` stages changes on a clone. A header update must start at the same checkpoint,
  except for an [explicit rescan](#explicit-rescan).
  A fork must have strictly greater work and stay within the depth limit. A Core update can
  extend the tip past the verified headers, but `SyncUpdate::core` refuses any rollback. A
  header update that marks any
  transaction as `source_trusted` fails with `UntrustedSource`, because only the user's own Core
  node can vouch for a transaction. On reconfirmation at the same block, an SPV anchor keeps
  its transaction index. A later report without an anchor keeps the first stored bytes,
  because a txid does not commit to the witness.
- `state/fork.rs` stages `SyncUpdate::core_reorg`, which can lower or replace the tip. The
  adapter proves the active chain, the highest shared block and the same backend, as the
  [sync protocol](ofw-wallet-sync-protocol.md#verified-core-fork) lists. The wallet refuses a
  fork below the checkpoint or above either tip, and any contradiction with a block it knows.
  It then disconnects the confirmations above the shared block in the same way as a header fork.
- `state/index.rs` checks anchors and parent amounts before filtering unrelated transactions.
  It matches heights and hashes in both directions across the tip, headers and anchors.
  It follows newly derived scripts until no further output extends either branch. A disconnected
  transaction loses its anchor, mempool status and trust. A new report can replace that
  conflict. A confirmed descendant overrides it for as long as the proof holds.
- `state/positions.rs` checks that every proved position leaves enough distinct slots for
  its same-block ancestors. It starts with the earliest proved position and works back through
  any Core confirmations. It checks that each implied coinbase can take position zero
  in a distinct block before maturity, skipping genesis and blocks with anchored rewards.
  A spend of an implied reward counts maturity from the first such block. These temporary positions never
  enter the snapshot.
- `state/relations.rs` indexes parents, children and input contenders. It filters only
  incoming components disconnected from both the wallet and stored records. Foreign
  evidence stays out of the wallet history view.
- `state/canonical.rs` derives upper bounds on ancestor heights from confirmed children,
  including the maturity delay for coinbases. A confirmation count for an implied parent
  is a lower bound. The wallet never fills in a missing anchor.
  The resolver visits records in descending order of confirmation, active mempool status,
  source trust and txid. It settles the undecided ancestors of a candidate first, the
  stronger of two parents before the weaker. A losing record takes its descendants out of
  contention. A strong child thus gives a weaker parent priority, even if the child itself
  loses. A walk does not read through a lost record, so the ancestors behind one keep their
  own priority. A walk decides every record it reads, so no later walk repeats that work.
- `state/history.rs` rebuilds balances and UTXOs from canonical records. The
  `TxSummary::reason` field is empty for a canonical transaction. Otherwise
  `NonCanonicalReason` identifies a competing spend, disproof, value exclusion,
  server conflict, immature input or rejected ancestor. Pending change needs active mempool status,
  source trust and trusted wallet inputs. Frozen outputs and immature coinbases
  contribute no spendable value.
- `state/value.rs` checks confirmed value independently of pending spends. If total value
  exceeds `MAX_MONEY`, it excludes the largest untrusted net gains first, breaking ties
  by higher txid. It accounts for each excluded branch once and repeats selection to
  release inputs to rivals. If the rivals also overflow, it reserves space for positive
  pending gains from smallest to largest before a final selection. Sync and restore
  derive these exclusions from the same evidence.
- `state/eviction.rs` protects confirmed and locally trusted history, broadcasts, explicit
  transaction, input and output labels, output flags and their wallet funding. All other
  unconfirmed records share the raw byte budget. Sync visits eligible value exclusions
  first, then ordinary roots, then payments to labeled addresses. Spends funded only by
  trusted wallet outputs come last, the largest first. The other groups use ascending txid
  order. Removal follows descendants up to a protected child and subtracts each removed
  record's raw and encoded bytes once. The remaining evidence determines the new winners and
  value exclusions. A kept non-canonical transaction that loses an ancestor is marked as
  conflicted, so it cannot become canonical until a new report arrives. One
  `SyncWarning::EvictedUntrusted` counts every removal. If protected history exceeds 16 MiB,
  `WalletError::SnapshotFull` leaves the committed wallet unchanged.

The Core adapter can add `SyncWarning::ClampedFromBirthday` to the report. The node pruned blocks
after the wallet's birthday, so the app must tell the user that older payments can be missing and
that only a node with all blocks since the birthday can find them. The wallet never creates it.

### Proven confirmations

`state/spv.rs` holds `StoredTx::spv_confirmed`. It takes a `VerifiedTx`, an `SpvProof` and the
`HeaderChain` that must contain the block. The wallet checks the branch, the position and the header
itself, so an adapter can't state a proven confirmation as a claim. The commit checks the block
again against the chain of the batch. The [sync
protocol](ofw-wallet-sync-protocol.md#proven-confirmation) lists what the adapter still has to do.

### Explicit rescan

`SyncUpdate::rescan` commits a header chain that starts at an earlier checkpoint, with the history
found from there. `state/rescan.rs` requires that the chain passes the committed checkpoint and
tip. It disconnects each stored confirmation that contradicts the new chain, as a fork does. A
confirmation below the start of the chain usually can't be checked and stays. The commit keeps the
rest of the wallet and compacts the headers again. The checkpoint never ends lower than before. The
[sync protocol](ofw-wallet-sync-protocol.md#explicit-rescan-r1) lists each check and the adapter's duties.

## Snapshot format, version 1

`WalletStore` saves one wallet atomically. The storage implementation must seal the canonical
bytes and authenticate them before restore. The in-memory store in the fault tests simulates the
save boundary. The crate has no disk storage dependency.

`state/snapshot/` uses a binary layout. All integers are unsigned and little-endian. A byte field
starts with its length as a 32-bit integer. Text fields use UTF-8. Hashes use the 32 internal
bytes in Bitcoin consensus order. A block reference is a 64-bit height followed by a hash.
The fields below occur once, in this order.

1. The four bytes `OFWS`, 32-bit version 1, network name field and checksummed descriptor field.
2. The 64-bit birthday height and 32-bit gap limit. Each branch, external then internal, stores
   the highest revealed index and highest used index as 32-bit integers. An absent index is
   `u32::MAX`.
3. The wallet tip and checkpoint as block references. The checkpoint carries its 32-bit compact
   target and timestamp. A non-genesis checkpoint adds ten 32-bit prior times, oldest first.
   A 32-bit header count precedes the contiguous 80-byte headers after the checkpoint.
4. A 32-bit transaction count, then records in ascending `bitcoin::Txid` order. Each record has
   the txid, raw transaction byte field and one status byte. Status 0 adds active mempool and
   source trust flags, each a byte of 0 or 1. Status 1 records a backend conflict, a disconnection
   or a non-canonical transaction that lost an ancestor to eviction.
   Bit 2 (value 4) persists an impossible input index or amount on either status.
   Temporary immaturity depends on the current tip and never sets this bit.
   Repeating the pending claim cannot clear that bit. Status 2 adds a
   Core-confirmed block reference. Status 3 adds a 64-bit SPV transaction index and the block
   reference.
5. A byte field containing the canonical BIP-329 JSON Lines export. Label suggestion order is
   transient. Freeze flags persist with the labels.

Restore rejects inputs over 16 MiB before parsing. It bounds the transaction count by the space
left for records and checks the label export limits before JSON decoding. Restore checks
the network, replays headers and calls `verify_raw_tx` with each transaction's stored txid.
It rechecks the index, imports the labels and requires an identical snapshot re-encoding.
It derives implied confirmations, the canonical set and any value exclusions again.
It checks the confirmed total before rebuilding balances and UTXOs. Stored
checkpoint data, historical proof results and backend observations rely on authentication.
The snapshot omits Merkle branches, session caches and unfinished work.

## Header chain boundary

`HeaderChain` retains the verified suffix. Only a complete wallet update can compact the wallet's
chain. It keeps at least the larger of 2,016 blocks and the requested reorg depth when enough
headers exist. A rescan never moves the checkpoint back, so fewer headers than the requested reorg
depth can remain after it. It advances the checkpoint by whole difficulty periods, saves the ten preceding
timestamps and measures work from the new checkpoint. Resetting the suffix for Core preserves the
whole checkpoint.

A `Checkpoint` after genesis carries `prior_times`, the timestamps of the ten blocks before the
checkpoint, oldest first. The caller supplies these timestamps and trusts them together with the
hash, bits, and time. `Checkpoint::new` takes exactly ten timestamps and doesn't check their
values. It also refuses height zero. The fields are private, so a non-genesis checkpoint without
prior times can't exist. Only `Checkpoint::genesis` has no prior times. `HeaderChain` takes the
BIP-113 window from stored headers and `prior_times`. It thus checks Median-Time-Past on every
header from `cp + 1` onward. Every Regtest header carries the bits `0x207fffff`, so a Regtest
checkpoint with other bits fails with `InvalidCheckpoint`.

A `HeaderChain` keeps raw header bytes only for a genesis checkpoint, because the `bitcoin` crate
holds the genesis block. A proof in the block of a later checkpoint brings the raw header, and the
wallet compares its hash with the checkpoint.

### Deferred

- Fork staging holds streamed header downloads. `apply_headers` keeps the fork-work check.

## Network client boundary

The crate uses only its own types and the `bitcoin` types. The sync branch converts to and from
the Core RPC and Electrum client types at its own boundary.

### Moved

- The sync branch builds the Bitcoin Core `importdescriptors` entries. Each entry takes
  `WalletDescriptor::to_keychain_string` and the range, `active`, and `internal` flags.
- The sync branch maps `WalletNetwork` to and from `ofw_core_rpc::ChainNetwork`.
- The sync branch converts txids and block hashes to and from the Core RPC and Electrum hash
  types. The byte-array constructors of both sides keep the internal byte order.

## Format boundary

`bip21/`, `bip329/`, and `card/` read and write formats on their own. They use no wallet state
type. A format that needs a key into wallet data uses the smallest pure type, such as an
`OutPoint` or a txid string. The snapshot includes a label store and its freeze flags.

### Deferred

- Card recovery builds a wallet from a card, with or without a trusted checkpoint. A card for a
  static descriptor also needs a reveal cursor.
- `reveal_next_receive` requires a label. The rebuild orders the reveal cursor against the label
  store caps.
- History views look up labels and pass the wallet's `abbreviated_origin` to `label_for`. The
  unlabeled-coin notifications also look up labels.
- Label imports and card parsing run off the main thread, because a crafted file can cost seconds
  of secret scanning.

## Wallet card format, version 1

A wallet card is one UTF-8 JSON object. Design 20 puts the card specification in the OpenFROST docs,
so this section is the normative specification. `WalletCard::to_json` writes compact JSON with the
members in the order of the tables below. `WalletCard::parse_json` accepts the members in any order,
with white space between tokens.

The parser refuses a document over `2 MiB`, a repeated member name, more than 262,144 JSON values,
and nesting deeper than 16 levels. The canonical encoding of the parsed card must also fit in
`2 MiB`. The encoding can be longer than the input, for example when the input leaves out the
descriptor checksum, which the encoder adds. In a canonical string, the encoder puts a backslash
before each quotation mark and each backslash. The encoder writes U+0008, U+0009, U+000A, U+000C,
and U+000D as `\b`, `\t`, `\n`, `\f`, and `\r`. Each other character below U+0020 becomes `\u` and
four lowercase hexadecimal digits. Every other character, the solidus `/` and non-ASCII text
included, stays raw UTF-8. The parser ignores unknown members, but the secret scan covers unknown
members too. The members `version`, `birthday_height`, `t`, `n`, and `slot` must be non-negative
integers without a fraction or an exponent. Other numbers, such as the `value` and `rate` members of
a BIP-329 record, may be any JSON number. The parser ignores these numbers. Where a table allows
`null`, a member with the value `null` counts as absent.

| Member | Type | Required | Rule |
|---|---|---|---|
| `version` | number | yes | The value must be `1`. |
| `name` | string | yes | The text has 1 to 128 bytes and holds more than white space. It holds no control characters and no bidirectional controls. |
| `network` | string | yes | The encoder writes `main`, `testnet3`, `testnet4`, `signet`, or `regtest`. The parser also accepts `bitcoin`, `test`, and `testnet`. The network must be the network that the caller expects. |
| `descriptor` | string | yes | The value is a watch-only `tr(...)` or `wpkh(...)` descriptor for the card's network, with at most 2,048 bytes. The encoder always adds the BIP-380 checksum. The parser verifies a checksum when the descriptor has one. The section "Card descriptors" gives the grammar. |
| `birthday_height` | number | yes | The value is a block height that fits in 64 bits. |
| `threshold` | object or `null` | no | The object holds the numbers `t` and `n`, with `1 <= t <= n <= 64`. A card with a threshold lists exactly `n` signers. The encoder leaves out the member when the card has no threshold. |
| `signers` | array | yes | The array holds 0 to 64 signer objects. A card without a threshold also needs the member. |
| `labels` | array or `null` | no | The array holds BIP-329 record objects. The byte and value limits of the card bound the array, and the record cap of `bip329/` applies to the merged store. Each object follows the field rules and the merge rules of `bip329/`, so the parser skips unknown string types. The limits of the card replace the limits of a JSON line. An embedded record can therefore be longer or nest deeper than a line of a JSON Lines import. The encoder leaves out the member when the card has no label store. |

Each signer object holds these members.

| Member | Type | Required | Rule |
|---|---|---|---|
| `slot` | number | yes | The value is 0 to 65,535 and is unique in the card. |
| `name` | string | yes | The rule of the card `name` applies. |
| `kind` | string | yes | The rule of the card `name` applies. |
| `manufacturer` | string | yes | The rule of the card `name` applies, and the text must be ASCII. |
| `id` | string | yes | The rule of the card `name` applies, and the text must be ASCII. No two signers share a manufacturer and an id, compared without ASCII case and outer spaces. |
| `fingerprint` | string or `null` | no | The value is the 4-byte BIP-32 key fingerprint as 8 hexadecimal digits. The encoder writes lowercase digits and leaves out the member when the signer has no fingerprint. |

A card that breaks a rule fails with `InvalidWalletCard`. A card for another network fails with
`WrongNetwork`, and an unknown network name fails with `InvalidNetwork`. A card with a secret
anywhere fails with `PrivateKeyRefused`, also a card that doesn't decode as JSON. Errors in the
descriptor and in the labels keep their own kinds, such as `InvalidChecksum` or
`InvalidLabelRecord`.

The example below is a 2-of-3 card with two labels, with white space added. The test
`wallet_card_format.rs` parses this example and compares the example with the encoder output.

```json
{
  "version": 1,
  "name": "Family savings",
  "network": "main",
  "descriptor": "tr([73c5da0a/86'/0'/0']xpub6BgBgsespWvERF3LHQu6CnqdvfEvtMcQjYrcRzx53QJjSxarj2afYWcLteoGVky7D3UKDP9QyrLprQ3VCECoY49yfdDEHGCtMMj92pReUsQ/<0;1>/*)#kjk9q86c",
  "birthday_height": 840000,
  "threshold": { "t": 2, "n": 3 },
  "signers": [
    {
      "slot": 1,
      "name": "Alice",
      "kind": "frostsnap",
      "manufacturer": "Frostsnap",
      "id": "fs-01a7",
      "fingerprint": "73c5da0a"
    },
    { "slot": 2, "name": "Bob", "kind": "frostsnap", "manufacturer": "Frostsnap", "id": "fs-02b8" },
    { "slot": 3, "name": "Carol", "kind": "openfrost", "manufacturer": "OpenFROST", "id": "of-7c21" }
  ],
  "labels": [
    {
      "type": "tx",
      "ref": "4a5e1e4baab89f3a32518a88c31bc87f618f76673e2cc77ab2127b7afdeda33b",
      "label": "Genesis",
      "origin": "tr([73c5da0a/86'/0'/0'])"
    },
    {
      "type": "addr",
      "ref": "bc1p5cyxnuxmeuwuvkwfem96lqzszd02n6xdcjrs20cac6yqjjwudpxqkedrcr",
      "label": "Savings"
    }
  ]
}
```

### Card descriptors

The `descriptor` member takes the grammar of `WalletDescriptor::parse`, a subset of BIP-380,
BIP-386, and BIP-389.

- The script is `tr(KEY)` or `wpkh(KEY)`. Other scripts, such as `sh`, `wsh`, `pkh`, and multisig,
  fail.
- A key origin `[fingerprint/step/...]` before the key is optional. Its fingerprint has 8
  hexadecimal digits, and its path has at most 16 steps. Its steps may be hardened with `'` or `h`.
- A static key is 66 hexadecimal digits for a compressed key. `tr` also takes 64 hexadecimal digits
  for an x-only key.
- An extended key is an `xpub` on mainnet and a `tpub` on the other networks. A key for another
  network fails with `WrongNetwork`. At depth zero, its parent fingerprint and its child number must
  be zero.
- The derivation suffix of an extended key ends in `/*`. Before the `*`, the suffix has at most 17
  steps, and every step is unhardened. The key depth plus the suffix steps, the `*` included, is at
  most 255.
- The last step before the `*` may be a BIP-389 selector `<a;b>` with two different indices. The
  selector can't stand in any other place, and it can't have three or more indices.

The parser accepts each descriptor in this list.

- `tr([73c5da0a/86'/0'/0']XPUB/<0;1>/*)` is the form that the encoder writes, without its checksum.
- `wpkh([73c5da0a/84h/0h/0h]XPUB/0/*)` has one branch and `h` for the hardened steps.
- `tr(XPUB/7/<2;3>/*)` has a step before the selector.
- `tr(XPUB/*)` derives directly from the extended key.
- `tr(79be667ef9dcbbac55a06295ce870b07029bfcdb2dce28d959f2815b16f81798)` holds a static x-only key.
- `wpkh(0279be667ef9dcbbac55a06295ce870b07029bfcdb2dce28d959f2815b16f81798)` holds a static key.

The parser refuses each descriptor in this list.

- `tr(XPUB/<0;1>/2/*)` has a step after the selector.
- `tr(XPUB/<0;1;2>/*)` has three indices in the selector.
- `tr(XPUB/<0;0>/*)` has the same index twice.
- `tr(XPUB/0h/*)` has a hardened step in the suffix.
- `tr(XPUB/0)` has no `*` at the end.
- `sh(wpkh(XPUB/0/*))` uses an unsupported script.
- `wpkh(79be667ef9dcbbac55a06295ce870b07029bfcdb2dce28d959f2815b16f81798)` has an x-only key.

In these lists, `XPUB` stands for the extended key of the example card. The test
`wallet_card_format.rs` reads both lists and checks each descriptor.

## Security

- **Key refusal.** `WalletDescriptor::parse`, `Bip21Uri`, `LabelStore`, and `WalletCard` reject
  extended private keys, WIF secrets, and BIP-38 encrypted private keys with
  `WalletError::PrivateKeyRefused`. One rule covers every input. Every string that an input decodes
  to passes the scan before any other check, and only the size cap of the whole input runs first.
  `PrivateKeyRefused` therefore wins over every other error. For a BIP-21 URI the scan covers the
  address and every query name and value, also `amount`, `req-*`, and unknown parameters. For a
  BIP-329 line and a card the scan covers every object key and every string. Skipped record types
  such as `spscan` and unknown members get the same scan. An import scans every line, also after the
  first other error. A BIP-329 line or a card that doesn't decode gets one scan of its raw text,
  after the size cap. `set_label`, `Bip21Uri::new`, and `WalletCard::to_json` also scan their text
  before any other check. The BIP-21 scan decodes percent escapes leniently, so `%00`, a bad escape,
  or bytes that aren't UTF-8 can't hide a key. The strict decoder still refuses such input after the
  scan. The descriptor scan covers the whole input and skips only a well-formed trailing checksum,
  so text after any other `#` gets the same scan. `from_pair` scans both inputs before it parses
  either input. The scan decodes a Base58 window only when the window starts with a prefix that
  every key of its kind shares. One scan decodes at most 256 candidates. A scan that needs more
  refuses its input with the same `PrivateKeyRefused`, so decoy text can't hide a later secret. A
  label with more than 256 WIF-prefixed windows is therefore refused, also inside a label import or
  a card. Errors never echo input.
- **Scan budget per field (ruling).** Each scanned string keeps its own budget of 256 decodes, also
  inside an import or a card. A refusal therefore depends only on the string, and every accepted
  field re-imports in any document. A budget per document would make a refusal depend on the other
  fields. A store built by single edits could then export a file that its own import refuses. The
  byte caps bound the total work. Every decode needs a window start, and a string reaches 256
  decodes only with about 560 bytes of decoy text. A crafted `16 MiB` import therefore holds at most
  about 6.5 million decodes. A release build cleared such a file in 5.3 seconds on one core of a
  heavily loaded machine. The rebuild must run label imports and card parsing off the main thread.
- **Seed phrases (ruling).** The scan doesn't look for BIP-39 seed phrases. Design 20 keeps keys
  and seeds out of the wallet, but it names no refusal of phrases in public text. A word-list check
  would also refuse ordinary labels, because many BIP-39 words are common English words. The BIP-38
  check costs only a `6P` prefix check and one bounded decode, so the scan covers BIP-38 keys.
- **Proof tokens.** Only `verify_raw_tx` creates `VerifiedTx`, so a caller can't pass an
  unverified transaction where the API needs a verified transaction. Only
  `StoredTx::spv_confirmed` and an authenticated snapshot create an SPV anchor.
- **Checkpoints and difficulty.** `Checkpoint::default_for_birthday` returns genesis without
  hardcoded post-genesis hashes. A caller that starts at a recent birthday should pass a trusted
  2016-aligned checkpoint with its ten prior timestamps. `HeaderChain` never skips the BIP-113
  check, also on `cp + 1..=cp + 10`.
- **Signet SPV boundary.** On `WalletNetwork::Signet`, 80-byte header checks verify Proof of Work
  and 2016-block retarget continuity only. They don't check the BIP-325 coinbase witness challenge,
  because 80-byte headers carry no block bodies.
- **Privacy in logs.** `WalletDescriptor`, `DerivationState`, `VerifiedTx`, `HeaderChain`,
  `Bip21Uri`, `Bip329Record`, `LabelStore`, `CardSigner`, `WalletCard` and `WalletState` implement redacted
  `Debug`.

## Secrets in memory

`ofw-wallet` is strictly watch-only and never stores, signs with, or exports private keys.
`descriptor/secret.rs` screens descriptors, BIP-21 fields, BIP-329 fields, and card fields for
extended private keys, WIF secrets, and BIP-38 encrypted private keys. It never constructs
`bitcoin::bip32::Xpriv` or `bitcoin::PrivateKey`. Candidate Base58Check tokens decode into stack
arrays, `[u8; 38]` for WIF, `[u8; 43]` for BIP-38, and `[u8; 82]` for extended keys. Checksum checks
use stack `[u8; 32]` SHA-256d buffers. Before it returns, the checker wipes the decoded array and
both digest outputs with `ofw_secret::wipe`.

Use `screen_input` to check bounded text before storing a watch-only edit.
It runs `screen_plain_input` on the original and on each applicable decoded form
from `INPUT_DECODERS`. These decode percent escapes and JSON string escapes
independently. The JSON pass uses the parser’s escape reader, including
short escapes and surrogate pairs. It leaves incomplete escapes literal and
continues scanning. A third pass covers mixed escapes when both occur. The decoders
use `ofw_secret::Secret` and treat non-ASCII bytes as token boundaries.
A field can register the same check and decoders directly. Callers set the
length cap and wipe their own input on refusal. These copies serve only the key
scan. Format parsers still check their decoded fields.

The BIP-21 scan decodes each query name and value into an `ofw_secret::Secret` buffer, which wipes
its bytes on drop. This crate borrows caller inputs as `&str` and does not wipe caller buffers or
internal `Sha256::digest` register state. The JSON decoder copies each string before the scan, and
the crate doesn't wipe those copies. Higher layers that accept clipboard or keyboard input must wipe
their own buffers after refusal.

## Dependencies

This crate adds `bitcoin` `0.32.8` with default features off and `features = ["std"]`, together
with its 14 transitive crates from the frostsnap closure. It also depends on the workspace crates
`ofw-codec`, `ofw-json`, `ofw-merkle`, `ofw-script-policy` and `ofw-secret`, plus `sha2`. `ofw-json` parses label lines and wallet
cards under strict size and depth limits. It depends on no network client, so neither
`ofw-core-rpc` nor `ofw-electrum` is in its dependency tree. No RNG implementation such as
`rand` or `getrandom` enters `wallet/Cargo.lock`, and neither do `serde`, `rusqlite`,
`miniscript`, or `bdk`. The lock file holds `rand_core` 0.6 and 0.9, which bring only the RNG
traits of `hpke` and `elliptic-curve`. This crate doesn't use `rand_core`.

## Fuzzing

Eight fuzz targets in `wallet-tools/fuzz/` exercise the untrusted parsers in this crate.

- `descriptor_parse` feeds arbitrary UTF-8 to `WalletDescriptor::parse` across networks and checks
  canonical round-trips.
- `raw_tx_verify` feeds arbitrary bytes to `verify_raw_tx`. It checks consensus bounds, txid
  consistency, and that each accepted transaction re-encodes to its exact input bytes.
- `header_chain_parse` feeds arbitrary 80-byte headers to `HeaderChain::apply_headers_at_time` and
  `expected_retarget_bits` across networks. In checkpoint mode the checkpoint takes its hash from
  the parent field of the first header, so every batch reaches the Median-Time-Past check.
- `address_check` feeds arbitrary UTF-8 to `DerivationState::check_address` for a fixed BIP-86
  wallet. It checks that an owned answer names an index with the same script, and that each
  derived address checks as owned at its own index.
- `amount_parse` feeds arbitrary UTF-8 and integers to the amount parsers, formatters, and fee
  helpers. It checks the `MAX_MONEY` bound, exact round-trips, and equal fees by weight and by
  virtual size.
- `bip21_parse` feeds arbitrary UTF-8 to `Bip21Uri::parse` and checks canonical round-trips.
- `bip329_parse` feeds arbitrary JSON Lines to `LabelStore::import_jsonl` and checks that exports
  re-import to the same bytes and an equal store.
- `wallet_card` feeds arbitrary UTF-8 to `WalletCard::parse_json` and checks canonical
  round-trips.

`header_chain_parse` starts at a checkpoint on a difficulty boundary and applies at most 64
headers, so it never reaches a retarget header. The unit tests in `header_chain/pow_tests.rs`
check the retarget rules at a boundary.
