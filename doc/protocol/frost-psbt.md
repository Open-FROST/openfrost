# FROST PSBT fields, Draft 0.1

This document specifies how a wallet app asks an offline FROST signer for signature shares in a
PSBT, and how the signer answers in the same PSBT. One request and one reply sign every input that
the signer's key owns, like Coldcard with Sparrow. The request travels as an animated UR
`crypto-psbt` QR code or as a `.psbt` file.

A PSBT request is a [Signer Protocol](../protocol.md) `Signing(RequestSign)` in another container.
The signer rebuilds the exact `GroupSignReq` and `DeviceSignReq` from the PSBT and then runs the
same code and the same rules as for a request over USB. So the PSBT adds a container and no new
signing rules.

## Status

This document is Draft 0.1. No implementation exists yet, and the wire format can change. Test
vectors come with the first implementation ([section 9](#9-vectors)).
[Decision 29](../decisions.md#29-offline-signers-sign-psbt-style) records why offline signers sign
PSBT style.

The key words MUST, MUST NOT, SHOULD and MAY are used as in RFC 2119. `||` joins byte strings.
Hex strings are lower case. A `u32` is 4 bytes, little-endian.

The fields use the proprietary type `0xFC` of BIP 174 with the identifier `openfrost`, because no
FROST PSBT standard exists. [Section 10](#10-open-questions) lists the path to a standard.

### Signer Protocol v2

The fields need Signer Protocol v2, which OpenFROST will publish in [protocol.md](../protocol.md).
v2 is v1 plus nonce generations, which close the nonce reuse that the roadmap lists under
[Limitations](../roadmap.md#limitations). A v2 signer opens a new generation of nonce streams, with
new random stream ids, at every start, restore and import. It signs only from the live generation.
It never opens a stream because a wallet asked. A wallet MUST send a PSBT request only to a signer
that announced v2. A v1 signer, such as a Frostsnap device, signs over USB as before.

This spec relies on these v2 rules. Before the signer shows anything, it refuses a request when:

1. a generation the request names isn't the live one, or a stream it names isn't a live stream;
2. the request has more than 90 sign items, or passes another of the signer's request bounds;
3. its session id is saved in a live slot, and the request names another stream or its request
   digest differs; or
4. it isn't an exact replay under rule 3, and its first index is below its stream's next unused
   index.

The request digest is `SHA-256("openfrost/request-digest" || session_id || bincode(DeviceSignReq))`,
with `nonces.remaining` set to 0 and bincode's standard configuration, as the session id uses. An
exact replay, with the same session id and request digest, gets
the saved shares and uses no nonce.

## 1. Flow

1. The wallet builds an unsigned PSBT for a spend from its watch-only descriptor.
2. It chooses the signing parties, at least the key's threshold. For each party it reserves one
   binonce per input that the key signs, from one live stream, at consecutive indexes.
3. It starts a randomized session ([protocol section 7](../protocol.md#7-randomization)) and gets
   one aggregate binonce per signed input.
4. For each party, it writes one request PSBT ([section 4](#4-request)). A request carries the
   semi-secret values of exactly one signer, so each signer gets its own request.
5. The user scans or carries each request to its signer. The signer checks the request, shows the
   transaction and asks the user to confirm. It signs, commits its nonce state, and writes the
   reply ([section 5](#5-reply)).
6. The wallet reads each reply, checks every share and combines the shares into one BIP 340
   signature per input. It writes the signatures into `PSBT_IN_TAP_KEY_SIG`, finalizes the PSBT
   and broadcasts the transaction.

## 2. Container

A request and a reply are BIP 174 version 0 PSBTs, with the Taproot fields of BIP 371.

- **QR.** Animated QR codes carry the PSBT as UR type `crypto-psbt`, as the Frostsnap app writes it.
- **Files.** A `.psbt` file holds the binary PSBT, with no Base64. The wallet names a request
  `<signer>-sign-<id8>.psbt`, where `<id8>` is the first 8 hex digits of the session id. The signer
  names its reply `<signer>-sign-<id8>-reply.psbt`. A writer never overwrites a file or a link. It
  adds a counter such as ` (2)` before the extension when the name is taken, and it syncs the file
  before it finishes.
- **Size.** A signer MUST refuse a PSBT over 1 MiB. It MUST bound every count and length by the
  bytes left before it allocates. The wallet SHOULD give Taproot inputs `PSBT_IN_WITNESS_UTXO` and
  leave out `PSBT_IN_NON_WITNESS_UTXO`, which keeps the QR codes short. BIP 341 sighashes need only
  the witness UTXOs.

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

- A **share index** is a 32-byte big-endian scalar, never zero. It is `ShareIndex` of
  `frostsnap_core`.
- A **point** is 33 bytes, compressed.
- A **binonce** is two points, `R1 || R2`, 66 bytes. In an aggregate binonce a point can be the
  point at infinity, written as 33 zero bytes, as `schnorr_fun` encodes `binonce::Nonce<Zero>`.
- A **scalar** is 32 bytes, big-endian, and can be zero.
- A **generation id** and a **stream id** are 16 bytes each.
- **bincode** in a field value means the encoding of `frostsnap_comms::BINCODE_CONFIG`, the one
  Signer Protocol messages use. The session id and the request digest use bincode's standard
  configuration instead, as `frostsnap_core` does.

### Global fields

| Subtype | Name | Keydata | Value | In |
| ------- | ---- | ------- | ----- | -- |
| `0x00` | `VERSION` | none | `0x01` (this draft) `\|\|` Signer Protocol version, 2 bytes, little-endian (`02 00` for v2) | request, reply |
| `0x01` | `SESSION` | none | access structure id (32) `\|\|` session id (32) `\|\|` party count (1) `\|\|` share index (32) per party, in ascending order | request, reply |
| `0x02` | `SIGNER` | share index | root key point (33) `\|\|` share decryption contribution (32) `\|\|` remaining nonces, `u32` | request only |
| `0x03` | `REPLENISH` | share index | bincode `NonceStreamSegment` | reply |
| `0x04` | `REFUSAL` | share index | bincode `GenerationNonces`, with `refused` set | reply |

### Input fields

| Subtype | Name | Keydata | Value | In |
| ------- | ---- | ------- | ----- | -- |
| `0x00` | `AGG_NONCE` | none | aggregate binonce (66) | request, reply |
| `0x01` | `NONCE_REF` | share index | generation id (16) `\|\|` stream id (16) `\|\|` index, `u32` | request, reply |
| `0x02` | `PARTIAL_SIG` | share index | signature share, a scalar (32) | reply |

There are no output fields.

## 4. Request

### What the wallet writes

- **Standard fields.** The wallet starts from its own PSBT and keeps only these fields:
  - global: `PSBT_GLOBAL_UNSIGNED_TX` and `PSBT_GLOBAL_VERSION` with value 0, if present;
  - input: `PSBT_IN_NON_WITNESS_UTXO`, `PSBT_IN_WITNESS_UTXO`, `PSBT_IN_SIGHASH_TYPE` with value
    `SIGHASH_DEFAULT`, `PSBT_IN_FINAL_SCRIPTSIG`, `PSBT_IN_FINAL_SCRIPTWITNESS`,
    `PSBT_IN_TAP_INTERNAL_KEY` and `PSBT_IN_TAP_BIP32_DERIVATION`;
  - output: `PSBT_OUT_TAP_INTERNAL_KEY` and `PSBT_OUT_TAP_BIP32_DERIVATION`.

  The wallet keeps its full PSBT and later copies only the signatures back into it. So stripping a
  field, such as another wallet's partial signature on a foreign input, loses nothing.
- **Signed inputs.** The inputs that the key signs are the ones that
  `TransactionTemplate::from_psbt` takes as owned, given the key's master app key. Their order in
  the transaction is the order of the sign items.
- **`VERSION` and `SESSION`.** Exactly one of each. The parties are the session's signers. The
  session id is `GroupSignReq::session_id`, the SHA-256 of the bincode `GroupSignReq`, which binds
  the parties, every aggregate binonce, the transaction template and the access structure.
- **`AGG_NONCE`.** One on every signed input, and on no other input.
- **`SIGNER`.** Exactly one, for the signer this request goes to. Its keydata names the signer's
  share index, which MUST be one of the parties. Its value holds the `DeviceSignReq` values that
  the signer needs: `rootkey`, `coord_share_decryption_contrib` and `nonces.remaining`.
- **`NONCE_REF`.** On every signed input, exactly one, for this signer. The references name one
  generation and one stream, and their indexes run from the first index up by one, in sign-item
  order. A request carries no reference for another party.

### What the signer checks

The signer checks the request in this order, before it shows anything. A request that fails a
check gets an error screen and no reply, unless the check is a v2 refusal.

1. The PSBT parses within the limits of [section 2](#2-container), and it holds no field outside the
   list above and the `openfrost` request fields. The signer refuses, and never ignores, any other
   field.
2. `VERSION` names this draft and a Signer Protocol version that the signer speaks.
3. `SESSION` names an access structure that the signer holds a share of, and `SIGNER` names that
   share. The parties are 1 to 255 share indexes in ascending order with no repeats, and they
   include the signer's own. The signer doesn't know the other parties' shares, so it checks
   nothing more about them. A wrong party set gives shares that don't combine.
4. `TransactionTemplate::from_psbt` with the key's master app key succeeds, and
   `GroupSignReq::check` accepts the sign task for the Bitcoin purpose. Every owned input is a
   Taproot key-path spend with `SIGHASH_DEFAULT`, and has no `PSBT_IN_TAP_MERKLE_ROOT`, no script
   and no final witness. Every owned output has no `PSBT_OUT_TAP_TREE`.
5. `AGG_NONCE` and `NONCE_REF` sit exactly on the owned inputs, and the references run as the
   request rules say.
6. The session id that the signer computes from the rebuilt `GroupSignReq` equals the one in
   `SESSION`. A mismatch means the two sides read the PSBT differently, and the signer refuses.
7. The v2 refusal rules hold. A v2 refusal gets a refusal reply ([section 5](#5-reply)) and no
   prompt.

The signer rebuilds the Signer Protocol messages:

```text
GroupSignReq {
    parties:             SESSION's share indexes,
    agg_nonces:          AGG_NONCE of each owned input, in input order,
    sign_task:           WireSignTask::BitcoinTransaction(the template),
    access_structure_id: SESSION's access structure id,
}
DeviceSignReq {
    nonces:  CoordNonceStreamState { stream_id, index: the first index, remaining },
    rootkey: SIGNER's root key,
    coord_share_decryption_contrib: SIGNER's contribution,
}
```

It then confirms and signs as it would a `Signing(RequestSign)`. Before the prompt, it shows the
decoded transaction from the template: every amount, every full address with change marked, and
the fee.

## 5. Reply

The reply is the request PSBT with these changes, and no others:

- The signer removes `SIGNER`.
- **After a signature,** it adds one `PARTIAL_SIG` under its share index on every owned input. It
  adds `REPLENISH` when its `SignatureShare` carries `replenish_nonces`.
- **After a v2 refusal,** it adds `REFUSAL` with the live generation's `GenerationNonces`, whose
  `refused` names the session. It adds no `PARTIAL_SIG`.

A signer MUST commit its nonce state before any reply with a share exists, as v2 requires. It
answers an exact replay with the saved shares.

The wallet checks a reply against its own session:

- `VERSION`, `SESSION`, every `AGG_NONCE` and every `NONCE_REF` match the request that it sent.
- Each share verifies against the binonce that the wallet reserved for that signer and that input,
  and against the signer's public share. The wallet drops a share that fails, and it never
  combines shares from two sessions.
- A `REFUSAL` or a `REPLENISH` updates the wallet's view of the signer's nonces by the v2 wallet
  rules. A refused session is over, and a new attempt gets a new session id.

When the wallet holds a verified share from every party, it adds its randomization scalar,
combines the shares, checks the BIP 340 signature against the input's output key, and writes it
into `PSBT_IN_TAP_KEY_SIG`. Before it finalizes, exports or broadcasts, it removes every
`openfrost` field.

## 6. Semi-secret values

`SIGNER` carries the key's root key and the coordinator's share decryption contribution.
`frostsnap_core` calls the root key semi-secret. A signer keeps its share encrypted at rest under a
key that also needs the contribution, so a stolen signer alone can't sign or show its backup. A
copy of a request and a stolen signer together can.

- The wallet writes `SIGNER` only into a request for that signer. It never writes the field into a
  PSBT that it exports for any other use.
- The signer removes `SIGNER` from its reply.
- Over QR codes nothing persists. For files, both sides SHOULD offer to delete the request and
  reply files when the exchange finishes.
- USB carries the same two values in `DeviceSignReq` today, and the planned offline envelope does
  too, so a PSBT over QR adds no new exposure. A request file left on a stick does. [Section 10](#10-open-questions)
  proposes sealing the field to the signer.

## 7. Security

- **Randomization.** The randomization scalar MUST NOT appear in any PSBT. With the scalar and the
  final signature, anyone could recover the nonce that the signers chose, which reopens the leak
  that [protocol section 7](../protocol.md#7-randomization) closes.
- **Nonces.** A signer signs each index once. The v2 refusal rules and the commit before the reply
  make a lost, repeated or forged request cost at most one refused session, never a reused nonce.
- **What the user approves.** The signer shows only what it derived from the standard fields, and
  the session id binds that template. A wallet can't show the user one transaction and get a
  signature for another.
- **Strict fields.** A field that the signer doesn't understand could change what a later tool does
  with the PSBT. The signer refuses such a PSBT rather than sign something that it can't show.
- **Untrusted wallet.** The signer trusts no value in the PSBT that it doesn't check. A wrong root
  key or contribution makes the share fail to decrypt, and the signer refuses.

## 8. Compatibility

- **Other PSBT tools.** BIP 174 lets tools that don't know a proprietary field ignore it. The final
  PSBT carries no `openfrost` field, so any tool can read and broadcast it.
- **Frostsnap devices.** They speak Signer Protocol v1 over USB and don't read PSBTs. The OpenFROST
  Wallet signs with them over USB.
- **The Frostsnap app.** It reads and writes PSBTs with the standard Taproot fields
  ([adoption, section 3](../design/adoption.md#3-psbt)), but not these fields. A Frostsnap app can
  finalize a PSBT that came from these exchanges, since only standard fields remain.

## 9. Vectors

`vectors/frost-psbt.json` will hold, from the first implementation:

- a request and its reply for a 2-of-3 key with one owned input, and with three owned inputs and a
  foreign input;
- a refusal reply for each v2 refusal rule;
- an exact replay and its saved reply;
- requests that a signer refuses: an unknown field, a missing or extra `NONCE_REF`, a gap in the
  indexes, two streams, a session id mismatch, a script-path input, and a second `SIGNER`;
- the session id and the request digest for each request.

## 10. Open questions

- **Sealing.** `SIGNER` could be encrypted to the signer's device key, so a request file reveals
  nothing. The offline envelope would need the same change.
- **A standard.** The fields could follow BIP 373's MuSig2 pattern, with standard key types for
  threshold info, public nonces, the session and partial signatures. BIP 445 hashes the nonce
  coefficient differently from `schnorr_fun`, so a standard would need BIP 445 signing or a variant
  tag ([adoption, section 2](../design/adoption.md#2-bip-445-and-chilldkg)).
- **PSBT version 2.** BIP 370 could replace version 0 if wallets move to it.
- **Script paths.** The fields cover key-path spends only. A leaf hash in the keys would extend
  them, as BIP 373 does.
- **Several keys.** One transaction that spends from two FROST keys needs one session per key. The
  fields allow one.
