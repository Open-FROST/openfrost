# FROST PSBT fields, Draft 0.6

This document specifies how a wallet app asks an offline FROST signer for signature shares in a
PSBT, and how the signer answers in the same PSBT. One request and one reply sign every input that
the signer's key owns, like Coldcard with Sparrow. The request travels as an animated UR QR code
or as a `.psbt` file.

A PSBT request is a [Signer Protocol](../protocol.md) `Signing(RequestSign)` in another container.
The signer rebuilds the exact `GroupSignReq` and `DeviceSignReq` from the PSBT and applies the
rules of a request over USB. This spec adds the checks that a PSBT needs on top of them: the
fields, the transaction checks and what the signer shows.

## Status

This document is Draft 0.6. No implementation exists yet, and the wire format can change. The
test vectors ([section 9](#9-vectors)) come before any signing code, as design 21 requires.
[Decision 29](../decisions.md#29-offline-signers-sign-psbt-style) records why offline signers sign
PSBT style.

The key words MUST, MUST NOT, SHOULD and MAY are used as in RFC 2119. `||` joins byte strings.
Hex strings are lower case. A `u32` is 4 bytes, little-endian.

The fields use the proprietary type `0xFC` of BIP 174 with the identifier `openfrost`, because no
FROST PSBT standard exists. [Section 10](#10-open-questions) lists the path to a standard.

### Signer Protocol v2

The fields need Signer Protocol v2, "Signer Protocol, OpenFROST generations", version number
`0x4f02`. OpenFROST will publish v2 in [protocol.md](../protocol.md). Until then, design 23
(`openfrost-studio/design/23-nonce-stream-generations.md`) is the normative text for its signer
and wallet rules. v2 is v1 plus nonce generations, which close the nonce reuse that the roadmap
lists under [Limitations](../roadmap.md#limitations). A v2 signer opens a new generation of nonce
streams, with new random stream ids, at every start, restore and import. It signs only from the
live generation. It never opens a stream because a wallet asked. A wallet MUST send a PSBT request
only to a signer that announced v2. A v1 signer, such as a Frostsnap device, signs over USB as
before.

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

1. The wallet scans the signer's hello, which carries the live generation's nonces: four streams
   of 30. A wallet that skips the hello uses the nonces it holds, and a refusal reply brings the
   live ones. Design 23 limits which hellos count: one scanned live as a QR code always counts,
   one read from a file only when the wallet holds no generation for that signer. A wallet that
   exchanges only files gets a new generation through a sync in the offline envelope, after it
   settles that signer's pending sessions.
2. The wallet builds an unsigned PSBT for a spend from its watch-only descriptor. When one signer
   must sign 31 to 90 inputs, the wallet first settles every session pending on that signer and
   syncs a wide window of that size on one stream, through the offline envelope. The wallet
   refuses to build a spend that needs more than 90 inputs from one signer, and says so.
3. It chooses the access structure, then the parties: distinct share indexes, at least that
   structure's threshold, with one device for each. Before it reserves anything, it checks that
   every party can take part. A party needs enough nonces on one stream, or a v2 wide window, and
   its whole request must fit its transport: over USB, the complete frame and the device request
   inside it each decode within `frostsnap_comms`'s 32 KiB limit; for a PSBT signer, the whole
   request PSBT fits the limit of [section 2](#2-container). When a party can't, the wallet picks
   other parties or declines the spend. For each party it then reserves one binonce per input that
   the key signs, from one live stream, at consecutive indexes. A stream holds one pending session
   at a time. The wallet saves the reservation before the request leaves, and frees the stream
   when the session settles or is abandoned.
4. It starts a randomized session ([protocol section 7](../protocol.md#7-randomization)) and gets
   one aggregate binonce per signed input.
5. For each party that is a v2 PSBT signer, it writes one request PSBT
   ([section 4](#4-request)). A request carries the semi-secret values of exactly one signer, so
   each signer gets its own request. A party that signs over USB, such as a Frostsnap device, gets
   the same `GroupSignReq` in a USB request instead, and its share joins the same session.
6. The user scans or carries each request to its signer. The signer checks the request, shows the
   transaction and asks the user to confirm. It signs, commits its nonce state, and writes the
   reply ([section 5](#5-reply)). A phone signer first meets design 21's conditions for signing:
   its keygen has passed the reply-ready mark, and the first receive address is confirmed.
7. The wallet reads each reply, checks it and every share, and combines the shares into one BIP
   340 signature per input ([Combining](#combining)). It writes the signatures into its own PSBT.
   When every input is signed, it finalizes and broadcasts. Otherwise the PSBT goes on to the
   inputs' other signers.

In a Nostr round, the order of the [Nostr Coordination Protocol](nostr-coordination.md#request)
applies instead: each coordinator checks its own parties, reserves and offers; the request author
selects the parties; and each coordinator checks the complete request for its parties before it
sends anything to them.

The wallet follows design 23's wallet rules throughout: pending sessions, replies that count, new
generations and stale replies. A request is pending per signer and session id. When the wallet
sends a request again, it sends the saved bytes unchanged, and the request keeps its place in the
order of requests to that signer.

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
- **Size.** A reply is at most 16 KiB larger than its request ([section 5](#5-reply)). A request
  that arrives by QR is at most 48 KiB, which keeps the reply inside the 64 KiB that the UR codec
  takes. A request in a file is at most 1 MiB. A signer MUST refuse a request over the limit of
  the transport that it came by. A wallet MUST refuse a reply that exceeds its request by more than
  16 KiB. Both sides MUST bound every count and length by the bytes left before they allocate, and
  MUST refuse trailing bytes, in the PSBT and in every field value.

## 3. Fields

### Keys

Each field's key is the BIP 174 proprietary key:

```text
0xfc || 0x09 || "openfrost" || subtype || keydata
```

`subtype` is one byte. `keydata` is empty or a 32-byte share index, as the tables show. A reader
MUST refuse an `openfrost` field with an unknown subtype, a wrong keydata length or a wrong value
length. It MUST refuse a PSBT that repeats a key, as BIP 174 requires. Two fields with one subtype
and different keydata are different keys, so the count rules in section 4 still apply.

### Values

- A **share index** is a 32-byte big-endian scalar in `[1, n)`, where `n` is the secp256k1 group
  order. It is `ShareIndex` of `frostsnap_core`. A reader MUST refuse a value outside that range,
  and never reduces it.
- A **signature share** is a 32-byte big-endian scalar in `[0, n)`, never reduced.
- A **point** is a compressed SEC1 secp256k1 point, 33 bytes: `0x02` for an even Y or `0x03` for
  an odd Y, then the 32-byte big-endian x-coordinate, below the field size and on the curve. The
  point at infinity has no encoding here, so 33 zero bytes are invalid.
- A **binonce** is two points, `R1 || R2`, 66 bytes. `frostsnap_core`'s aggregate nonce type can
  hold the point at infinity, but this spec refuses it in `AGG_NONCE`, as OpenFROST's signer
  does.
- The **root key** is a point. The **share decryption contribution** is 32 opaque bytes, which the
  signer checks by decrypting its share ([section 4](#what-the-signer-checks)).
- A **generation id** and a **stream id** are 16 bytes each.
- A **wallet tag** is `SHA-256("openfrost/psbt-wallet-tag" || access_structure_id)`, 32 bytes.
  The PSBT carries the tag and never the access structure id itself, because the
  [Nostr Coordination Protocol](nostr-coordination.md#secrets) derives a wallet's signing channel
  from that id.

### Encodings

Two bincode configurations appear. Both use variable-length integers: a value below 251 is one
byte; a larger value is `0xfb` and a `u16`, `0xfc` and a `u32`, or `0xfd` and a `u64`, each
little-endian. The writer picks the shortest form by the value, whatever the field's type. A reader
MUST refuse a longer form, and MUST consume every byte of a value. bincode's own decoder accepts
longer forms and stops before trailing bytes, so a reader re-encodes each decoded value and
compares the bytes.

- **Field values** that hold a Signer Protocol type use `frostsnap_comms::BINCODE_CONFIG`, with
  its decode limit of 32,768 bytes.
- **The session id and the request digest** use bincode's standard configuration, as
  `frostsnap_core` does.

The Nostr Coordination Protocol gives the byte layout of the transaction template
([section 7, "Request"](nostr-coordination.md#request)) and of `GroupSignReq`: `parties`,
`agg_nonces`, `sign_task` and `access_structure_id`, in that order
([section 7, "Blinding"](nostr-coordination.md#blinding), step 4). The template is the unscoped
`TransactionTemplate` built with exactly one master app key, the signing key's, by the rules of
[section 4](#owned-inputs-and-outputs). Both the wallet and the signer build it that way, so an
output of another key of the same wallet is `Foreign` in both. A Nostr coordinator whose signers
include a PSBT signer MUST build that single-key template before it hashes the request. A
coordinator that receives a Nostr request and has a PSBT signer among its signers rebuilds
`WireSignTask::BitcoinTransaction(template)` from the PSBT that it would send, and compares its
encoding, variant byte included, with the request's encoded `sign_task`. When they differ, it
declines the round before it offers nonces. It builds the aggregate nonces by the shared
procedure in [section 7, "Blinding"](nostr-coordination.md#blinding).

`SIGNER`'s value is not a `DeviceSignReq`. It holds three fields, 69 bytes in all (section 3).
The signer takes the stream id and the first index from the `NONCE_REF` fields. To compute the
request digest, it builds `DeviceSignReq` from these values, and bincode encodes its fields in
this order:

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
| `0x00` | `VERSION` | none | `0x06` (this draft) `\|\|` Signer Protocol version, 2 bytes, little-endian (`02 4f` for `0x4f02`) | request, reply |
| `0x01` | `SESSION` | none | wallet tag (32) `\|\|` session id (32) `\|\|` party count (1) `\|\|` share index (32) per party, in ascending order | request, reply |
| `0x02` | `SIGNER` | share index | root key (33) `\|\|` share decryption contribution (32) `\|\|` remaining nonces, `u32`; 69 bytes | request only |
| `0x03` | `REPLENISH` | share index | `NonceStreamSegment` | reply |
| `0x04` | `REFUSAL` | share index | `GenerationNonces`, with `refused` set | reply |
| `0x05` | `BACKUP_STATE` | share index | state (1) `\|\|` signature (64) | reply |

### Input fields

| Subtype | Name | Keydata | Value | In |
| ------- | ---- | ------- | ----- | -- |
| `0x00` | `AGG_NONCE` | none | aggregate binonce (66) | request, reply |
| `0x01` | `NONCE_REF` | share index | generation id (16) `\|\|` stream id (16) `\|\|` index, `u32` | request, reply |
| `0x02` | `PARTIAL_SIG` | share index | signature share (32) | reply |

There are no output fields.

### Standard fields

A request holds only these standard fields. The signer refuses every other one, including
`PSBT_GLOBAL_VERSION`, any final script, `PSBT_IN_TAP_MERKLE_ROOT` and `PSBT_OUT_TAP_TREE`. No
field is forwarded unread: every field is either understood or refused.

| Map | Field | Rule |
| --- | ----- | ---- |
| global | `PSBT_GLOBAL_UNSIGNED_TX` | required |
| input | `PSBT_IN_WITNESS_UTXO` | required on owned inputs |
| input | `PSBT_IN_NON_WITNESS_UTXO` | allowed; the wallet SHOULD leave it out when the input has a witness UTXO |
| input | `PSBT_IN_SIGHASH_TYPE` | allowed only with the value `SIGHASH_DEFAULT`, 4 zero bytes |
| input | `PSBT_IN_TAP_INTERNAL_KEY`, `PSBT_IN_TAP_BIP32_DERIVATION` | allowed |
| output | `PSBT_OUT_TAP_INTERNAL_KEY`, `PSBT_OUT_TAP_BIP32_DERIVATION` | allowed |

Every input carries its previous output, as a witness UTXO, a non-witness UTXO or both. A
non-witness UTXO's txid equals the outpoint's txid, and its output at the outpoint's index exists.
When an input carries both, the two outputs are equal.

## 4. Request

### Owned inputs and outputs

The **app key** is the signing key's Bitcoin app key, `MasterAppkey::derive_appkey(Bitcoin)`, and
its **fingerprint** is that key's BIP 32 fingerprint, as `TransactionTemplate::from_psbt`
computes it. An input or output **claims** this key when it has a `TAP_INTERNAL_KEY`, and a
`TAP_BIP32_DERIVATION` entry keyed by that internal key carries the app key's fingerprint. Every
other input or output is **foreign**.

A claim names a path, which MUST be exactly four unhardened child numbers: account kind 0,
account index 0, keychain 0 (receive) or 1 (change), and an address index below 65,536, the
OpenFROST Wallet's limit per keychain. For example `0/0/1/7` is change address 7. The path MUST
also lie in the descriptor that the signer registered for this key: its keychains and its index
range. The OpenFROST Wallet registers both keychains over indexes 0 to 65,535.

A claim is **owned** when the untweaked x-only key that the reader derives at that path equals
the `TAP_INTERNAL_KEY`, and the key-path Taproot script of that key, with no script tree, equals
the input's previous output script or the output's script. The entry's leaf-hash list MUST be
empty. A request with a claim that breaks any of these rules is refused: a claim that the key
doesn't produce is a PSBT that the signer doesn't understand. This is stricter than design 21,
which shows such an output as an external payment. The OpenFROST Wallet never writes one.

The sign items are the owned inputs, in input order. These rules give the same template as
`from_psbt` with the one master app key, on every request that they accept. An implementation
MUST NOT use `from_psbt` to classify, because this spec refuses what `from_psbt` lets through:

| Case | `from_psbt` | This spec |
| ---- | ----------- | --------- |
| A final script witness on an input | the input is foreign | refused |
| A final scriptSig on an input | not checked | refused |
| A hardened input path | the whole PSBT is refused | refused |
| An input path with the wrong length, account kind or keychain | the input is foreign | refused |
| An output path that is hardened or has the wrong length, account kind or keychain | the output is foreign | refused |
| An input account index other than 0 | accepted | refused |
| An output account index other than 0 | accepted, then refused by `GroupSignReq::check` | refused |
| An address index from 65,536 to 2^31 - 1 | accepted | refused |
| A `TAP_INTERNAL_KEY` that isn't the derived key | not checked | refused |
| A leaf hash | not checked | refused |

### What the wallet writes

- **Its own checks first.** The wallet refuses to write a request when an owned input in its own
  PSBT asks for a sighash other than `SIGHASH_DEFAULT`, or carries a final script or a signature
  under this key. Stripping such a field would make the signer sign something else. From a
  foreign input it strips a sighash type other than `SIGHASH_DEFAULT`, because this signer doesn't
  sign that input and the field would make the request fail.
- **Standard fields.** The wallet starts from its own PSBT and keeps only the fields of the table
  in [section 3](#standard-fields). It strips every other field. The wallet keeps its full PSBT and
  later copies only the signatures back into it, so stripping loses nothing.
- **`VERSION` and `SESSION`.** Exactly one of each. The parties are the session's signers. The
  session id is `GroupSignReq::session_id`, the SHA-256 of the bincode `GroupSignReq`, which binds
  the parties, every aggregate binonce, the transaction template and the access structure.
- **`SIGNER`.** Exactly one, for the signer this request goes to. Its keydata names the signer's
  share index, which MUST be one of the parties. Its value holds the root key, the contribution
  and `remaining`, the number of binonces that the wallet still holds on that stream after it
  reserved this request's binonces. A wallet that held 30 and reserved 3 writes 27.
- **`AGG_NONCE` and `NONCE_REF`.** One of each on every owned input, and on no other input. Every
  `NONCE_REF` uses `SIGNER`'s share index as keydata. The references name one generation and one
  stream, and the `k`th owned input, counting from 0, holds the first index plus `k`.

### Bounds

A request passes a bound, which is v2 refusal rule 2, when:

- it has more than 90 sign items;
- its last index, the first index plus the sign items minus 1, is more than `MAX_NONCE_SKIP`,
  120, above its stream's next unused index. OpenFROST's signer takes 120 as its skip bound, and
  design 23, "Inputs", applies the bound to the last index;
- the first index plus the sign items plus 30, the replenish batch, is `2^32 - 1` or more.

The signer computes every index in 64-bit arithmetic, so no sum wraps.

A transaction that breaks a transaction rule is malformed and fails step 1 below, with no reply:

- it has no input or no output;
- two inputs spend the same outpoint, or an input spends the null outpoint;
- an amount is above 2,100,000,000,000,000 satoshis, the input or output amounts sum to more than
  that, or the outputs total more than the inputs.

The signer checks the amounts with checked arithmetic before any other code adds them.

### What the signer checks

The signer parses the request once into one object. It draws the prompt from that object and
signs from the same object. It runs these steps in order and stops at the first failure:

- A request that fails step 1 or 2 gets an error screen and no reply, even when it also names an
  old generation. The wallet then recovers as [section 1](#1-flow), step 1, says.
- A request that fails step 3 gets a refusal reply ([section 5](#5-reply)) and no prompt. Step 4
  doesn't run.
- A request that fails step 4 gets an error screen and no reply.

1. **Parse,** while the signer is still locked, as design 23 allows.
   - The PSBT is within its transport's size limit. Every field is a standard field of the table
     in [section 3](#standard-fields) under that table's rules, or an `openfrost` request field.
     The rule for owned inputs waits for step 2, which knows which inputs are owned.
   - Every value has its exact length and a valid encoding ([section 3](#values)).
   - There is exactly one `VERSION`, one `SESSION` and one `SIGNER`. `VERSION` names this draft
     and a Signer Protocol version that speaks generations, `0x4f02`.
   - The parties are 1 to 255 share indexes in ascending order with no repeats.
   - At least one input carries a `NONCE_REF`. Every `NONCE_REF` has `SIGNER`'s share index as
     keydata, and an input has an `AGG_NONCE` exactly when it has a `NONCE_REF`. The references
     name one generation and one stream, and run up by one in input order from the first. No two
     inputs carry the same `AGG_NONCE`.
   - Every input's previous output follows the rules of [section 3](#standard-fields), and the
     transaction follows the transaction rules ([Bounds](#bounds)).
2. **Rebuild,** after the user opens a keyslot.
   - The signer finds the key whose `KeyId` comes from `SIGNER`'s root key, with the Bitcoin
     purpose, and in that key the access structure whose wallet tag equals `SESSION`'s. The signer
     holds a share of it, and holds it as current: no share refresh (design 26) has replaced it.
   - `SIGNER`'s share index is one of the parties. Of the parties, the signer holds exactly that
     share and no other. A signer that holds two shares of the parties refuses, because the core
     signs with the first share it holds.
   - The signer classifies every input and output ([above](#owned-inputs-and-outputs)). The owned
     inputs are exactly the inputs with a `NONCE_REF`, and each carries a witness UTXO.
   - The transaction's lowest possible weight is at most 4,000,000 weight units, BIP 141's block
     limit. That weight is the unsigned transaction's weight, plus 2 for the witness marker and
     flag, plus 66 for each owned input (a key-path witness) and 1 for each other input.
   - It builds the template with only this key's master app key, and rebuilds `GroupSignReq` and
     `DeviceSignReq` (below). It computes the session id and the request digest. The session id
     equals `SESSION`'s. A mismatch means the two sides read the PSBT differently.
3. **The v2 refusal rules,** in their order, with the computed session id and digest. The first
   index is the `NONCE_REF` index on the first owned input.
4. **The content.**
   - The parties number at least the threshold of that access structure.
   - `GroupSignReq::check` accepts the sign task for the Bitcoin purpose.
   - The contribution decrypts the signer's share. The signer wipes the decrypted share at once.
     Design 23's rule 3 refuses a replay whose contribution differs, so this check comes after the
     refusal rules.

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
which hides the change output when the transaction also pays a foreign output. Amounts show in
bitcoin with all eight decimals and the unit.

- The wallet's name, the app key's fingerprint, the threshold of the access structure that
  `SESSION` names and the number of parties, and the network.
- Every output, in transaction order: its amount, and its full address, or `script` and the script
  in hex when the script has no address. An owned output shows as this wallet's, with its keychain
  and address index, such as "change 7" or "receive 12".
- The total that goes to the other outputs, labeled as outputs that this signer can't confirm as
  this wallet's. Some of them may still be the wallet's.
- The inputs that this request signs: their number and their total.
- The other inputs, when there are any: their number and their total, with a notice that this
  signer doesn't sign them and that some of them may still be this wallet's.
- The fee. The fee rate too, when every input is an owned Taproot key-path spend, because only
  then does the signer know the signed transaction's size. Otherwise the prompt says that the fee
  rate is unknown.
- The signer-set code of the access structure: the first 16 hex digits of its id, as the
  signer's own settings show it.
- The transaction version, when it isn't 2. The lock time, only when it is enforced: it isn't 0,
  and at least one input's sequence is below `0xffffffff`. Each input's relative lock time, only
  when it is enforced: the version is 2 or more, and the sequence's disable flag (bit 31) is
  clear (BIP 68). Whether an input signals replacement explicitly in its sequence (BIP 125).

The prompt never shows a net amount for the wallet. The signer can't tell whether a foreign input
or output is the wallet's, so a net amount could be wrong.

A signer SHOULD keep, for the transactions it signed recently, the unsigned txid and the
outpoints it signed. When a request that isn't an exact replay signs other outpoints of a
transaction it has signed before, the signer SHOULD say so in the prompt, because a wallet can
split one spend into two requests that each look smaller.

### Confirmation

The user's approval is bound to the request digest. It is used once, for that request. When the
signer receives another request or its state changes while the prompt waits, the approval lapses.
When it signs, under the same lock as its commit, the signer runs steps 2 to 4 again against its
current state. A step 3 failure at that point gets a refusal reply. A step 2 or step 4 failure
gets an error screen and no reply. Either way, the signer signs nothing. An exact replay goes
through the same prompt and approval before it releases the saved shares.

## 5. Reply

The signer builds the reply from the request PSBT with these changes, and no others. Removing
`SIGNER` goes beyond what BIP 174's signer role does, so the reply is an OpenFROST transformation
of the request, not the work of a generic PSBT signer or combiner. No tool merges a request and its
reply.

- The signer removes `SIGNER`.
- **After a signature,** it adds one `PARTIAL_SIG` under its share index on every owned input, and
  one `REPLENISH` with the segment of its `SignatureShare.replenish_nonces`. The segment names the
  session's stream and starts at the first index plus the number of sign items.
- **After a v2 refusal,** it adds `REFUSAL` with the live generation's `GenerationNonces`, whose
  `refused` names the computed session id. It holds exactly four segments, one per live stream,
  in slot order, with four distinct stream ids. Each segment starts at its stream's next unused
  index. It adds no `PARTIAL_SIG` and no `REPLENISH`.
- **After an exact replay,** it adds the saved shares and their `REPLENISH` segment to the request
  that it received, as after a signature.
- **Every reply** from a signer with an identity key carries `BACKUP_STATE` under its share index,
  made fresh for that reply.

A `REPLENISH` segment holds exactly 30 binonces: the signing bound leaves room for them. A
`REFUSAL` segment holds 30 binonces, or none when its start plus 30 would reach `2^32 - 1`, as
design 23 says for a stream too close to the end. Every segment that holds binonces has an index
plus count below `2^32 - 1`. Every binonce is two valid points. All new fields use the share
index of `SIGNER`.

These limits keep a reply within 16 KiB of its request: 90 `PARTIAL_SIG` take 7,020 bytes, a
`REPLENISH` about 2,050, a `REFUSAL` about 8,100 and a `BACKUP_STATE` 111, while `SIGNER` frees
115.

A signer MUST commit its nonce state before any reply with a share exists, as v2 requires.

### Backup state

The state byte is `0x00` for "backup not confirmed", `0x01` for "backup confirmed" or `0x02` for
a signer that keeps no backup state. A reader refuses any other value. A phone signer reports
"confirmed" only under design 21's rules for its last reply, which wait for the key-deletion sweep.
The identity key signs the state, the request and the reply's content:

```text
request_hash = SHA-256(the request PSBT's bytes)
reply_body   = 0x00 || share (32) per sign item, in order || REPLENISH value     // after a signature
             | 0x01 || REFUSAL value                                             // after a refusal
message      = SHA-256("openfrost/psbt-reply" || request_hash || request_digest || state || reply_body)
signature    = BIP 340 signature of the 32-byte message
```

The signature uses the identity key as BIP 340 does: the x-only form of its point, with the secret
negated when the point has an odd Y. The request hash covers every byte of the request, including
the `NONCE_REF` generation ids that the digest leaves out. The request digest binds the root key,
the session and so the wallet, as design 21 requires of a signed backup state. The signer hashes
the bytes that it received. The wallet hashes its saved copy of the bytes that it sent. QR codes
and files carry the bytes unchanged, so the two hashes match.

A signer without an identity key leaves out `BACKUP_STATE`. A wallet that pinned a signer's
identity key at pairing MUST refuse a reply from that signer without a valid `BACKUP_STATE`. The
wallet takes a backup state only when it verifies under a pinned identity key, and only from a
reply that counts under design 23's rules. A reply that doesn't count leaves the signer's state
as it was.

The wallet keeps, for each signer, the last state that it took: unreported, not confirmed,
confirmed, or not tracked (`0x02`). The wallet shows a backup warning while any signer of the
wallet is in any state but confirmed, as design 21 requires. For a signer that is not tracked, the
warning says "this signer keeps no backup state". When a signer goes from confirmed to any other
state, the wallet shows design 21's warning that the signer may have been rolled back.

### What the wallet checks

The wallet checks the whole reply before it changes any state. A reply that fails any check is
refused whole: the wallet applies no share, no nonce, no generation and no backup state from it.

- The reply answers a request that the wallet sent to this signer and that is still pending.
- The reply equals that request, map by map, as sets of key-value pairs, except for the changes
  above. The wallet compares against its saved copy of the request, never against values in the
  reply. Map order is not significant.
- It holds exactly one of the two forms and no field of the other: a `PARTIAL_SIG` on every owned
  input, none on another input, and one `REPLENISH`; or one `REFUSAL` and no `PARTIAL_SIG` or
  `REPLENISH`. Every new field's keydata is the request's `SIGNER` share index.
- `REPLENISH` and `REFUSAL` meet the rules above. The wallet checks what it can check itself: the
  stream, the start of `REPLENISH`, exactly four `REFUSAL` segments, distinct streams, the
  counts, valid points, the end indexes, and `refused` equal to the session id. When the
  `REFUSAL` names the generation the wallet holds, its streams are that generation's streams. The
  start of each `REFUSAL` segment is the signer's word.
- `BACKUP_STATE` has a known state byte, and it verifies when the wallet pinned an identity key.
- Each share verifies ([below](#combining)). A share that fails makes the reply fail.

A reply that passes these checks settles that signer's request. Offline replies can arrive in any
order, so the next rules don't depend on whether the reply counts, except where they say so.

- **A signature reply.** The wallet takes its shares, and its `REPLENISH` replaces the wallet's
  view of that stream, as design 23 says for `replenish_nonces`. The session stays open until every
  party's shares verify.
- **A refusal.** The wallet abandons its local session and frees its streams. A new attempt gets
  a new session id. In a Nostr round, only the request author cancels the round. The `REFUSAL`
  segments update the wallet's view of the signer's nonces and generation only when the reply
  counts. A new generation that counts abandons every unfinished session that reserved nonces from
  the generation it replaces, including sessions whose request to that signer has settled.
- **The backup state** follows the rules above.

### Combining

The wallet signs each sign item in its own randomized session, as `frostsnap_core`'s coordinator
does, with a fresh randomization for each item. It needs exactly one verified share from every
party in `SESSION`, for every sign item. A threshold of shares from a larger party set isn't
enough, because the session binds every party's nonces. A different set of parties needs a new
session, with new nonces and a new randomization.

The wallet verifies each share against the binonce that it reserved for that signer and that
input, and against the signer's verification share, tweaked for that input's key-path output key
with even Y. `schnorr_fun` 0.13.0's combiner adds the randomization exactly once, with the nonce
parity adjustment, so the wallet MUST NOT add the scalar again. The wallet checks the combined BIP
340 signature against the input's output key and writes it into `PSBT_IN_TAP_KEY_SIG` of its own
PSBT. It never combines shares from two sessions.

## 6. Exposure

`SIGNER` carries the key's root key and the coordinator's share decryption contribution.
`frostsnap_core` calls the root key semi-secret.

- **What a copy of a request reveals.** The root key shows every address of the wallet, so a copy
  costs the wallet's privacy. The contribution has no session value in it and stays the same for
  every request to one signer's share. A signer keeps its share encrypted at rest under a key that
  also needs the contribution. So a stolen signer alone can't sign or show its backup, but a
  stolen signer and a copy of any one request to that signer together pass that barrier.
- **Threshold 1.** With a threshold of 1, the root key is the whole public polynomial, so a copy
  of a request gives the access structure id and the signing channel that the wallet tag hides.
  Design 21 has no threshold-1 phone keys. Another signer SHOULD NOT accept a PSBT request for a
  threshold-1 structure. A phone signer still needs its own unlock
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
  mean that a lost, repeated or forged request never makes a signer reuse a nonce. It can still
  cost sessions: a new generation ends every unfinished session that reserved its nonces.
- **What the user approves.** The signer shows only what it derived from the standard fields, and
  the computed session id binds that template. A wallet can't show the user one transaction and
  get a signature for another. The user approves the outputs, which the prompt shows in full.
- **An owned input without its claim.** The signer can only recognize an input by its claim. A
  wallet that leaves the claim out makes an owned input look foreign, and the signer doesn't sign
  it in that request. So the prompt shows no net amount and warns about foreign inputs. A signer
  that keeps the outpoints it signed also warns when a transaction comes back with other inputs
  to sign. That warning is a SHOULD, so a wallet can't count on it.
- **Strict fields.** A field that the signer doesn't understand could change what a later tool does
  with the PSBT. The signer refuses such a PSBT rather than sign something that it can't show.
- **Untrusted wallet.** The signer trusts no value in the PSBT that it doesn't check. A wrong root
  key or contribution makes the share fail to decrypt, and the signer refuses before the prompt.
- **Forged replies.** Only `BACKUP_STATE` authenticates a reply. Without it, someone who can
  replace a reply can make the wallet drop a signer's streams or take wrong nonces. That costs
  refused or failed sessions, never a reused nonce or a signature on another transaction, because
  the signer chooses its own nonces and checks every request.

## 8. Compatibility

- **Other PSBT tools.** BIP 174 lets tools that don't know a proprietary field ignore it. The wallet
  removes every `openfrost` field before it finalizes or exports a PSBT, so other tools see only
  standard fields.
- **PSBT libraries.** A general PSBT parser, such as rust-bitcoin's, accepts some things that
  step 1 refuses, such as `PSBT_GLOBAL_VERSION`, repeated parties or trailing bytes, and it may
  allocate before it checks a length. A signer MUST apply step 1 to the raw key-value maps and the
  raw bytes of each value, before any such parser runs.
- **Frostsnap devices.** They speak Signer Protocol v1 over USB and don't read PSBTs. The OpenFROST
  Wallet signs with them over USB.
- **The Frostsnap app.** It imports PSBTs with the standard Taproot fields into its own signing
  flow ([adoption, section 3](../design/adoption.md#3-psbt)), and it doesn't read these fields.
  It doesn't finalize a PSBT that others signed. The wallet that started the exchange, or another
  PSBT finalizer, finalizes it once every input holds its signature.

## 9. Vectors

`vectors/frost-psbt.json` will hold these vectors before any signing code exists. Each vector
names its expected outcome: a reply with shares, a refusal reply naming its rule, or no reply with
the step that fails.

- **Replies with shares:** a 2-of-3 key with one owned input, and with three owned inputs and a
  foreign input, `remaining` 27 in the second; an input whose bound nonce is negated, to test the
  combiner's parity adjustment; an exact replay, and an exact replay whose `remaining` differs.
- **Refusals:** one for each v2 refusal rule; a stale generation with too few parties, and a
  replay with a changed contribution, which both get a refusal because step 3 comes before step 4;
  and a stream too close to `2^32 - 1`, whose `REFUSAL` segment is empty. That last vector needs
  synthetic slot state, because a stream that signs normally never gets that close.
- **No reply, step 1:** an unknown field, `PSBT_GLOBAL_VERSION`, a final script on any input, an
  `AGG_NONCE` without a `NONCE_REF`, a `NONCE_REF` under another share index, two `SIGNER`s, a
  gap in the indexes, indexes out of input order, two streams, a repeated `AGG_NONCE`, an
  aggregate nonce with 33 zero bytes, a non-witness UTXO with the wrong txid, two inputs on one
  outpoint, no output, an amount above the money limit, and any of these with an old generation.
- **No reply, step 2:** a `NONCE_REF` and `AGG_NONCE` on a foreign input, an owned input without
  them, an owned input without a witness UTXO, an access structure that a refresh replaced, a
  transaction over the weight limit, a session id mismatch, and a claim at a hardened path, at
  index 65,536, with a false `TAP_INTERNAL_KEY`, with a leaf hash, and over a script with a tree.
- **No reply, step 4:** too few parties, and a wrong contribution on a request that passes the
  refusal rules.
- **Prompt:** a lock time with every sequence at `0xffffffff`, and a relative lock time with the
  disable flag set, which the prompt doesn't show as locks.
- **Preimages:** the session id and the request digest for each request that rebuilds, and an
  index that crosses the varint boundary at 251.
- **Backup state:** a `BACKUP_STATE` for each reply form and each state, with an identity key
  whose point has an odd Y.

## 10. Open questions

- **Sealing.** `SIGNER` could be encrypted to the signer's identity key. That would hide the root
  key and the contribution, but not the transaction, the wallet tag or the nonce references. Hiding
  those needs the whole request encrypted. The offline envelope would need the same change.
- **Design 21.** Three of its rules need amending to match this draft: QR codes use UR `psbt` and
  readers also take `crypto-psbt`; an output claimed by this key over another script tree is
  refused rather than shown as an external payment; and the fee rate shows as unknown when another
  signer's input has a witness of unknown size.
- **Share refresh.** Design 26 adds refusal codes for a request that names a replaced access
  structure and for a swap in progress. This draft gives such a request no reply. A later version
  adds the codes, their place in the check order and their place in the signed reply.
- **`SIGHASH_ALL`.** Design 21 allows it, but `frostsnap_core` signs only `SIGHASH_DEFAULT`. This
  draft allows only `SIGHASH_DEFAULT` until the core supports both.
- **The identity key's algorithm.** The pairing profile in design 21 fixes it. This draft assumes
  BIP 340, and `BACKUP_STATE` follows the profile if it differs.
- **Finalized foreign inputs.** This draft refuses every final script, as design 21 does. A
  collaborative spend whose other inputs are already finalized needs those fields stripped from the
  request, which the wallet does anyway.
- **A standard.** The fields could follow BIP 373's MuSig2 pattern, with standard key types for
  threshold info, public nonces, the session and partial signatures. BIP 445 hashes the nonce
  coefficient differently from `schnorr_fun`, so a standard would need BIP 445 signing or a variant
  tag ([adoption, section 2](../design/adoption.md#2-bip-445-and-chilldkg)).
- **PSBT version 2.** BIP 370 could replace version 0 if wallets move to it.
- **Script paths.** The fields cover key-path spends only. A leaf hash in the keys would extend
  them, as BIP 373 does.
- **Several keys.** One transaction that spends from two FROST keys needs one session per key. The
  fields allow one.
