# ofw-nostr

[`ofw-nostr`](../../wallet/crates/ofw-nostr/) reads and writes the
[Nostr Coordination Protocol, Draft 0.1](../protocol/nostr-coordination.md).
This is stage 1 of remote wallet support. It handles one message at a time.
It opens no connection and keeps no database, clock or protocol state.

## Keys and dependencies

The [wallet design](../design/wallet.md#modules) names `schnorr_fun` for NIP-01.
The wallet hasn't vendored that crate. The wallet uses libsecp256k1's BIP-340
signatures and ECDH through `secp256k1`, under the same
[crypto exception](../design/wallet.md#dependencies). RustCrypto supplies
SHA-256, HMAC, HKDF and ChaCha20. The wallet uses `ofw-codec` for strict hex
and Base64 output, the vendored `base64ct` for decoding directly into a
wiping buffer, and `ofw-json` for parsing and canonical JSON.

Pass a fallible CSPRNG such as `ofw_os::random_bytes` to each send. It must
fill the whole slice on success. An entropy failure stops the operation.
`Identity` holds a Nostr secret in `ofw-secret`. The channel secret, conversation
key, expanded message keys, signing randomness, encoded link and decrypted
NIP-44 buffer also use wiping storage. The crate erases temporary keypairs
with the library's erase call. These measures cannot guarantee erasure of
compiler copies or the internal state of every library.

Keep links, access structure ids, root keys, sign tasks and decrypted events
out of logs. `Wire::encode` returns `Encoded`. `Wire::content`, `Draft::content`
and `Event::json` use `Text`. Both wrappers redact debug output and wipe their
fixed buffers on drop. Borrow the bytes or text without making another copy.
`RootPolynomial` keeps even a partially decoded creation's coefficients in
wiping storage. The parser streams the content field directly into that
storage. Hashing and serialization borrow event fields.

Callers own any copies they make. Ordinary decoded fields such as profile
names, memos and transaction data can remain in memory. The cryptographic
libraries do not promise to erase every internal HKDF or HMAC state.

## Use

1. Pass an owned `Secret` to `Link::parse_secret` to wipe it on every exit.
   `Link::parse` and `Link::parse_for` borrow UTF-8 from the caller. Borrow it
   from a `Secret` and wipe the source after use. Use `Link::channel`
   to keep the host or creation pin. A local wallet starts with
   `ChannelSecret::signing` and `Scope::Signing(None)`.
2. Construct an `Inner` and pass it to `Channel::sign_inner`. References are
   inner ids. Use `Author::Throwaway` for signing-channel creation. Only a
   generated identity can send a profile. `Channel::seal` wraps the signed
   event under a fresh outer key. Pass the current Unix time in seconds.
3. Use `Channel::receive` to verify both events, decrypt, check the channel
   and interpret the message. For an existing wallet, supply `Wallet::new`
   with its trusted access structure id, purpose and owner expectations.
   Creators use `Owners::Exact` to check every share index and its owner.
   Other members use `Owners::Known` to check their saved assignments.
   Coordinators without shares do not affect either comparison. Repeated
   keys or share indices invalidate the list.
   Without a wallet, signing-channel creation requires a matching pin.
4. A relay reader can parse an `Event`, check `Channel::expiration`, then call
   `Channel::decrypt` and `Channel::read_inner`. Expiration is advisory. A
   relay can sign a new envelope around the same ciphertext. Deduplicate on
   the returned inner id and retain the first accepted creation during replay.

### Receive outcomes for replay

- Skip `Error::Ignored` for unrelated kinds and rejected creations. A verified
  signing creation with unreadable content or a failed pin or wallet check
  also gives this outcome. Supplying neither wallet nor pin for a signing
  creation is a caller error (`Error::Event`).
- A malformed peer message gives an error and cannot cancel recovery.
- `KeygenCreation(None)` still establishes a lobby. Only a verified leader's
  `RecoveryCreation(None)` signals cancellation for unreadable metadata.
- `InvalidStart` retains the verified event with its id, author and time. Check
  the host and creation time, then count distinct host start ids for equivocation
  before rejecting the bad references. Never open an invite from that event.
  Neither unreadable metadata nor an invalid start can be sent.
- Profile fields accept JSON null as absent. In a channel, the verified author
  supplies the identity even if the metadata carries a conflicting public key.
  Senders omit the public key.

A successful wire decode does not authorize a signer, transaction or task.

## Bounds and compatibility

- Event JSON has a local limit of 128 KiB, 32,768 values and three container
  levels. The parser requires the seven NIP-01 fields. The outer event needs
  at least one matching `h` tag. Unknown tags and extra elements are ignored.
  Expiration never blocks decryption. The advisory helper uses the first
  `expiration` value made of ASCII digits that fits in a `u64`. It skips
  malformed values and ignores later tags. The `nostr` 0.44.8 reader tries
  only the first tag with that name, requires exactly two elements and
  accepts a leading plus sign.
- Channel sends allow 1 through 65,408 plaintext bytes. Receivers allow the
  full two-byte NIP-44 length through 65,535. They recognize a leading `#`
  as an unsupported version and check the 132 to 87,472 byte Base64 range
  before decoding, then the 99 to 65,603 raw bytes, version, MAC,
  padding and UTF-8. A channel uses the shared secret directly. An invite uses
  the ECDH conversation key and raw binary plaintext.
- `Wire` implements bincode 2 standard encoding by hand. It caps depth at 24
  and charges encoded bytes and collection elements against a 1 MiB budget.
  It checks counts before allocation and rejects zero-length byte arrays.
  A root polynomial needs a nonzero constant and valid points. Later
  coefficients may be zero. Standalone signer labels must meet the same
  field limits as announcements. `decode` reports bytes consumed.
  Readers ignore later fields, except the two optional signer extensions.
  Only a top-level message can carry labels. A discarded extension changes
  neither the consumed length nor the budget. Valid hardware labels survive
  an invalid neighbor. App keys never receive manufacturer labels.
- The wallet rejects overlong varints, including after zigzag encoding.
  `UnsignedEvent` needs a 64-character lowercase hex id, an x-only curve point
  and 32 hash bytes. Stage 2 must recompute the event hash and authorize the key.
- The [wire vectors](../protocol/vectors/README.md) use some synthetic ids.
  Plain id fields preserve their bytes. Signing keys and link hosts must
  parse as curve points. Stage 2 must validate registration ids, membership,
  invite selection, proof validity, tasks and wallet ownership before use.
- Draft 0.1 requires a version byte of 2 and normal address indices below
  2³¹. Both checks are stricter than Frostsnap at `6d2173fd`.

## Coverage by section

| Section | Status | Scope |
| --- | --- | --- |
| 1. Overview | Covered | The four channel scopes select keys, lifetimes and inner kinds. |
| 2. Channels | Covered | Random and derived secrets, host binding, application polynomial and access structure id. |
| 3. Links | Covered | Exact prefixes, validated hosts, creation pins and lower-case emission. |
| 4. Transport | Covered | Filter, signed envelopes, expiration and NIP-44 v2. Relay delivery waits for stage 2. |
| 5. Inner events | Covered | Verification, dispatch, tags, payloads, extensions, profiles and creation checks. Replay and publication timing wait for stage 2. |
| 6. Keygen | Stage 2 | The wire types and encrypted invites are covered. Lobby selection, devices and DKG rounds remain. |
| 7. Signing | Stage 2 | The wire types, creation checks, chat and addresses are covered. Task authorization, nonce storage, blinding, session ids and signing rounds remain. |
| 8. Recovery | Stage 2 | Metadata, posts and references are covered. The pool, search and newest Finish rule remain. |
| 9. Other manufacturers | Covered | Optional labels on Register and Share. The signer announcement supplies the fields in stage 2. |
| 10. History | Stage 2 | Relay reads, retries, replay, deduplication and persistence. |
| 11. Security | Stage 2 | Input bounds, signature checks and secret redaction are covered. Sealed storage, signer checks and protocol guarantees remain. |
| 12. Compatibility | Stage 2 | The draft's stricter checks are covered. Live Frostsnap interoperability remains. |
| 13. Open questions | Not planned | No speculative wire changes. Secret redaction and the two receiver checks apply now. |
| 14. Vectors | Covered | All channel, link, message and profile cases. |

## Tests

The crate reads the repository vectors in place. It compares decoded fields,
bytes consumed, re-encoded bytes and Base64. The public NIP-44 v2 fixture is
[`nip44.vectors.json`](../../wallet/crates/ofw-nostr/tests/nip44.vectors.json),
SHA-256 `269ed0f69e4c192512cc779e78c555090cebc7c785b609e338a62afc3ce25040`.
Local tests cover tampering, entropy failures, sizes, owner checks, signer
extensions, the derived channel for the published polynomial, wiping during
unwind and decode failures, and the Bitcoin and Nostr task layouts that lack upstream vectors.
The [fuzz workspace](../../wallet-tools/fuzz/README.md#targets) has
`nostr_link`, `nostr_outer` and `nostr_message`.
