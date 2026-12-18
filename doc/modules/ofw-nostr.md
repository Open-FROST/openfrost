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
and padded Base64 and `ofw-json` for parsing and canonical JSON.

Pass a fallible CSPRNG such as `ofw_os::random_bytes` to each send. It must
fill the whole slice on success. An entropy failure stops the operation.
`Identity` holds a Nostr secret in `ofw-secret`. The channel secret, conversation
key, expanded message keys, signing randomness, encoded link and decrypted
NIP-44 buffer also use wiping storage. The crate erases temporary keypairs
with the library's erase call. These measures cannot guarantee erasure of
compiler copies or the internal state of every library.

Keep links, access structure ids, root keys, sign tasks and decrypted events
out of logs. The secret wrappers and events redact debug output. A caller
that requests serialized bytes or JSON gets sensitive data. Parsed fields,
JSON strings and ordinary message vectors can remain in memory after use.

## Use

1. Read a link with `Link::parse_for` when the flow is known. Use `Link::channel`
   to keep the host or creation pin. A local wallet starts with
   `ChannelSecret::signing` and `Scope::Signing(None)`.
2. Construct an `Inner` and pass it to `Channel::sign_inner`. References are
   inner ids. Use `Author::Throwaway` for signing-channel creation. Only a
   generated identity can send a profile. `Channel::seal` wraps the signed
   event under a fresh outer key. Pass the current Unix time in seconds.
3. Use `Channel::receive` to verify both events, decrypt, check the channel
   and interpret the message. For an existing wallet, supply `Wallet::new`
   with its trusted access structure id, purpose and owner expectations.
   Creators use `Owners::Exact`. Other members use `Owners::Known`.
   Without a wallet, signing-channel creation requires a matching pin.
4. A relay reader can parse an `Event`, check `Channel::expiration`, then call
   `Channel::decrypt` and `Channel::read_inner`. Expiration is advisory. A
   relay can sign a new envelope around the same ciphertext. Deduplicate on
   the returned inner id and retain the first accepted creation during replay.

A host's unreadable keygen metadata gives `KeygenCreation(None)`. The host
still establishes the lobby. A recovery leader's unreadable metadata gives
an error. The recovery flow must cancel that lobby. Open an invite only after
checking that the start selected this coordinator. A successful wire decode
doesn't authorize a signer, a transaction or a signing request.

## Bounds and compatibility

- Event JSON has a local limit of 128 KiB, 32,768 values and three container
  levels. The parser requires the seven NIP-01 fields. The outer event needs
  one matching `h` tag and permits one expiration tag.
- Channel sends allow 1 through 65,408 plaintext bytes. Receivers allow the
  full two-byte NIP-44 length through 65,535. They check the 87,472-character
  Base64 cap before decoding, then the 99 to 65,603 raw bytes, version, MAC,
  padding and UTF-8. A channel uses the shared secret directly. An invite uses
  the ECDH conversation key and raw binary plaintext.
- `Wire` implements bincode 2 standard encoding by hand. It caps depth at 24
  and charges encoded bytes and collection elements against a 1 MiB budget.
  It checks counts before allocation. `decode` reports bytes consumed.
  Readers ignore later fields, except the two optional signer extensions.
  Malformed extensions leave the base message intact.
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
| 12. Compatibility | Stage 2 | The draft's two stricter checks are covered. Live Frostsnap interoperability remains. |
| 13. Open questions | Not planned | No speculative wire changes. Secret redaction and the two receiver checks apply now. |
| 14. Vectors | Covered | All channel, link, message and profile cases. |

## Tests

The crate reads the repository vectors in place. It compares decoded fields,
bytes consumed, re-encoded bytes and Base64. The public NIP-44 v2 fixture is
[`nip44.vectors.json`](../../wallet/crates/ofw-nostr/tests/nip44.vectors.json),
SHA-256 `269ed0f69e4c192512cc779e78c555090cebc7c785b609e338a62afc3ce25040`.
Local tests cover tampering, entropy failures, sizes, owner checks, signer
extensions, and the Bitcoin and Nostr task layouts that lack upstream vectors.
The [fuzz workspace](../../wallet-tools/fuzz/README.md#targets) has
`nostr_link`, `nostr_outer` and `nostr_message`.
