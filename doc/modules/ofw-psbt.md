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
recipient scripts, the optional change child and the chosen lock time.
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
single-branch descriptor. The builder preserves hardened origin steps, appends
the actual public suffix and child, and compares the resulting Taproot program
with [`DerivationState::script_at`](ofw-wallet.md). The wallet's derivation cap
applies. A master extended key can supply its own fingerprint. For other
extended keys and fixed keys without an origin the builder omits the
derivation entry on both inputs and change. Fixed keys support external
index zero only.

## Import and review

Build an `Import` with a complete snapshot of unspent coins, including frozen
ones. Supply the expected lock time and, when known, the expected change child.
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
extended key needs one path step per level of depth. A PSBT has no
general network tag. Scripts alone cannot identify a network. Only the caller
can bind a packet to the correct wallet and chain.

The unsigned transaction and the transaction with placeholders for the wallet's
signatures both go through `ofw_wallet::verify_raw_tx` before signing. Every input
needs a witness UTXO or a previous transaction that passes the wallet checks
and matches the outpoint. When both appear they must agree. The reader checks
the money supply bounds on both totals and rejects a negative fee.

A known outpoint identifies a wallet input even if the sender removes its
origin. A finalized wallet input is always an error. Each wallet input needs
the exact amount, derived script and internal key. Any supplied origin must
match the full derivation path and fingerprint. The reader
refuses script-path data, including all four BIP 174 hash preimage maps.
The wallet signs only by key path and has no use for hashlock data.
Only the default sighash is allowed. A wallet
fingerprint on an unknown outpoint also fails. The reader treats a fingerprint
as a claim that requires proof. Other inputs stay visible as foreign.

Only one verified internal output may count as change. Its key, script, child
and any supplied origin must agree. An expected child requires the matching
change output and lets the wallet check it even without an origin.
Without a pinned child the reader checks the child claimed in the packet.
Every other output stays visible as a payment, including unmarked outputs
and verified receive addresses. An output with a wallet key and an alternate
Taproot tree stays visible as a payment. The reader checks its commitment
and wallet derivation claims. It cannot satisfy a pinned change request.

Show all `Review` payments, change, fee and warnings before asking for
signatures. The fee in satoshis is exact for a transaction the wallet signs.
A [BIP 341](https://bips.dev/341/#common-signature-message) key-path signature
with `SIGHASH_DEFAULT` commits to every input amount and scriptPubKey and
to all outputs. If a stated prevout is wrong, the wallet signature will
fail against the real one. A foreign-only packet has no such assurance.

The fee rate is the fee times 1,000 divided by signed virtual bytes, rounded
down. With wallet inputs only, the size includes one default signature per
input. With any other input, show **Other inputs not checked**
(`OtherInputsNotChecked`) and label the rate as estimated (`EstimatedRate`).
Each `ForeignInput` identifies an input by position. The estimate uses only
the stated prevout scripts. Final scriptSig and witness bytes cannot change it.
The Bitcoin library's `predict_weight` accounts for counts, outputs and
witness framing. It rounds the total weight up to whole virtual bytes.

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

- `Ready` gives a `Finalized` immediately when the wallet owns all inputs.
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
packets from `build`, `Import` or the signing and finalization steps.
Use `Import` for wallet and network checks on outside packets. A finalized
wallet packet is for handoff and cannot reenter signing review.

PSBTs expose spending history, key paths and possibly unknown extension data.
Keep raw packets, base64 and QR frames out of logs.
