# ofw-psbt

[`ofw-psbt`](../../wallet/crates/ofw-psbt) handles standard version 0 PSBTs for
one-key `tr()` wallets. It uses the `bitcoin` crate for [BIP 174](https://bips.dev/174/)
maps, [BIP 371](https://bips.dev/371/) Taproot fields and
[BIP 341](https://bips.dev/341/) key-path signature hashes. It holds no signing
keys. The signer protocol, draft OpenFROST fields, file I/O, clipboard access,
QR display and broadcast sit outside this crate.

## Build

Call `build` with the wallet descriptor, an
[`ofw-select`](ofw-select.md) selection, a trusted slice of `WalletCoin`,
recipient scripts, the optional reserved change index and the chosen lock time.
For a draft with change, call `ChangeReservation::reserve` on the issuing
wallet's current `DerivationState`. It reveals the next internal child.
Persist the advance and `reservation.index()` together under this draft
before use. Set `AddressHistory::reserved_change` from that record.
Keep the reservation for import and later checks of this payment.
On cancellation, abandonment or completion, remove the active reservation.
Keep the issuance cursor advanced. Never assign that index to a new draft.
Each wallet coin pairs a selector coin with its receive or change branch and
child index. The wallet supplies the actual payment scripts in recipient order.
The selector knows only their lengths and classes. The caller must bind each
script to the intended recipient and network before selecting coins.

The builder matches coins by outpoint in wire order. It rejects duplicate
snapshot entries, missing or frozen picks, mismatched values or confirmation status, inconsistent
outputs, and differences in the selected payment total, fee or signed weight.
The transaction uses version 2 and sequence `0xfffffffd` for every input.
That sequence signals replacement and leaves absolute lock time enabled.

Each input carries `witness_utxo` and `tap_internal_key`. When the origin
is known it adds one `tap_key_origins` entry with no leaf hashes. The builder omits
`non_witness_utxo`. It appends change only when the selection includes it
and the caller provides a child on the internal branch. Only change receives
output key metadata. The builder never adds global extended keys.

The wallet exposes its key origin and public derivation suffix in the canonical
single-branch descriptor. Build and import require an explicit account origin
to match the depth of its extended key. The builder preserves hardened steps, appends
the actual public suffix and child, and compares the resulting Taproot program
with [`DerivationState::script_at`](ofw-wallet.md). The wallet's derivation cap
applies. A master extended key can supply its own fingerprint. For other
extended keys and fixed keys without an origin the builder omits the
derivation entry on both inputs and change. Fixed keys support external
index zero only.

## Import and review

Use `Outside` for the first review of a new payment from another app.
Use `Import` for local drafts, returned packets and replacements. Both
take a complete snapshot of unspent wallet coins, including frozen ones.
Keep the reviewed transaction's own outputs in the snapshot after sync.
For synced rechecks and verified replacements, include the wallet inputs
spent only by this payment or its conflicting versions. Leave out
outputs of the versions being replaced. They cannot survive the replacement.
Verify each coin's outpoint, amount, descriptor location and current freeze
status independently. Include each coin once. Never populate the snapshot
from the incoming packet.

Supply the expected lock time, current `DerivationState` and
`AddressHistory`. For `Import` also supply the draft's change reservation,
if any.
Use `parse` for bytes from a file or decoded QR message. Use `parse_base64`
for strict padded text without whitespace.
The [`psbt_import` fuzz target](../../wallet-tools/fuzz/fuzz_targets/psbt_import.rs)
checks both paths and round trips accepted packets.

| Input | Limit |
| --- | --- |
| Binary PSBT | `MAX_PSBT_BYTES`, 1,048,576 bytes |
| Base64 | `MAX_BASE64_BYTES`, 1,398,104 bytes, subject to the binary cap |
| Animated QR | [`ofw-qr`](ofw-qr.md) limits the payload to 65,536 bytes |
| Unsigned transaction | 2,048 inputs and 12,000 outputs |
| Key-value pairs | 16,384 across all maps |
| Witness | 65,536 items per stack |
| Output Taproot trees | Depth 32, 256 leaves and 65,536 script bytes across the packet |

The reader walks all maps before decoding. It checks transaction vectors,
scripts, witness items and Taproot hash counts against their enclosing fields. It rejects truncated or trailing
data, nonminimal CompactSize types and proprietary subtypes, [version 2 fields](https://bips.dev/370/)
and incompatible network families in global extended keys. Each global
extended key needs one path step per level of depth. The path to the key
may include hardened steps. A PSBT has no general network tag. Scripts
alone cannot identify a network. Only the caller can bind a packet to the
correct wallet and chain.

Before signing, the reader runs `ofw_wallet::verify_raw_tx` twice. It checks
the unsigned transaction, then a copy with placeholders for wallet signatures
and any final fields supplied by other parties. Each input needs a witness
UTXO or a previous transaction that passes the wallet checks and matches
the outpoint. When both appear they must agree. The reader checks
the money supply bounds on both totals and rejects a negative fee.

A known outpoint identifies a wallet input even if the sender removes its
origin. A prevout script found anywhere in the issued range or gap without
a matching snapshot coin fails with `UnknownCoin`, even after finalization.
A finalized wallet input is always an error. Each wallet input needs
the exact amount, derived script and internal key. An origin for the wallet key
must match its full path and fingerprint. Extra Taproot and BIP 32 entries
for unrelated keys with other fingerprints remain in the packet. The reader
refuses script-path data, including all four BIP 174 hash preimage maps.
The wallet signs only by key path and has no use for hashlock data.
Only the default sighash is allowed. A wallet
fingerprint on an unknown outpoint also fails. The reader treats a fingerprint
as a claim that requires proof. Other inputs stay visible as foreign.

### New payments from another app

Give `Outside` mutable access to the wallet and this new draft's history.
Start with empty reservation fields and no live versions. Use `parse` or
`parse_base64` for PSBTs. Use `check_outputs` for a decoded raw transaction.
The raw path checks transaction structure and address use. The caller
remains responsible for verifying the inputs, fee, signatures and policy.

Both paths accept up to one fresh internal output and any distinct fresh
receive outputs in the wallet's gap. The app that built the transaction
may have skipped indexes. Success advances each affected cursor through
the last such index and records the reservations in `reserved_change`
and `reserved_receives`. Skipped indexes stay unavailable. Failure leaves
the wallet and reservations unchanged. If advancing the cursor reveals
another wallet output beyond the original gap, review stops. Refresh the
trusted issuance record and scan range before trying again.

Persist these changes together with the draft before using it. Coordinate
issuance through one issuing app. Use `ChangeReservation::restore` for
the accepted change and `Import` for all subsequent checks.

### Addresses and change

On each ranged branch, keep `DerivationState` current through the highest
issued, used or snapshot coin index plus the configured gap. A coin at
index 4 with a gap of 20 requires scripts through index 24, inclusive.
Fixed keys have only index zero.

Both readers check this range before classifying PSBT or raw outputs.
If the cache falls short, review returns `DeriveFurther { keychain, through }`
before reserving any addresses. Update used indexes from trusted records
with `mark_used`, restore issuance and retry once the cache covers `through`.
The required index clamps at the wallet's derivation cap, so a full cache
always covers that branch.

The reader looks up each output's exact script in the cache and records the
match in `Payment::wallet_location`. PSBT key origins cannot create or erase it.
Scripts beyond the cache can go unrecognized, so keep the issuance record
current. A claimed change path outside the cache fails.

Supply the current draft's issuance record in `AddressHistory`. Key the
payment history sets by decoded script. Checks apply even when the packet
omits or contradicts wallet metadata.

| Set or condition | Review result |
| --- | --- |
| Address of a snapshot coin, except the transaction's own outputs after a common input matches | Refuse with `RetiredAddress` |
| `retired`, including spent, evicted and reorganized payments | Refuse with `RetiredAddress` |
| `open_requests` | Refuse with `OpenRequest` |
| Outside address in `paid_before` | Warn with `PaidBefore` |
| Outside address in `other_drafts` | Warn with `OtherDraft` |
| Multiple outputs pay one outside address | Warn with `DuplicatePayment` on each |
| Receive index without an active reservation for this draft | Refuse with `ReusedAddress` |
| Duplicate or previously paid wallet address, or another draft’s wallet address | Refuse with `ReusedAddress` or `Change` |

A snapshot coin proves prior use even when the transaction leaves it
unspent and the wallet has yet to update `retired`. On first import,
`Outside` checks retirement before issuance. An issued index with a
snapshot coin returns `RetiredAddress`. If the index is neither retired
nor reserved by an open request, issuance alone returns `ReusedAddress`.

Address warnings and errors name the output position. A change mismatch
can apply to the whole transaction. Include all retired and open addresses
on both chains. The caller keeps these records across restarts and supplies
fresh records for each review.

Send a self-transfer, consolidation or CPFP child to a fresh index.
A payment to a wallet receive address passes only at an index the caller
reserved for this draft. This includes addresses in the lookahead gap.
For a new local draft, call `reveal_next(KeychainKind::External)` and
persist the advance and the index in this draft's `reserved_receives`.
`Outside` stages these reservations on first review of a new payment.
Cancellation burns the indexes.

On recheck, `Import` requires exactly one output to the reserved change
script. Without a reservation any recognized internal output fails.
On both branches the reader derives the script and internal key. Output
key metadata is optional. A supplied internal key or wallet origin must
agree. Redeem scripts, witness scripts and script trees contradict these
key-path outputs. Receive outputs remain visible as payments. An alternate
Taproot tree changes the script even with the same internal key. When
a tree payment claims a wallet key, the reader requires
`PSBT_OUT_TAP_INTERNAL_KEY` to check the tree commitment. A missing
field returns `MissingTreeInternalKey`. The reader verifies the wallet
claims and keeps the payment visible.

After a restart, restore both issuance cursors and the wallet's used indexes.
Call `ChangeReservation::restore(&wallet, &history)` for a draft with an
active change index. It derives the script again without moving a cursor.
A later payment may have advanced past that draft on either branch.
Only the trusted issuance record identifies which older indexes are still
reserved. Never reconstruct the record from a PSBT or a cursor alone.

For a new draft, leave `common_inputs` as `None`. To keep a reservation
when the payment has live versions, set it to `Some` with the intersection
of the input outpoints of **every** live version. Include earlier versions
that could still confirm. Compute this from independently verified records.
Both import and raw checks require the candidate to spend at least one
of those outpoints. An empty intersection or no match requires a new
draft with fresh addresses. Exclude only this same conflicting payment
from history for the check, including its own change. Keep the full
retirement record in storage.

On recheck, `Import` computes the txid from the decoded raw transaction or
from the PSBT transaction with each input's `final_script_sig` applied.
That keeps one txid across a PSBT and its extracted transaction, including
mixed payments with finalized legacy or P2SH foreign inputs.
Signature hashes still use the unsigned transaction. If an input matches
`common_inputs`, the transaction's own coins do not retire its addresses.
The reader identifies these coins by matching the txid in each trusted outpoint.
They still count toward the required gap. A receive output without its
reservation returns `ReusedAddress`. Unreserved change returns `Change`.
A coin from any other transaction at the same address still retires it,
even if both transactions share an input.

Before signing, parse the reviewed PSBT again with current records. Before
broadcast, call `Import::check_outputs` on the extracted transaction. Stop
on a refusal and show any new warnings. `check_outputs` checks address use
only. It also works on a decoded raw transaction. Never pass it the unsigned
transaction of a PSBT with a `final_script_sig`, because the txid differs.

### Fee and warnings

Show all `Review` payments, change, fee and warnings before asking for
signatures. The fee in satoshis is exact for a transaction the wallet signs.
A [BIP 341](https://bips.dev/341/#common-signature-message) key-path signature
with `SIGHASH_DEFAULT` commits to every input amount and scriptPubKey and
to all outputs. If a stated prevout is wrong, the wallet signature will
fail against the real one. For a foreign-only packet, show
`UnverifiedFee`. Its fee is based on reported amounts alone.

The fee rate is the fee times 1,000 divided by signed virtual bytes, rounded
down. With wallet inputs only, the size includes one default signature per
input. With any other input, show **Other inputs not checked**
(`OtherInputsNotChecked`) and label the rate as estimated (`EstimatedRate`).
Each `ForeignInput` identifies an input by position. The estimate uses only
the stated prevout scripts. Final scriptSig and witness bytes cannot change it.
The Bitcoin library's `predict_weight` accounts for counts, outputs and
witness framing. The review rounds the total weight up to whole virtual bytes.

| Stated input type | Size assumption | Prediction constant |
| --- | --- | --- |
| P2TR | One 64-byte signature | `P2TR_KEY_DEFAULT_SIGHASH` |
| P2WPKH | 72-byte signature and compressed key | `P2WPKH_MAX` |
| P2SH | Wrapped P2WPKH with a 23-byte scriptSig | `P2SH_P2WPKH` |
| P2WSH | Two 72-byte signatures and a 105-byte 2-of-3 script | `P2WSH_TWO_OF_THREE` |
| P2PKH | 107-byte scriptSig | `P2PKH_COMPRESSED_MAX` |
| Pay-to-anchor | Empty spending data | `ANCHOR` |
| Other | Same estimate as P2PKH | `UNKNOWN` |

The review also flags unexpected transaction settings, extra globals, input
or output extensions, existing key signatures and high fees. The fee
warning compares the fee with the amount paid to recipients. For a
change-only transfer it uses the amount returned to the wallet. The wallet
preserves unknown and proprietary fields without interpreting them.
For a multibyte proprietary subtype, the Bitcoin library stores the first
byte in `subtype` and the remaining bytes at the start of `key`.

## Signing and extraction

Keep the immutable `Reviewed` object through approval. Use `review().owned_inputs`
for the signature order. `with_signatures` checks one 64-byte BIP-340 signature
per wallet input against the reviewed output key and the default sighash over
all previous outputs. It returns a PSBT with `tap_key_sig` for handoff to other
signers. Import verifies existing wallet signatures before review. They
must match the supplied signatures at handoff or finalization.

`finalize` performs the same checks, writes each one-item `final_script_witness`
and removes the wallet input's temporary signing fields. It preserves UTXOs,
extensions and foreign maps. Each foreign input must have
`final_script_sig`, `final_script_witness` or both. An explicitly empty field
counts. The wallet neither interprets these fields nor judges their shape.
A foreign-only packet supports review only.

Extraction retains the Bitcoin library's fee guard and runs the wallet's raw
transaction checks on the actual bytes. Handle both variants of `Extraction`.

- `Ready` gives a `Finalized` when all inputs belong to the wallet. The
  signatures, raw structure and fee guard passed. Before broadcast, check
  current spendability, address use and node relay policy. An imported
  transaction can still contain dust, exceed standard weight or use
  nonstandard outputs. The caller can test acceptance with its node.
- `NeedsMempoolTest` requires the caller to run Bitcoin Core's
  [testmempoolaccept](https://bitcoincore.org/en/doc/30.0.0/rpc/rawtransactions/testmempoolaccept/)
  before broadcast. Use `test_mempool_accept` with a callback that submits the
  exact bytes to a trusted node and returns its `MempoolResult`. Return `None`
  on failure or missing fields. Only an explicit `allowed` result with the
  same witness transaction ID releases a `Finalized`. The callback is the
  caller's responsibility. The crate has no node connection.

Broadcast only the tested bytes for a mixed transaction. Recheck the final
fee rate and current wallet state first. `Finalized::transaction().raw_bytes()`
gives the network bytes. `Finalized::psbt()` gives the finalized packet.
Any error leaves the reviewed packet intact.

## Export

`Export::new` measures the maps before serialization and rejects packets
above the binary cap. It checks the encoded length and decodes the result
to confirm that serialization preserves the remaining maps. All three transports
strip the [BIP 174 global xpub field](https://bips.dev/174/). The reviewed
packet keeps the original maps. Always use `Export` for handoff to another app.
Use `bytes()` for a file, `base64()` for clipboard text or
`qr(fragment_bytes)` for an `ofw_qr::ur::UrEncoder`. Call `next_part()` for
each frame. The encoder uses `ur:psbt` and reports fragment and payload errors.
The shared QR reader also accepts the older `ur:crypto-psbt` type.
Export checks the unsigned transaction and rejects mixed network families
in global extended keys. It has no wallet or expected network. Pass only
packets from `build`, `Outside`, `Import` or the signing and finalization
steps. Use `Outside` for wallet and network checks on new packets. A finalized
wallet packet is for handoff and cannot reenter signing review.

PSBTs expose spending history, key paths and possibly unknown extension data.
Keep raw packets, base64 and QR frames out of logs.
