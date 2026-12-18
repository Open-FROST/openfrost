# FROST PSBT fields, Draft 0.2

This document specifies how a wallet app asks an offline FROST signer for signature shares in a
PSBT, and how the signer answers in the same PSBT. One request and one reply sign every input that
the signer's key owns, like Coldcard with Sparrow. The request travels as an animated UR QR code
or as a `.psbt` file.

A PSBT request is a [Signer Protocol](../protocol.md) `Signing(RequestSign)` in another container.
The signer rebuilds the exact `GroupSignReq` and `DeviceSignReq` from the PSBT and applies the
rules of a request over USB. This spec adds the checks that a PSBT needs on top of them: the
fields, the transaction checks and what the signer shows.

## Status

This document is Draft 0.2. No implementation exists yet, and the wire format can change. Test
vectors come with the first implementation ([section 9](#9-vectors)).
[Decision 29](../decisions.md#29-offline-signers-sign-psbt-style) records why offline signers sign
PSBT style.

The key words MUST, MUST NOT, SHOULD and MAY are used as in RFC 2119. `||` joins byte strings.
Hex strings are lower case. A `u32` is 4 bytes, little-endian.

The fields use the proprietary type `0xFC` of BIP 174 with the identifier `openfrost`, because no
FROST PSBT standard exists. [Section 10](#10-open-questions) lists the path to a standard.

### Signer Protocol v2

The fields need Signer Protocol v2, "Signer Protocol, OpenFROST generations", version number
`0x4f02`. OpenFROST will publish v2 in [protocol.md](../protocol.md). v2 is v1 plus nonce
generations, which close the nonce reuse that the roadmap lists under
[Limitations](../roadmap.md#limitations). A v2 signer opens a new generation of nonce streams, with
new random stream ids, at every start, restore and import. It signs only from the live generation.
It never opens a stream because a wallet asked. A wallet MUST send a PSBT request only to a signer
that announced v2. A v1 signer, such as a Frostsnap device, signs over USB as before.

v2 refuses a request, with a refusal reply and no prompt, in these four cases, checked in this
order:

1. a generation the request names isn't the live one, or a stream it names isn't a live stream;
2. the request passes a bound ([section 4](#bounds));
3. its session id is saved in a live slot, and the request names another stream or its request
   digest differs; or
4. it isn't an exact replay under rule 3, and its first index is below its stream's next unused
   index.

The request digest is `SHA-256("openfrost/request-digest" || session_id || bincode(DeviceSignReq))`,
with `nonces.remaining` set to 0. The session id and the digest are always the ones that the
signer computes from the request ([section 4](#what-the-signer-checks)), never a value that the
request claims. An exact replay, with the same session id and request digest, shows the same
prompt, and after the user confirms, it gets the saved shares and uses no nonce.

## 1. Flow

1. The wallet scans the signer's hello, which carries the live generation's nonces. A wallet that
   skips the hello uses the nonces it holds, and a refusal reply brings the live ones.
2. The wallet builds an unsigned PSBT for a spend from its watch-only descriptor.
3. It chooses the signing parties, at least the key's threshold. For each party it reserves one
   binonce per input that the key signs, from one live stream, at consecutive indexes.
4. It starts a randomized session ([protocol section 7](../protocol.md#7-randomization)) and gets
   one aggregate binonce per signed input.
5. For each party, it writes one request PSBT ([section 4](#4-request)). A request carries the
   semi-secret values of exactly one signer, so each signer gets its own request.
6. The user scans or carries each request to its signer. The signer checks the request, shows the
   transaction and asks the user to confirm. It signs, commits its nonce state, and writes the
   reply ([section 5](#5-reply)).
7. The wallet reads each reply, checks it and every share, and combines the shares into one BIP
   340 signature per input. It writes the signatures into its own PSBT. When every input is
   signed, it finalizes and broadcasts. Otherwise the PSBT goes on to the inputs' other signers.

## 2. Container

A request and a reply are BIP 174 version 0 PSBTs, with the Taproot fields of BIP 371.

- **QR.** Animated QR codes carry the PSBT in one CBOR byte string, as UR type `psbt`. A reader
  MUST also accept the deprecated type `crypto-psbt`, which the Frostsnap app writes. A signer
  writes its reply in the type that it read.
- **Files.** A `.psbt` file holds the binary PSBT, with no Base64. The wallet names a request
  `sign-<id8>-s<share8>.psbt`, where `<id8>` is the first 8 hex digits of the session id and
  `<share8>` the last 8 hex digits of the signer's share index. The signer names its reply
  `sign-<id8>-s<share8>-reply.psbt`. A writer never overwrites a file or a link. It adds a counter
  such as `-2` before the extension when the name is taken, and it syncs the file and its folder
  before it finishes.
- **Size.** A reply is at most 16 KiB larger than its request ([section 5](#5-reply)). So a
  request is at most 48 KiB over QR, which keeps the reply inside the 64 KiB that the UR codec
  takes, and at most 1 MiB in a file. A signer MUST refuse a larger request. A wallet MUST refuse a
  reply that exceeds its request by more than 16 KiB. Both sides MUST bound every count and length
  by the bytes left before they allocate, and MUST refuse trailing bytes, in the PSBT and in every
  field value.

## 3. Fields

### Keys

Each field's key is the BIP 174 proprietary key:

```text
0xfc || 0x09 || "openfrost" || subtype || keydata
```

`subtype` is one byte. `keydata` is empty or a 32-byte share index, as the tables show. A reader
MUST refuse an `openfrost` field with an unknown subtype, a wrong keydata length or a wrong value
length. It MUST refuse a PSBT that repeats a key, as BIP 174 requires.

### Values

- A **share index** is a 32-byte big-endian scalar in `[1, n)`, where `n` is the secp256k1 group
  order. It is `ShareIndex` of `frostsnap_core`. A reader MUST refuse a value outside that range,
  and never reduces it.
- A **signature share** is a 32-byte big-endian scalar in `[0, n)`, never reduced.
- A **point** is 33 bytes, a valid compressed secp256k1 point.
- A **binonce** is two points, `R1 || R2`, 66 bytes.
- A **generation id** and a **stream id** are 16 bytes each.
- A **wallet tag** is `SHA-256("openfrost/psbt-wallet-tag" || access_structure_id)`, 32 bytes.
  The PSBT carries the tag and never the access structure id itself, because the
  [Nostr Coordination Protocol](nostr-coordination.md#secrets) derives a wallet's signing channel
  from that id.
- The **root key** and the **share decryption contribution** are opaque: 33 and 32 bytes, which
  the signer checks only by using them.

### Encodings

Two bincode configurations appear, and a reader MUST consume every byte of a value in either.

- **Field values** that hold a Signer Protocol type use `frostsnap_comms::BINCODE_CONFIG`:
  little-endian, variable-length integers, with a size limit.
- **The session id and the request digest** use bincode's standard configuration, as
  `frostsnap_core` does: variable-length integers, where a value below 251 is one byte, `0xfb`
  starts a `u16`, `0xfc` a `u32` and `0xfd` a `u64`, each little-endian.

The Nostr Coordination Protocol gives the byte layout of `GroupSignReq` and of the transaction
template inside it ([section 7, "Request"](nostr-coordination.md#request)). The template is the
unscoped `TransactionTemplate` built with exactly one master app key, the signing key's. Both the
wallet and the signer build it that way, so an output of another key of the same wallet is
`Foreign` in both.

`DeviceSignReq` encodes its fields in this order:

```text
nonces.stream_id:                16 bytes
nonces.index:                    u32 varint      // the first index
nonces.remaining:                u32 varint      // 0 in the request digest
rootkey:                         33 bytes
coord_share_decryption_contrib:  32 bytes
```

`NonceStreamSegment` encodes `stream_id` (16 bytes), then `nonces` (a varint count, then 66 bytes
per binonce), then `index` (varint). `GenerationNonces` encodes `generation` (16 bytes), then
`segments` (a varint count, then each segment), then `refused` (`0x00`, or `0x01` and a 32-byte
session id).

### Global fields

| Subtype | Name | Keydata | Value | In |
| ------- | ---- | ------- | ----- | -- |
| `0x00` | `VERSION` | none | `0x02` (this draft) `\|\|` Signer Protocol version, 2 bytes, little-endian (`02 4f` for `0x4f02`) | request, reply |
| `0x01` | `SESSION` | none | wallet tag (32) `\|\|` session id (32) `\|\|` party count (1) `\|\|` share index (32) per party, in ascending order | request, reply |
| `0x02` | `SIGNER` | share index | root key (33) `\|\|` share decryption contribution (32) `\|\|` remaining nonces, `u32` | request only |
| `0x03` | `REPLENISH` | share index | `NonceStreamSegment` | reply |
| `0x04` | `REFUSAL` | share index | `GenerationNonces`, with `refused` set | reply |
| `0x05` | `BACKUP_STATE` | share index | state (1): `0x00` not confirmed, `0x01` confirmed `\|\|` signature (64) | reply |

### Input fields

| Subtype | Name | Keydata | Value | In |
| ------- | ---- | ------- | ----- | -- |
| `0x00` | `AGG_NONCE` | none | aggregate binonce (66) | request, reply |
| `0x01` | `NONCE_REF` | share index | generation id (16) `\|\|` stream id (16) `\|\|` index, `u32` | request, reply |
| `0x02` | `PARTIAL_SIG` | share index | signature share (32) | reply |

There are no output fields.

## 4. Request

### Owned inputs and outputs

An input or an output is **owned** when it carries a `PSBT_IN_TAP_BIP32_DERIVATION` or
`PSBT_OUT_TAP_BIP32_DERIVATION` entry with the signing key's master app key at a path of the
Bitcoin task's form ([Nostr Coordination Protocol](nostr-coordination.md#request)), and its script
equals the key-path Taproot script, with no script tree, that
the reader derives itself at that path. Every other input or output is **foreign**. An output with
this key's internal key and another script tree is foreign, and the signer shows it as a payment.

An owned input or output MUST NOT carry a `PSBT_IN_TAP_INTERNAL_KEY` or `PSBT_OUT_TAP_INTERNAL_KEY`
that differs from the derived internal key, or a non-empty leaf-hash list in its derivation entry.
The sign items are the owned inputs, in input order.

### What the wallet writes

- **Its own checks first.** The wallet refuses to write a request when an owned input in its own
  PSBT asks for a sighash other than `SIGHASH_DEFAULT`, or carries a final script or a signature
  under this key. Stripping such a field would make the signer sign something else.
- **Standard fields.** The wallet starts from its own PSBT and keeps only these fields. Every
  other field is stripped. The wallet keeps its full PSBT and later copies only the signatures
  back into it, so stripping loses nothing.

  | Map | Field | Rule |
  | --- | ----- | ---- |
  | global | `PSBT_GLOBAL_UNSIGNED_TX` | required |
  | global | `PSBT_GLOBAL_VERSION` | only with value 0 |
  | input | `PSBT_IN_WITNESS_UTXO` | required on owned inputs |
  | input | `PSBT_IN_NON_WITNESS_UTXO` | only on a foreign input without a witness UTXO |
  | input | `PSBT_IN_SIGHASH_TYPE` | owned inputs only, value `SIGHASH_DEFAULT` |
  | input | `PSBT_IN_TAP_INTERNAL_KEY`, `PSBT_IN_TAP_BIP32_DERIVATION` | any input |
  | input | `PSBT_IN_FINAL_SCRIPTSIG`, `PSBT_IN_FINAL_SCRIPTWITNESS` | foreign inputs only, forwarded |
  | output | `PSBT_OUT_TAP_INTERNAL_KEY`, `PSBT_OUT_TAP_BIP32_DERIVATION` | any output |

  Every input carries its previous output, as a witness UTXO or a non-witness UTXO.
- **`VERSION` and `SESSION`.** Exactly one of each. The parties are the session's signers. The
  session id is `GroupSignReq::session_id`, the SHA-256 of the bincode `GroupSignReq`, which binds
  the parties, every aggregate binonce, the transaction template and the access structure.
- **`AGG_NONCE`.** One on every owned input, and on no other input.
- **`SIGNER`.** Exactly one, for the signer this request goes to. Its keydata names the signer's
  share index, which MUST be one of the parties. Its value holds the `DeviceSignReq` values that
  the signer needs. `remaining` is the number of binonces that the wallet still holds on that
  stream after it reserved this request's binonces. A wallet that held 30 and reserved 3 writes 27.
- **`NONCE_REF`.** On every owned input, exactly one, for this signer. The references name one
  generation and one stream, and their indexes run from the first index up by one, in sign-item
  order. A request carries no reference for another party.

The signer reads `PSBT_IN_FINAL_SCRIPTSIG` and `PSBT_IN_FINAL_SCRIPTWITNESS` on foreign inputs
for nothing, and leaves them unchanged. They are the one class of field that it forwards.

### Bounds

A request passes a bound, which is v2 refusal rule 2, when:

- it has more than 90 sign items;
- its last index, the first index plus the sign items minus 1, is more than 120 above its
  stream's next unused index, 8b's `MAX_NONCE_SKIP`, as design 23 applies it;
- the first index plus the sign items plus 30, the replenish batch, is `2^32 - 1` or more, in
  checked arithmetic.

A transaction that breaks the money rules is malformed, not refused: an amount above
2,100,000,000,000,000 satoshis, a sum of input or output amounts above that, or outputs that total
more than the inputs. The signer checks the amounts with checked arithmetic before any other code
adds them.

### What the signer checks

The signer parses the request once into one object. It draws the prompt from that object and
signs from the same object. It runs these steps in order. A request that fails step 1, 2 or 4
gets an error screen and no reply. A request that fails step 3 gets a refusal reply
([section 5](#5-reply)) and no prompt.

1. **Parse,** while the signer is still locked, as design 23 allows.
   - The PSBT is within the size limit, and every field is in the table above or is an
     `openfrost` request field. The signer refuses, and never ignores, any other field.
   - Every value has its exact length and a valid encoding ([section 3](#values)).
   - `VERSION` names this draft and a Signer Protocol version that the signer speaks.
   - The parties are 1 to 255 share indexes in ascending order with no repeats.
   - Every input carries its previous output. A non-witness UTXO's txid equals the outpoint's
     txid, and its output at the outpoint's index exists. When an input carries both kinds, the
     two outputs are equal.
   - The amounts follow the money rules.
2. **Rebuild.**
   - The signer finds the key whose `KeyId` comes from `SIGNER`'s root key, and in that key the
     access structure whose wallet tag equals `SESSION`'s. It holds a share of it.
   - `SIGNER`'s share index is one of the parties. Of the parties, the signer holds exactly that
     share and no other. A signer that holds two shares of the parties refuses, because the core
     signs with the first share it holds.
   - The signer classifies the inputs and outputs, builds the template with only this key's
     master app key, and rebuilds `GroupSignReq` and `DeviceSignReq` (below). It computes the
     session id and the request digest. The session id equals `SESSION`'s. A mismatch means the
     two sides read the PSBT differently.
3. **The v2 refusal rules,** in their order, with the computed session id and digest. The first
   index is the `NONCE_REF` index on the first owned input.
4. **The content.**
   - The parties number at least the key's threshold, which the signer stores.
   - `GroupSignReq::check` accepts the sign task for the Bitcoin purpose.
   - Every owned input has a witness UTXO with a Taproot script, `PSBT_IN_SIGHASH_TYPE` absent or
     `SIGHASH_DEFAULT`, no final script and no `PSBT_IN_TAP_MERKLE_ROOT`. Every owned output has no
     `PSBT_OUT_TAP_TREE`.
   - `AGG_NONCE` and `NONCE_REF` sit exactly on the owned inputs. The references name one
     generation and one stream, and run up by one from the first index. The core signs from the
     first index on, so the signer checks every later reference itself.
   - No `AGG_NONCE` has the point at infinity in either component, and no two owned inputs carry
     the same `AGG_NONCE`, as 8b checks.

The signer rebuilds the Signer Protocol messages:

```text
GroupSignReq {
    parties:             SESSION's share indexes,
    agg_nonces:          AGG_NONCE of each owned input, in input order,
    sign_task:           WireSignTask::BitcoinTransaction(the template),
    access_structure_id: the id whose wallet tag SESSION names,
}
DeviceSignReq {
    nonces:  CoordNonceStreamState { stream_id, index: the first index, remaining },
    rootkey: SIGNER's root key,
    coord_share_decryption_contrib: SIGNER's contribution,
}
```

### What the signer shows

The signer builds its prompt from the checked object, not from `TransactionTemplate::user_prompt`,
which hides a single change output.

- The wallet's name and the network.
- Every output, in transaction order: its amount, and its full address, or `script` and the script
  in hex when the script has no address. An owned output is marked as change.
- The owned inputs: their number and their total. The foreign inputs: their number and their
  total.
- The amount that leaves this wallet: the owned inputs minus the owned outputs.
- The fee.

### Confirmation

The user's approval is bound to the request digest. It is used once, for that request. When the
signer receives another request or its state changes while the prompt waits, the approval lapses.
When it signs, under the same lock as its commit, the signer checks rules 1, 3 and 4 again against
its current state. An exact replay goes through the same prompt and approval before it releases the
saved shares.

## 5. Reply

The reply is the request PSBT with these changes, and no others:

- The signer removes `SIGNER`.
- **After a signature,** it adds one `PARTIAL_SIG` under its share index on every owned input, and
  one `REPLENISH` with the segment of its `SignatureShare.replenish_nonces`. The segment names the
  session's stream, starts at the first index plus the number of sign items, and holds 30
  binonces.
- **After a v2 refusal,** it adds `REFUSAL` with the live generation's `GenerationNonces`, whose
  `refused` names the computed session id. It holds one segment per live stream, in slot order,
  with at most 180 binonces in all. It adds no `PARTIAL_SIG` and no `REPLENISH`.
- **Every reply** from a signer with an identity key carries `BACKUP_STATE` under its share index.

All new fields use the share index of `SIGNER`. These limits keep a reply within 16 KiB of its
request: 90 `PARTIAL_SIG` take 7,020 bytes, a `REPLENISH` about 2,050 and a `REFUSAL` at most
about 12,100.

A signer MUST commit its nonce state before any reply with a share exists, as v2 requires.

### Backup state

The identity key signs the backup state and the reply's content:

```text
reply_body = 0x00 || share (32) per sign item, in order || REPLENISH value     // after a signature
           | 0x01 || REFUSAL value                                             // after a refusal
message    = SHA-256("openfrost/psbt-reply" || request_digest || state || reply_body)
signature  = BIP 340 signature of message under the identity key
```

The request digest binds the root key, the session and so the wallet, as design 21 requires of a
signed backup state. A signer without an identity key, such as a v2 laptop signer before pairing
exists, leaves out `BACKUP_STATE`. A wallet that pinned a signer's identity key MUST refuse a reply
from that signer without a valid `BACKUP_STATE`.

### What the wallet checks

The wallet checks the whole reply before it changes any state. A reply that fails any check is
refused whole: the wallet applies no share, no nonce and no generation from it.

- The reply equals the request that the wallet sent, map by map, as sets of key-value pairs,
  except for the changes above. The wallet compares against its saved copy of the request, never
  against values in the reply. Map order is not significant. An explicit `PSBT_GLOBAL_VERSION` 0
  is present in the reply exactly when it was in the request.
- It holds exactly one of the two forms: a `PARTIAL_SIG` on every owned input and one
  `REPLENISH`, or one `REFUSAL` and no `PARTIAL_SIG` or `REPLENISH`. Every new field's keydata is
  the request's `SIGNER` share index.
- `REPLENISH` and `REFUSAL` meet the rules above: the stream, the start index, the counts, valid
  points, distinct live streams, checked end indexes, and `refused` equal to the session id.
- `BACKUP_STATE` verifies, when the wallet pinned an identity key.
- Each share verifies ([below](#combining)). A share that fails makes the reply fail.

A `REFUSAL` or a `REPLENISH` then updates the wallet's view of the signer's nonces by the v2 wallet
rules. A refused session is over, and a new attempt gets a new session id.

### Combining

The wallet signs each sign item in its own randomized session, as `frostsnap_core`'s coordinator
does, with a fresh randomization for each item. It verifies each share against the binonce that it
reserved for that signer and that input, and against the signer's verification share, tweaked for
that input's key-path output key with even Y. `schnorr_fun` 0.13.0's combiner adds the
randomization exactly once, with the nonce parity adjustment, so the wallet MUST NOT add the
scalar again. The wallet checks the combined BIP 340 signature against the input's output key and
writes it into `PSBT_IN_TAP_KEY_SIG` of its own PSBT. It never combines shares from two sessions.

## 6. Exposure

`SIGNER` carries the key's root key and the coordinator's share decryption contribution.
`frostsnap_core` calls the root key semi-secret.

- **What a copy of a request reveals.** The root key shows every address of the wallet, so a copy
  costs the wallet's privacy. The contribution has no session value in it and stays the same for
  every request. A signer keeps its share encrypted at rest under a key that also needs the
  contribution. So a stolen signer alone can't sign or show its backup, but a stolen signer and a
  copy of any one request together pass that barrier. A phone signer still needs its own unlock
  factors (design 21).
- **QR codes are copies too.** A camera can record a QR code, and an app can log what it scans.
  The wallet and the signer MUST NOT log a request or a reply, MUST NOT put one in the clipboard,
  a backup, an export or a store of ordinary PSBTs, and SHOULD wipe their copies from memory after
  the exchange.
- **Files.** The wallet writes `SIGNER` only into a request for that signer. It never writes the
  field into a PSBT that it exports for any other use. The signer removes `SIGNER` from its reply.
  Both sides SHOULD offer to delete the request and reply files when the exchange finishes.

[Section 10](#10-open-questions) proposes sealing `SIGNER` to the signer.

## 7. Security

- **Randomization.** The randomization scalar MUST NOT appear in any PSBT. With the scalar and the
  final signature, anyone could recover the nonce that the signers chose, which reopens the leak
  that [protocol section 7](../protocol.md#7-randomization) closes. The randomization hides that
  nonce only from someone who sees the final signature alone. The replies of a session hold every
  share, and with the final signature they give the randomization's effect. So the wallet treats a
  session's replies as private, as section 6 requires. They never reveal an honest signer's secret
  nonces.
- **Nonces.** A signer signs each index once. The v2 refusal rules and the commit before the reply
  make a lost, repeated or forged request cost at most one refused session, never a reused nonce.
- **What the user approves.** The signer shows only what it derived from the standard fields, and
  the computed session id binds that template. A wallet can't show the user one transaction and
  get a signature for another. The prompt shows the owned inputs' total, so a wallet can't hide
  an owned input's value inside a mixed transaction's change.
- **An owned input without its derivation.** The signer can only recognize an input by its
  derivation entry. A wallet that leaves the entry out makes an owned input look foreign, and the
  signer doesn't sign it in that session. A signer that knows its used addresses SHOULD flag a
  foreign input that pays one of them.
- **Strict fields.** A field that the signer doesn't understand could change what a later tool does
  with the PSBT. The signer refuses such a PSBT rather than sign something that it can't show.
- **Untrusted wallet.** The signer trusts no value in the PSBT that it doesn't check. A wrong root
  key or contribution makes the share fail to decrypt, and the signer refuses.
- **Forged replies.** Only `BACKUP_STATE` authenticates a reply. Without it, someone who can
  replace a reply can make the wallet drop a signer's streams or take wrong nonces. That costs
  refused or failed sessions, never a reused nonce or a signature on another transaction, because
  the signer chooses its own nonces and checks every request.

## 8. Compatibility

- **Other PSBT tools.** BIP 174 lets tools that don't know a proprietary field ignore it. The wallet
  removes every `openfrost` field before it finalizes or exports a PSBT, so other tools see only
  standard fields.
- **Frostsnap devices.** They speak Signer Protocol v1 over USB and don't read PSBTs. The OpenFROST
  Wallet signs with them over USB.
- **The Frostsnap app.** It reads and writes PSBTs with the standard Taproot fields
  ([adoption, section 3](../design/adoption.md#3-psbt)), but not these fields. It can finalize a
  PSBT from these exchanges once every input holds its signature. A PSBT with unsigned foreign
  inputs goes to those inputs' signers first.

## 9. Vectors

`vectors/frost-psbt.json` will hold, from the first implementation:

- a request and its reply for a 2-of-3 key with one owned input, and with three owned inputs and a
  foreign input, `remaining` 27 in the second;
- an input whose bound nonce is negated, to test the combiner's parity adjustment;
- a refusal reply for each v2 refusal rule, and a request that breaks a content check and a v2
  rule at once, which gets the refusal;
- an exact replay and its saved reply;
- requests that a signer refuses: an unknown field, a missing or extra `NONCE_REF`, a gap in the
  indexes, a last index 121 above the next unused one, an end index past `2^32 - 2`, two streams, a session id mismatch, a
  claimed session id that matches a saved one while the transaction differs, a script-path input,
  a finalized owned input, a non-witness UTXO with the wrong txid, an amount above the money
  limit, too few parties, a repeated `AGG_NONCE` and a second `SIGNER`;
- the session id and the request digest for each request, with their preimages, and an index that
  crosses the varint boundary at 251;
- a `BACKUP_STATE` for each reply form.

## 10. Open questions

- **Sealing.** `SIGNER` could be encrypted to the signer's identity key, so a request reveals
  nothing. The offline envelope would need the same change.
- **`SIGHASH_ALL`.** Design 21 allows it, but `frostsnap_core` signs only `SIGHASH_DEFAULT`. This
  draft allows only `SIGHASH_DEFAULT` until the core supports both.
- **The identity key's algorithm.** The pairing profile in design 21 fixes it. This draft assumes
  BIP 340, and `BACKUP_STATE` follows the profile if it differs.
- **A standard.** The fields could follow BIP 373's MuSig2 pattern, with standard key types for
  threshold info, public nonces, the session and partial signatures. BIP 445 hashes the nonce
  coefficient differently from `schnorr_fun`, so a standard would need BIP 445 signing or a variant
  tag ([adoption, section 2](../design/adoption.md#2-bip-445-and-chilldkg)).
- **PSBT version 2.** BIP 370 could replace version 0 if wallets move to it.
- **Script paths.** The fields cover key-path spends only. A leaf hash in the keys would extend
  them, as BIP 373 does.
- **Several keys.** One transaction that spends from two FROST keys needs one session per key. The
  fields allow one.
