# Adoption

This report asks what another wallet, such as Electrum or Sparrow, would need to act as a FROST
coordinator for Frostsnap-compatible signers. It answers the fourth goal in
[protocol-goals.md](protocol-goals.md), and it is written for wallet developers. It lists the gaps
in the Signer Protocol as it stands, where Frostsnap's FROST differs from BIP 445 and ChillDKG,
the PSBT fields FROST would need, how a wallet could embed the coordinator, and the links wallets
already use.

## Sources

- **Frostsnap.** The code is branch `third-party-signers` of `ostermayer/frostsnap` at `ebb5996`,
  the revision this workspace pins. Code paths and line numbers below refer to that checkout. The
  protocol doc has changed in wording since then, so the report names its sections, as in
  [protocol.md](../protocol.md).
- **Libraries.** The crate versions are those in frostsnap's `Cargo.lock`: `schnorr_fun` 0.13.0,
  `secp256kfun` 0.12.1, `vrf_fun` 0.12.1, `sigma_fun` 0.9.0, `bincode` 2.0.1 and `bitcoin` 0.32.8.
- **BIP 445.** The FROST signing draft is v0.12.1, at siv2r/bip-frost-signing `ba299bad`
  (bitcoin/bips PR #2070, open). It is cited as `445:<line>`, a line of its `README.md`.
- **ChillDKG.** The keygen draft is v0.3.0-dev, at BlockstreamResearch/bip-frost-dkg `6d02583c`
  (bitcoin/bips PR #2227, open). It is cited as `dkg:<line>`, a line of its `README.md`, or by
  Python file.
- **Others.** The report also uses BIP 373, BIP 328 and the BC-UR registry BCR-2020-006.

The variant prefixes in section 1 come from encoding one sample of 30 catalog messages, plus a
`TransactionTemplate`, with `frostsnap_comms` and `frostsnap_core` at the pinned revision. Four
legacy or keygen messages weren't in that run: `CertifyPlease`, `Certify`, `HeldShares` and
`SavePhysicalBackup`. Their prefixes come from the order of their enums.

## Summary

1. **30 of the 36 catalog messages have no byte definition.** The protocol gives bytes for 6
   messages: the announcement, the ack, the two naming messages from the signer, the name preview
   and `Cancel`. Everything else points to a Rust type, and those types are spread across five
   crates (section 1).
2. **Some fields depend on rust-bitcoin's serde, not on frostsnap.** `KeyPurpose::Bitcoin(Network)`
   and the `TransactionTemplate` fields go through bincode's serde bridge. For example, the
   `Network` byte is the position of the variant in rust-bitcoin's enum, with Bitcoin `00`,
   Testnet `01`, Signet `03` and Regtest `04`.
3. **A coordinator must reproduce bincode bytes exactly.** The signer computes
   `session_id = SHA256(bincode(GroupSignReq))` and echoes it back, and the coordinator looks
   sessions up by that id. So a Python coordinator has to produce the exact canonical bytes,
   including sorted sets and the whole transaction template.
4. **Signing uses BIP 445's FROST3 variant with different hashes.** The binding coefficient differs
   in tag, input order and identifier encoding, so partial signatures can't be exchanged with BIP
   445 signers. Final signatures are ordinary BIP 340 signatures either way (section 2).
5. **Keygen departs from ChillDKG on purpose.** It adds aux contributors, a different PoP message, a
   different encryption pad, VRF certificates in place of CertEq, fingerprint grinding, and no
   Taproot-safe tweak on the root key. No ChillDKG implementation can take part in a Frostsnap
   keygen.
6. **No FROST PSBT fields exist anywhere.** Frostsnap signers also need two values a PSBT can't
   carry, `rootkey` and `CoordShareDecryptionContrib`. A PSBT-only signing flow needs new fields,
   and either a proprietary field or a protocol change (section 3).
7. **The coordinator core can be bound to other languages, but it isn't packaged for language
   bindings.** The `coordinator` feature pulls in rusqlite. The useful transport code sits in
   `frostsnap_coordinator` next to tokio, BDK and Electrum code. Persistence is a bincode mutation
   log that the host must store before it sends any message (section 4).
8. **Links.** USB serial has a precedent in both wallets, because Blockstream Jade uses pyserial in
   Electrum and jSerialComm in Sparrow. The app writes the deprecated BC-UR type `crypto-psbt`.
   Nostr ([frostsnap#509](https://github.com/frostsnap/frostsnap/pull/509)) is an unmerged PR that
   runs only in developer mode. OpenFROST hosts its wire spec, the
   [Nostr Coordination Protocol](../protocol/nostr-coordination.md) (section 5).

## 1. Spec

### Pinned

The protocol says the Rust types are the authority, and that if the doc and the code ever
disagree, the code is right.

- It pins the framing and the frame kinds (section 1, Framing).
- It pins the magic bytes (section 1, Magic bytes).
- It pins both message envelopes (section 2).
- It pins the full bytes of `AnnounceSigner` and `AnnounceAck` (section 3), of `NeedName` and
  `SetName` (section 3, Naming), and of `Naming(Preview)` and `Cancel` (section 2).

The rest of the catalog (section 5) names Rust types only.

### Messages

The **Prefix** column shows the body bytes inside `EncapsV0`, after its varint length, and the
**Payload** column shows what follows the prefix. **Pinned** says whether the protocol gives the
bytes, and **Needs** says what a non-Rust implementer must know besides the Rust type. That is
`05 <len>` from the app and `07 <len>` from the signer. "A→S" means app to signer, and "S→A" means
signer to app.

| # | Message | Dir | Prefix | Payload | Pinned | Needs |
|---|---|---|---|---|---|---|
| 1 | `AnnounceSigner` | S→A | `0a` | u16 protocol, 3 × String | **yes** | Nothing more |
| 2 | `AnnounceAck` | A→S | wire `02`, not encapsulated | none | **yes** | Nothing more |
| 3 | `NeedName` | S→A | `05` | none | **yes** | Nothing more |
| 4 | `SetName` | S→A | `03` | DeviceName (varint length + ASCII, max 14) | **yes** | Nothing more |
| 5 | `Naming(Preview)` | A→S | `01 00` | DeviceName | **yes** | Nothing more |
| 6 | `Cancel` | A→S | wire `03`, not encapsulated | none | **yes** | Nothing more |
| 7 | `KeyGen(Begin)` | A→S | `00 00 00` | KeygenId[16], Vec\<DeviceId[33]\>, u16, String, KeyPurpose, Vec\<Point\> | Rust type only | The position in `devices` sets the share index, which is position + 1 (coordinator.rs:659-665). `KeyPurpose` is Test 0, Bitcoin(Network) 1, Nostr 2. `Network` goes through serde. |
| 8 | `KeyGen(Response)` | S→A | `00 00 00` | KeygenId, `certpedpop::KeygenInput` = Vec\<Point\> com, Signature[64] pop, Vec\<Scalar\> encrypted shares, Point nonce | Rust type only | The schnorr_fun struct layout, plus the PoP and encryption math (section 2) |
| 9 | `KeyGen(CertifyPlease)` | A→S | `00 00 01` | KeygenId, `AggKeygenInput` = Vec\<(Point, Signature)\>, Vec\<Point0\>, Vec\<Scalar\>, Vec\<Point\> | Rust type only | The decoder rejects a nonce count that differs from the contribution count (schnorr_fun `encpedpop.rs`) |
| 10 | `KeyGen(Certify)` | S→A | `00 00 01` | KeygenId, `CertVrfProof` = gamma Point + CompactProof (32-byte challenge, Scalar) | Rust type only | The vrf_fun and sigma_fun layout (`sigma_fun/src/fiat_shamir.rs:108-116`), SimpleVrf, and secp256kfun's try-and-increment hash-to-curve |
| 11 | `KeyGen(Check)` | A→S | `00 00 02` | KeygenId, BTreeMap\<Point, CertVrfProof\> | Rust type only | The map is sorted by the 33-byte key |
| 12 | `KeyGen(Ack)` | S→A | `00 00 02` | SessionHash[32], **then** KeygenId | Rust type only | The session-hash derivation (`frostsnap_core/src/lib.rs:298-304`) |
| 13 | `KeyGen(Finalize)` | A→S | `00 00 03` | KeygenId | Rust type only | Nothing more |
| 14 | `Signing(OpenNonceStreams)` | A→S | `00 01 01` | Vec\<{StreamId[16], u32 index, u32 remaining}\> | Rust type only | Nothing more |
| 15 | `Signing(NonceResponse)` | S→A | `00 01 00` | Vec\<{StreamId[16], Vec\<binonce[66]\>, u32 index}\> | Rust type only | `index` comes after the nonces, and a VecDeque encodes like a Vec |
| 16 | `Signing(RequestSign)` | A→S | `00 01 00` | GroupSignReq {BTreeSet\<ShareIndex[32]\>, Vec\<binonce0[66]\>, WireSignTask, AccessStructureId[32]}, then DeviceSignReq {stream state, rootkey Point, contrib[32]} | Rust type only | `WireSignTask` is Test 0, Nostr 1 (serde), BitcoinTransaction 2. The implementer also needs the TransactionTemplate serde fields (section 1, Dependencies), the `session_id` hash and the contribution hash. |
| 17 | `Signing(SignatureShare)` | S→A | `00 01 01` | SignSessionId[32], Vec\<Scalar\>, Option\<NonceStreamSegment\> | Rust type only | Nothing more |
| 18 | `ScreenVerify(VerifyAddress)` | A→S | `00 03 00` | MasterAppkey[65], NormalIndex (u32 < 2³¹) | Rust type only | The decoder rejects hardened indices (tweak.rs:88-98) |
| 19 | `Restoration(DisplayBackup)` | A→S | `00 02 03` | ASRef[64], contrib[32], ShareIndex[32], SharedKey | Rust type only | SharedKey is a varint count and 33-byte coefficients. The decoder rejects a zero constant term. |
| 20 | `Misc(BackupRecorded)` | S→A | `07 02` | none | Rust type only | Nothing more |
| 21 | `Restoration(CheckBackup)` | A→S | `00 02 06` | contrib, ShareIndex, SharedKey | Rust type only | Nothing more |
| 22 | `Misc(BackupChecked)` | S→A | `07 04` | ASRef[64], ShareIndex[32] | Rust type only | Nothing more |
| 23 | `Misc(DisplayBackupConfrimed)` | S→A | `07 01` | none | Rust type only | It is deprecated |
| 24 | `Restoration(RequestHeldShares)` | A→S | `00 02 04` | none | Rust type only | Nothing more |
| 25 | `Restoration(HeldShares2)` | S→A | `00 02 04` | Vec\<HeldShare2\> (Options carry `00` or `01` tags) | Rust type only | Nothing more |
| 26 | `Restoration(HeldShares)` | S→A | `00 02 03` | Vec\<HeldShare\> | Rust type only | It is legacy |
| 27 | `Restoration(EnterPhysicalBackup)` | A→S | `00 02 00` | EnterPhysicalId[16] | Rust type only | Nothing more |
| 28 | `Restoration(PhysicalEntered)` | S→A | `00 02 00` | EnterPhysicalId, ShareImage (Scalar 32 + Point 33) | Rust type only | Nothing more |
| 29 | `Restoration(SavePhysicalBackup2)` | A→S | `00 02 05` | HeldShare2 | Rust type only | Nothing more |
| 30 | `Restoration(SavePhysicalBackup)` | A→S | `00 02 01` | ShareImage, String, KeyPurpose, u16 | Rust type only | It is legacy |
| 31 | `Restoration(PhysicalSaved)` | S→A | `00 02 01` | ShareImage | Rust type only | Nothing more |
| 32 | `Restoration(Consolidate)` | A→S | `00 02 02` | ShareIndex, SharedKey, String, KeyPurpose | Rust type only | Nothing more |
| 33 | `Restoration(FinishedConsolidation)` | S→A | `00 02 02` | ASRef, ShareIndex | Rust type only | Nothing more |
| 34 | `DataErase` | A→S | `05` | none | Rust type only | Nothing more |
| 35 | `Misc(EraseConfirmed)` | S→A | `07 03` | none | Rust type only | Nothing more |
| 36 | `Debug` | S→A | `01` | String | Rust type only | Nothing more |

#### Enum indices

- `CoordinatorSendBody` (`frostsnap_comms/src/lib.rs:232-243`) is Core 0, Naming 1, AnnounceAck 2,
  Cancel 3, Upgrade 4, DataErase 5, \_LegacyChallenge 6 and GenuineCheck 7.
- `DeviceSendBody` (`frostsnap_comms/src/lib.rs:461-484`) is Core 0, Debug 1, Announce 2, SetName
  3, DisconnectDownstream 4, NeedName 5, \_LegacyAckUpgradeMode 6, Misc 7, \_LegacySignedChallenge
  8, GenuineCheck 9 and AnnounceSigner 10.
- The core enums are in `frostsnap_core/src/message.rs:36-44, 47-76, 129-147`,
  `message/keygen.rs:8-22, 53-60` and `message/signing.rs:29-45`.

The variant index is the declaration position. So the retired placeholders, such as `_Core`,
`_Naming`, `_Prompt` and `_LegacyChallenge`, are part of the wire format, and any spec must list
these placeholders.

### Dependencies

A spec must state the **bincode 2 rules** (`bincode-2.0.1/docs/spec.md`).

- Integers use bincode's own varint, which is not LEB128. A value below 251 is one byte. Otherwise
  the marker byte 251, 252 or 253 is followed by a little-endian u16, u32 or u64.
- Signed integers are zig-zag encoded first.
- An enum variant is a varint u32.
- An `Option` is a 1-byte tag, and a `bool` is 1 byte.
- A `Vec`, `String`, `VecDeque`, `BTreeSet` or `BTreeMap` carries a varint length prefix.
- Fixed arrays and byte newtypes have no length prefix.
- `Box` and `PhantomData` add no bytes.
- Struct fields follow declaration order, with no tags.

It must state the **fixed-size newtypes** (`frostsnap_core/src/lib.rs`, `nonce_stream.rs:159`,
`master_appkey.rs:11`).

- `KeygenId`, `EnterPhysicalId` and `NonceStreamId` are 16 bytes.
- `AccessStructureId`, `KeyId`, `SessionHash`, `SignSessionId` and `CoordShareDecryptionContrib`
  are 32 bytes.
- `DeviceId` is 33 bytes.
- `MasterAppkey` is 65 bytes.

It must state the **curve types** (secp256kfun `point.rs:716-740` and `scalar.rs:345-356`,
schnorr_fun `binonce.rs:36-44`).

- A `Point` is 33 bytes, compressed. For types that allow zero, 33 zero bytes mean infinity.
- A `Point<EvenY>` is 32 bytes, x-only.
- A `Scalar` is 32 bytes, big-endian, below n, and non-zero for `NonZero` types.
- A `ShareIndex` is a 32-byte scalar, not a small integer.
- A binonce is 66 bytes. A `Signature` is 64 bytes, R x-only then s.

It must state the **fields that go through serde** (`#[bincode(with_serde)]`, with rust-bitcoin
0.32.8's serde impls). The sample output was
`02 04 fc60ae0a00 01 20<txid> 01 fbe803 00 0151 fcffffffff 01 fbe803 00 0151`.

- `KeyPurpose::Bitcoin(Network)` (`device.rs:62`) encodes the variant position in rust-bitcoin's
  enum. The sample gave Bitcoin `00`, Testnet `01`, Signet `03` and Regtest `04`. Index 2 is
  Testnet4, which rust-bitcoin 0.32.8 declares between Testnet and Signet
  (`bitcoin-0.32.8/src/network.rs:75-88`). If rust-bitcoin reorders or inserts a network, the wire
  byte changes silently.
- In `TransactionTemplate` (`bitcoin_transaction.rs:57-66`), `Version` is a zig-zag i32, so
  version 2 is `04`. `LockTime` is a varint u32. `OutPoint` (`:631-632`) is the txid as `0x20`
  plus 32 bytes, then a varint vout. `Sequence` is a varint u32. The `ScriptBuf` in
  `SpkOwner::Foreign` (`:717-720`) is length-prefixed.
- `WireSignTask::Nostr` (`sign_task.rs:22-25`) encodes the whole `UnsignedEvent` through serde.

It must state the **canonical form**. The coordinator encodes again and hashes.
`GroupSignReq::session_id` is the SHA-256 of its `bincode::config::standard()` encoding
(`message.rs:116-119`). The signer computes it again (`device.rs:320`), and the coordinator keys
sessions by the echoed id (`coordinator.rs:896`). So the spec must say that sets and maps are
sorted by their encoded bytes with no duplicates, and that the `Destination` ids follow the same
rule. bincode's decoder silently collapses duplicates and sorts again, which hides encoder bugs.

It must state the **derived values** a coordinator must compute byte for byte. They use a SHA-256
prefix of a length byte and a tag (`prefix_hash`, `lib.rs:246-251`), not BIP 340 tagged hashes.

- `CoordShareDecryptionContrib::for_master_share` (`lib.rs:265-278`) hashes the device id, the
  share index and the polynomial coefficients.
- `AccessStructureId` (`:191-198`) and `KeyId` (`:219-230`) are also derived with `prefix_hash`.
- `SessionHash` (`:298-304`) uses secp256kfun's `ds()`, which is also length-prefixed.
- `MasterAppkey` (`tweak.rs:416-446`) starts from a zero chaincode, then takes BIP32 child 0.

It must state the **framing**. A frame has no outer length, and it ends wherever the bincode value
ends (protocol section 1, Framing). A reader can still skip bodies it doesn't know, because
`EncapsV0` carries a varint length. The one exception is `WireCoordinatorSendBody::Upgrade`
(`frostsnap_comms/src/lib.rs:208`), which isn't encapsulated, so a signer that skips it
must still parse the whole `CoordinatorUpgradeMessage`.

### Recommendation

1. **Encoding rules.** The protocol doc needs a section on encoding rules. It should cover the
   bincode subset above, one table per enum with the retired variants, the fixed-size and curve
   types, an explicit byte layout for each serde field (frozen in the spec, not inherited from
   rust-bitcoin), the canonical-ordering MUSTs, and the derived hashes. For v2, the serde fields
   could become explicit fields. The network would become a u8 the protocol owns, and the outpoint
   would become `txid[32] ‖ u32`.
2. **JSON test vectors.** Vectors generated from Rust and checked in CI would let other
   implementations test their encoders.
   - A test or a `tools/gen_signer_vectors` binary in `frostsnap_comms` builds every catalog
     message from a seeded `rand_chacha` RNG, encodes it with `BINCODE_CONFIG`, and writes
     `docs/vectors/signer-protocol-v1.json`.
   - Each entry holds `name`, `direction`, `rust_type`, `value`, `body_hex` (the encapsulated
     body), `frame_hex` (the full frame with id or destinations) and `comment`. The `value` is
     serde's human-readable JSON, in which frostsnap and secp256kfun types serialize as hex.
   - Derived vectors cover `session_id` for a Test task and a Bitcoin task, the contribution hash,
     `AccessStructureRef`, `KeyId` and `SessionHash`.
   - Reject vectors must fail to decode. They cover frame kind `0x0d`, a hardened `NormalIndex`,
     an x-only point that isn't on the curve, a zero `NonZero` point, a scalar of n or more, an
     `AggKeygenInput` whose counts don't match, and unsorted or duplicate set entries once the spec
     makes ordering a MUST.
   - A golden-file test generates the file again and fails on any diff, the way
     `signer_protocol.rs` already pins bytes.

   The sample encoding for this report took about 200 lines against unmodified crates, so the
   generator is small. BIP 445's `python/vectors/*.json` is a good model for the file.
3. **The spec as the authority.** For v2 the protocol could turn its authority rule around, so
   that the spec and the vectors decide and the Rust code is the reference implementation.

## 2. BIP 445 and ChillDKG

This section answers the checklist in section 9 of the protocol.

### Signing

| Element | BIP 445 | schnorr_fun 0.13 in frostsnap | Verdict |
|---|---|---|---|
| Variant | FROST3, with one nonce coefficient for all signers (445:33-35) | One binding coefficient (`frost/mod.rs:361-378`), citing CGRS23 (:79) | **Matches**, as the same scheme |
| Nonce-coefficient hash | `hash_BIP0445/noncecoef(bytes(4,u) ‖ sorted 4-byte BE ids ‖ aggnonce ‖ xbytes(Q) ‖ m)` (445:549) | Tag `frost/binding` (mod.rs:194), over `xbytes(Q) ‖ u32 BE u ‖ sorted 32-byte share indices ‖ aggnonce ‖ m` (mod.rs:368-375) | **Differs** in tag, order and id encoding, so b differs |
| Tagged-hash construction | SHA256(SHA256(tag)‖SHA256(tag)‖x) | The same (secp256kfun hash.rs:55-74) | Matches |
| aggnonce encoding | `cbytes_ext(R1) ‖ cbytes_ext(R2)`, with zeros for infinity | The same (binonce.rs:36-44) | Matches |
| Final nonce | R = R1 + b·R2, or G at infinity (445:551-556) | `bind()` falls back to G (binonce.rs:48-54) | Matches |
| Challenge | `hash_BIP0340/challenge(xbytes(R) ‖ xbytes(Q) ‖ m)` | `Schnorr::challenge` (schnorr.rs:187-201). Bitcoin messages are `Message::raw(sighash)` (sign_task.rs:212). | Matches. The Test task adds a 33-byte domain prefix (sign_task.rs:211), which only the app uses. |
| Odd R | Negate k1 and k2 | `conditional_negate` (session.rs:200-202) | Matches |
| Odd Q and tweaks | The share stays untouched. The signer uses d = g·gacc·d′, and the aggregator adds e·g·tacc (445:605, 663). | The polynomial is negated (`into_xonly`, shared_key.rs:340-348). Tweaks are added to the polynomial and the share (`homomorphic_add`, tweak.rs:336-345). | **Differs in mechanism.** The final signature is the same, and partial signatures differ. |
| Lagrange | x = id + 1, with ids from 0 (445:377-390) | x = ShareIndex (session.rs:72, 199). Keygen gives index = slot + 1 (encpedpop.rs:79). | Matches in value for keygen output |
| Partial-signature check | `PartialSigVerifyInternal` (445:637-650) | `verify_signature_share` (session.rs:63-86), run on every share (coordinator.rs:930-943) | The structure is the same, and it inherits the b difference |
| Aggregation | Σs + e·g·tacc (445:653-664) | Σs + the randomization scalar (session.rs:128-143) | An extension. BIP 445 leaves anti-exfiltration to a separate document (445:150). |
| Participant bound | n ≤ 128 (445:79-81) | Not enforced. Only t ≤ n is checked (coordinator.rs:1006-1012). | **Differs** |
| Identifiers | Unique integers 0 to n−1 | Any non-zero scalar. Several devices may share one index (coordinator.rs:1849), and n is not stored (`CoordAccessStructure`, coordinator.rs:1790-1795). | **Differs**, and BIP 445's session context needs n |

schnorr_fun's docs say it is "not yet compatible with other existing FROST implementations"
(mod.rs:74-75). This report found no statement on whether upstream plans to adopt BIP 445's
hashing.

### Nonces

BIP 445's `NonceGen` mixes 32 random bytes with the secret share and optional session data, under
`BIP0445/aux` and `BIP0445/nonce` (445:452-495). It allows preprocessing, a batch made before the
message is known and stored with the coordinator. It notes that preprocessing is "not compatible
with the defense-in-depth mechanism" (445:185-193).

#### Streams

1. Each stream starts from a random 32-byte seed (`device_nonces.rs:190-196`).
2. Each nonce takes an HMAC under the device secret of the stream id, the index and the seed
   material, then runs ChaCha20. That gives the next seed material and the secret nonce, so the
   stream ratchets forward (`device_nonces.rs:426-450`).
3. The coordinator caches the public nonces.
4. The coordinator persists `ConsumeNonces` before it sends `RequestSign`
   (`coordinator.rs:1250-1252`).
5. The device destroys the nonce while signing (`device_nonces.rs:223`).

The streams match BIP 445's preprocessing pattern. They differ from `NonceGen` byte for byte, which
has no effect on interoperability, because the secret nonce never leaves the signer (445:489).
Whether the ratchet meets BIP 445's security requirements is unknown. BIP 445 specifies only
`NonceGen`, and this report found no analysis of ratcheted streams. The protocol doesn't constrain
how a signer from another manufacturer makes nonces. The coordinator's randomization (protocol
section 7) is the defence.

### Tweaks

#### Spend key

1. It starts from `rootkey` with a zero chaincode (`tweak.rs:416-421`).
2. It derives `/0` to get `MasterAppkey` (`:423-427`).
3. It derives `/0` again for the Bitcoin appkey (`AppTweakKind::Bitcoin` = 0, `:301-305`,
   `master_appkey.rs:46-48`).
4. It derives `/0/account/keychain/index` (`:119-238`).
5. It applies a BIP 341 `TapTweakHash(P, None)` (`:283-292`).

In BIP 445 terms, that is 6 plain tweaks and then one x-only tweak, and `ApplyTweak` supports
exactly that sequence (445:432-448). So the derivation can be expressed in BIP 445, though the
mechanism differs (see Signing). BIP32 derivation from a threshold key needs a chaincode
convention. Frostsnap uses zeros, and BIP 328 fixes `SHA256("MuSig2MuSig2MuSig2")` for MuSig2, but
FROST has no standard. BIP 445 wants a Taproot-safe threshold key (445:74). Frostsnap's rootkey
itself has no tweak, but every Frostsnap address commits to an empty script tree, which gives the
same guarantee for those addresses. A wallet that used the raw rootkey as an output key, without
the BIP 341 tweak, wouldn't get that guarantee.

### Keygen

| Aspect | ChillDKG | certpedpop as Frostsnap uses it | Verdict |
|---|---|---|---|
| Parties | n participants | n receivers plus **aux contributors**, because the app adds entropy and gets no share (chilldkg.rs:12-27, coordinator.rs:1019-1035) | Differs, as an extension |
| Randomness | Derived from the host secret key, randomness and context (`encpedpop.py:312-314`) | `rng` directly (encpedpop.rs:73) | Differs |
| PoP | A BIP 340 signature over `bytes(4,i)` with the tag prefix `BIP DKG/pop message`, which changes the challenge tag (`simplpedpop.py:34-49`) | The standard `BIP0340/challenge`, over a 33-byte padded prefix `BIP DKG/pop message` ‖ parity byte ‖ `bytes(4,i)`, marked "SPEC DEVIATION" (simplepedpop.rs:44, 105-109, 779-787) | Differs |
| Taproot-safe key | An `invalid_taproot_commit` tweak on the summed commitment (`vss.py:85`, `simplpedpop.py:205, 334`) | None. Frostsnap tweaks each address instead (see Tweaks). | Differs |
| Coefficient grinding | None | The coordinator grinds coefficients 1 and up for a fingerprint of up to 36 bits, at most 18 per coefficient, with tag `frost-v0`. A threshold of 2 grinds 18 bits, and a threshold of 1 grinds none (encpedpop.rs:477-495, shared_key.rs:271-330, 506-510, coordinator.rs:683-687) | Differs, as an extension |
| Equality check | CertEq. Each host signs `"BIP DKG/certeq message"` (33-byte padded) ‖ id ‖ eq_input, and the certificate is 64·n bytes (`chilldkg.py:84-121`, dkg:419-448). | A VRF proof by every party over hash-to-curve(`ds("cert-vrf-v0")` ‖ cert_bytes) (certificate.rs:241-266). The gammas are hashed into `SessionHash`, which signers show on screen (lib.rs:298-304). | Differs. The role is the same, and the VRF adds a short check code. |
| Transcript | `t ‖ sum_coms ‖ enckeys ‖ pubnonces ‖ enc_secshares` (`simplpedpop.py:354`, `encpedpop.py:366`, `chilldkg.py:738`) | `u32 len ‖ poly` (after grinding), then `u32 n ‖ nonces`, then `u32 n ‖ (enckey ‖ encshare)*`, then the aux keys (simplepedpop.rs:503-512, encpedpop.rs:312-327, certpedpop.rs:198-206) | Differs in layout |
| Host key | One host key for signing, ECDH and the seed | The `DeviceId` keypair for ECDH and the VRF. The coordinator's key sits in `coordinator_public_keys`. | Comparable |

### Encryption

Both use multi-recipient hashed ElGamal (Pinto, Poettering and Schuldt). Each sender has an
ephemeral nonce, each receiver a static key, and the coordinator sums the per-recipient pads.

| Aspect | ChillDKG (`encpedpop.py:25-70`) | schnorr_fun (encpedpop.rs:497-529) |
|---|---|---|
| ECDH output | libsecp256k1 `ecdh`, 32 bytes | A normalized point, 33 bytes |
| Pad hash | `tagged_hash("BIP DKG/encpedpop ecdh", ecdh ‖ sender key ‖ recipient key ‖ bytes(4,j) ‖ bytes(4,t) ‖ all enckeys)` | `SHA256(dh ‖ recipient key ‖ ShareIndex[32])`, untagged and marked "SPEC DEVIATION" |
| Self-encryption | `self_pad` from the decryption key | Normal ECDH |
| At rest | Not specified | Frostsnap encrypts the share again on the device, under a key that needs the coordinator's `CoordShareDecryptionContrib` (device.rs:103-136). So a signer can't sign or show its backup without the coordinator's contribution and `rootkey`. |

The two differ. The last row is specific to Frostsnap, and it matters for PSBTs (section 3).

### Indices

- **Values.** In both, the index is the slot + 1, so the values match for keygen output.
- **Wire form.** The wire form differs, with a 32-byte scalar in Frostsnap and a 4-byte integer
  or list position in BIP 445.
- **Restoration.** `frost_backup`'s `#<index>` can be any decimal. A threshold-1 key's backups are
  `#0`, which is the unsplit secret (`frost_backup/README.md`). BIP 445 has no identifier for a `#0`
  backup.
- **Public data.** The two hold public data differently.

  | Aspect | Frostsnap | BIP 445 Threshold Info (445:331-360) |
  |---|---|---|
  | Key material | `SharedKey`, a varint count and t × 33-byte coefficients, whose constant term is the rootkey, with ground coefficients | (t, thresh_pk[33], pubshare[33] × n by position) |
  | One share's public part | `ShareImage` = index[32] ‖ point[33] | pubshare[33] |

  These convert by evaluating the polynomial. But the polynomial differs from ChillDKG's for the
  same entropy, because of grinding and the missing Taproot tweak.

### Recovery

ChillDKG's recovery data is `eq_input ‖ cert`. With the host secret key it rebuilds the share and
the threshold info (dkg:450-477).

Frostsnap backs up each share as 25 BIP39 words, holding the 256-bit share, an 8-bit polynomial
checksum and an 11-bit words checksum (`frost_backup/README.md`, `share_backup.rs:16-35`). It
rebuilds the polynomial from at least t share images and uses the fingerprint to find t
(`frost_backup/src/recovery.rs:94-98, 275-290`, `coordinator/restoration.rs:46, 312`).

The certified transcript would support ChillDKG-style recovery, and `recover_share` exists in
`encpedpop.rs:339-375`. But Frostsnap holds the transcript only in the in-memory keygen state
(`coordinator.rs:1767`) and never persists the transcript (`KeyMutation`,
`coordinator/keys.rs:64-84`). The two backup models don't correspond.

## 3. PSBT

### Today

| Area | Today |
|---|---|
| Import | The app imports binary, base64 and line-wrapped files (`frostsnapp/rust/src/api/bitcoin.rs:555-578`), and BC-UR `crypto-psbt` QR codes in both directions (`api/qr.rs:50-143`), with a fork of `ur-rs` (`frostsnapp/rust/Cargo.toml:21`). It trims leading bytes up to the PSBT magic (`qr.rs:190-193`). |
| Ownership | The app reads `PSBT_IN/OUT_TAP_INTERNAL_KEY` and `PSBT_IN/OUT_TAP_BIP32_DERIVATION`. The fingerprint is the Bitcoin appkey's, and the path must be exactly 4 normal steps. Each claimed path is derived again and checked against the script (`frostsnap_core/src/psbt.rs:35-150`, `push_owned` at `:287-304`). |
| Prevouts | The app takes `witness_utxo` or `non_witness_utxo`. It skips finalized inputs and rejects hardened paths. |
| Output | The app writes the final BIP 340 signature in `PSBT_IN_TAP_KEY_SIG`, with `SIGHASH_DEFAULT` only (`psbt.rs:163-186`, `bitcoin_transaction.rs:163-177`). It persists the PSBT per signing session (`frostsnap_coordinator/src/bitcoin/psbt.rs:17-21`). |
| Watch-only | The exported descriptor is `tr([fp/0/0]xpub/<0;1>/*)`, with multipath (`frostsnap_coordinator/src/bitcoin.rs:33-63`). PSBTs from a wallet watching it already carry the origins that `from_psbt` accepts. |
| Not covered | The app doesn't handle the script path (`tap_merkle_root`, leaves), sighash types other than Default, PSBTv2, or any nonce, partial-signature or participant field. Signing data travels only over the signer protocol. |

### Fields

These fields would follow the BIP 373 pattern, with key types 0x1a to 0x1c for inputs and 0x08 for
outputs.

| Proposed field | Key data | Value | Analogue | Frostsnap today |
|---|---|---|---|---|
| `PSBT_{GLOBAL\|IN\|OUT}_FROST_THRESHOLD_INFO` | thresh_pk[33], the key that BIP32 and TapTweak derive from | t, n, then pubshare[33] × n, indexed by id. The pubshares let the coordinator run `PartialSigVerify`. | `PSBT_IN/OUT_MUSIG2_PARTICIPANT_PUBKEYS` | The coordinator's `CoordAccessStructure` (polynomial), which isn't in the PSBT |
| A synthetic-xpub rule | None | A fixed chaincode for an xpub made from thresh_pk | BIP 328 | A zero chaincode with `/0/0` app levels (see Tweaks), and fingerprint metadata described as "with lies" (`tweak.rs:468`) |
| `PSBT_IN_FROST_PUB_NONCE` | id[4] or pubshare[33] ‖ thresh_pk[33] ‖ leaf hash, if any | binonce[66] | `PSBT_IN_MUSIG2_PUB_NONCE` | Pre-shared nonce streams in the coordinator's cache (`coord_nonces.rs`) |
| `PSBT_IN_FROST_SESSION`, which is new | thresh_pk ‖ leaf hash, if any | The sorted signer ids ‖ aggnonce[66], **as the coordinator chose it** | None in BIP 373 | `GroupSignReq.parties` and `agg_nonces` (`message.rs:87-92`) |
| `PSBT_IN_FROST_PARTIAL_SIG` | id or pubshare ‖ thresh_pk ‖ leaf hash, if any | psig[32] | `PSBT_IN_MUSIG2_PARTIAL_SIG` | `DeviceSigning::SignatureShare` (`signing.rs:40-44`), which stays internal |

- **The session field.** The coordinator picks the signer set and adds randomization, so signers
  must not compute the aggnonce again from the pubnonces. That is BIP 445's "relay the aggregate"
  mode, and it is why the session field must exist.
- **The randomization scalar.** The scalar must never go in a PSBT. Anyone holding it and the final
  signature can subtract r·G and recover the nonce the signers chose. That would reopen the
  exfiltration channel that protocol section 7 closes. The scalar stays private to the
  coordinator.

No FROST PSBT proposal exists. A search of bitcoin/bips PRs on 2026-12-01 found only #2070
(BIP 445) and #2227 (ChillDKG). The fields above should be keyed and computed as BIP 445
specifies, so they inherit the hash difference in section 2. Frostsnap signers would need the BIP
445 nonce coefficient, or the field spec would need a variant tag.

### Blockers

- **Two semi-secret values.** `DeviceSignReq` carries `rootkey` and
  `coord_share_decryption_contrib` (`message.rs:231-238`), and the device can't sign without them
  (see Encryption). A PSBT-only flow needs `PSBT_IN_PROPRIETARY` with a `frostsnap` prefix, or a
  protocol change. The code calls `rootkey` semi-secret and says only the device should receive
  it, and the device needs the contribution to decrypt its share. Neither value should travel in a
  PSBT that leaves the coordinator.
- **Templates.** Devices check a compact `TransactionTemplate`, not a PSBT. The PSBT stays at the
  coordinator, which converts it to a `TransactionTemplate`.
- **Scope.** Today's PSBT handling covers the key path and `SIGHASH_DEFAULT` only.

## 4. Bindings

### Crates

| Crate | Role | Constraints |
|---|---|---|
| `frostsnap_comms` | Framing, wire enums, magic bytes and announcement checks | It is `#![no_std]` with alloc (`lib.rs:1-7`). Its `coordinator` feature, which is on by default, turns on std, rsa and sha2, and also `frostsnap_core`'s `coordinator` feature with rusqlite (`Cargo.toml:28-31`). It is small. |
| `frostsnap_core` with `coordinator` | The `FrostCoordinator` state machine: `begin_keygen`, `recv_device_message`, `start_sign`, `request_device_sign`, `maybe_request_nonce_replenishment`, restoration, and `TransactionTemplate::from_psbt` | Its `coordinator` feature turns on `std`, `tracing` and `rusqlite` (`frostsnap_core/Cargo.toml:30-33`). rusqlite is there only for `ToSql` and `FromSql` impls (`sqlite.rs`). The state machine does no I/O, which suits FFI. |
| `frostsnap_coordinator` | USB port discovery and the port registry (`usb_serial_manager.rs`, 1306 lines), CDC through nusb, persistence, and UI protocols | It also pulls in tokio, rustls, bdk_chain, bdk_electrum_streaming and rsa (`Cargo.toml`). It is too app-shaped to embed. A wallet wants a lean host crate with the ports, the framing and the registry. |

### uniffi

| Concern | Finding |
|---|---|
| std | The coordinator side already uses std, so uniffi fits. no_std matters only on the signer side. |
| Types | Generic secp types (`Point<T,S,Z>`, `SharedKey<T,Z>`, `Xpub<T>`, `TransactionTemplate<S>`) can't cross the boundary. They can cross as bytes through `uniffi::custom_type!` newtypes. `EncodedSignature` already crosses as bytes for FFI (`message.rs:199-211`). `BTreeMap`, `BTreeSet` and `VecDeque` convert to `Vec` or `HashMap`. |
| Objects | `Arc<Mutex<FrostCoordinator>>` can be a uniffi object. The host drives it with `ingest(port, bytes) → events` and `outgoing() → [(port, bytes)]`. A foreign-trait transport is the other choice. |
| Persistence | Persistence is event-sourced. `Mutation` blobs are bincode-encoded and replayed on load (`frostsnap_coordinator/src/frostsnap_persist.rs:18-110`), and deletion prunes the rows tied to a key or a restoration (`:79-96`). A binding can expose `take_staged() → [{blob, tied_to_key, tied_to_restoration}]` and `load([blob])`. The host stores opaque blobs, with Electrum in its wallet file and Sparrow in its database. |
| Ordering | Mutations must be durable **before** the bytes are sent. `staged_mutate` persists, then returns (`persist.rs:45-59`), and then the request is sent (`frostsnapp/rust/src/coordinator.rs:645-649`). Losing `ConsumeNonces` risks nonce reuse. The binding should enforce the order by releasing bytes only after `commit()`. |
| Secrets | The `SymmetricKey` for `encrypted_rootkey` comes from the platform keystore (`frostsnapp/lib/secure_key_provider.dart`). `TEMP_KEY` in `frostsnapp/rust/src/lib.rs:25` is an unused placeholder. The host must supply a keystore callback. The RNG can be `OsRng` inside the binding. |
| Stability | Wallets would store frostsnap's internal `Mutation` encoding, which today has one version column (`frostsnap_persist.rs:31`). That would make the encoding a compatibility contract with upstream. |
| Packaging | Python gets maturin wheels per platform, and Electrum already ships native libsecp256k1, so a native library has precedent. On the JVM, uniffi-kotlin runs over JNA, and Sparrow's Java can call it with some friction. Swift gets an XCFramework. |
| Existing FFI | The app's Dart API (about 5,800 lines in `frostsnapp/rust/src/api`) is built on flutter_rust_bridge for the app alone. It is a guide, but it can't be reused unchanged. |

uniffi bindings are feasible, and they need a new facade crate. Keygen practically requires
bindings, because porting the VRF, hash-to-curve and DKG differences isn't realistic. Signing alone
could be written again from the spec if it matched BIP 445.

## 5. Links

| Link | State | What wallets need |
|---|---|---|
| USB serial | It is v1, over CDC-ACM, found by `303a:1001` or the product string `FROST Signer`, at 19200 baud, with magic bytes every 100 ms (protocol sections 1 and 3). Linux needs a udev rule. On Windows the app finds only Frostsnap's USB ids (protocol section 1, Discovery). | Jade sets the precedent with USB serial and CBOR, through pyserial in Electrum (`electrum/plugins/jade/jadepy/jade_serial.py`) and jSerialComm in Sparrow's Lark (`lark/build.gradle`). The gaps are an incremental frame decoder with no outer length, the port-registry rules (protocol sections 2 and 3), and udev rules shipped by each wallet. |
| BC-UR QR | The app's decoder takes any `ur:` part (`qr.rs:60-65`), and the app writes **`crypto-psbt`** (`qr.rs:143`). BCR-2020-006 marks `crypto-psbt` (tag 310) deprecated, so readers keep it and writers use `psbt` (tag 40310). Sparrow's hummingbird reads both (`RegistryType.java:26,36`). Electrum's release notes, up to 4.8.4 (2026-11-06), don't mention BC-UR or BBQr. | Wallets should write `psbt`. Signer messages need a versioned envelope with its own UR type, or `bytes`. Pre-shared nonces make signing one QR exchange each way. Keygen needs four exchanges and a check on screen, which is awkward over QR codes. |
| Files | The app imports PSBT files (`api/bitcoin.rs:555-578`). No file format exists for signer messages. | Files need the same versioned envelope as QR codes, with magic, version, target id and body. With the fields in section 3, signing could use the PSBT itself, but keygen, backups and restores still need the envelope. |
| Nostr | [frostsnap#509](https://github.com/frostsnap/frostsnap/pull/509) is an **open** PR that runs only in developer mode. It adds a `frostsnap_nostr` crate, encrypted channels, lobbies for keygen, signing and recovery, and a channel secret derived from `AccessStructureId`. | The [Nostr Coordination Protocol](../protocol/nostr-coordination.md) specifies the event kinds, the encryption and the payloads, as Draft 0.1 with wire vectors. How it fits NIP-46 is unknown. |

Electrum's release notes mention only sending to Taproot, for the BitBox02 in the 4.2 era. Whether
Electrum supports P2TR wallets hasn't been checked, and someone should check it before any Electrum
integration is planned. Sparrow can watch the `tr()` descriptor. Whether it accepts the multipath
`<0;1>` form hasn't been checked either.

## 6. Plan

The upstream plan below is retained as history. As of 2026-12-05, OpenFROST no longer plans
upstream changes to Frostsnap. Shared-crate fixes, including memory wiping and dependency feature
gates, go openly into the pinned fork. Signer Protocol v1 and the Nostr spec stay unchanged.
The proposed upstream steps are no longer commitments.

1. Add an encoding-rules section and the generated JSON vectors, with a golden-file check in CI
   (see section 1, Recommendation). These stay within v1, with no wire change.
2. Add canonical-encoding MUSTs for sorted, unique sets and the `session_id` definition. Freeze
   the serde-bridged fields in the doc, and propose explicit replacements for v2.
3. Write the `psbt` UR type in place of `crypto-psbt`.
4. Make rusqlite and tracing optional in `frostsnap_core`'s `coordinator` feature, and split a lean
   host-transport crate out of `frostsnap_coordinator`.
5. Work out the v2 candidates with the maintainers of schnorr_fun and frostsnap. They are BIP 445
   nonce-coefficient hashing, storing n and unique ids, a FROST synthetic-xpub chaincode, and a
   persisted keygen transcript if ChillDKG-style recovery is wanted.

The earlier local proposals remain design options, not the immediate roadmap. The active work is
OpenFROST Wallet and the [phone signers](phone-signer.md).

1. Draft a language-neutral spec, with a small Python decoder that passes the vectors. The decoder
   proves the spec is complete.
2. Build a uniffi facade crate outside frostsnap that wraps `FrostCoordinator`, with the
   commit-before-send API (see section 4, uniffi). A Python demo then talks to a signer over
   pyserial, as the seed of an Electrum plugin.
3. Draft FROST PSBT fields (section 3), aligned with BIP 445's identifiers, and share the draft
   with the authors of BIP 445 and ChillDKG.
4. Build the offline envelope and its UR type for the third goal
   ([phone-signer.md](phone-signer.md)). Phase 8b supplies the envelope, and phase 8c supplies
   the shared QR codec. Remote wallets use the unchanged OpenFROST Nostr spec.

## References

- The [BIP 445 draft](https://github.com/siv2r/bip-frost-signing) is
  [bitcoin/bips#2070](https://github.com/bitcoin/bips/pull/2070).
- The [ChillDKG draft](https://github.com/BlockstreamResearch/bip-frost-dkg) is
  [bitcoin/bips#2227](https://github.com/bitcoin/bips/pull/2227).
- [BIP 373](https://github.com/bitcoin/bips/blob/master/bip-0373.mediawiki) defines MuSig2 PSBT
  fields, [BIP 328](https://github.com/bitcoin/bips/blob/master/bip-0328.mediawiki) defines MuSig2
  synthetic xpubs, and [BIP 327](https://github.com/bitcoin/bips/blob/master/bip-0327.mediawiki)
  defines MuSig2.
- [BCR-2020-006](https://github.com/BlockchainCommons/Research/blob/master/papers/bcr-2020-006-urtypes.md)
  is the BC-UR type registry.
- Sparrow's [hummingbird](https://github.com/sparrowwallet/hummingbird) and
  [lark](https://github.com/sparrowwallet/lark) libraries handle its QR codes and hardware wallets.
- Electrum's [release notes](https://github.com/spesmilo/electrum/blob/master/RELEASE-NOTES) list
  what each release supports.
- [frostsnap#509](https://github.com/frostsnap/frostsnap/pull/509) is the Nostr remote PR.
- The [bincode 2 spec](https://github.com/bincode-org/bincode/blob/trunk/docs/spec.md) defines the
  encoding.
