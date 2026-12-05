# Vectors

These files hold the wire vectors of the [Nostr Coordination Protocol](../nostr-coordination.md).
Frostsnap's tests in [frostsnap#707](https://github.com/frostsnap/frostsnap/pull/707), at commit
`3b9075b3`, pin the bytes. Each vector's `hex`, each pinned channel key and each link comes from
those tests. Each vector names the Frostsnap test that pins the vector. The decoded `value` fields
and the signing channel's `channel_secret` hold derived data, as [Format](#format) explains. Every
vector also holds against Frostsnap's code in
[frostsnap#719](https://github.com/frostsnap/frostsnap/pull/719) at commit `6d2173fd`.

| File | Contents |
| ---- | -------- |
| [`messages.json`](messages.json) | 33 bincode encodings, covering every message type and the types its fields hold |
| [`channels.json`](channels.json) | The keys of a signing channel and of two lobbies, four links to parse, and seven links to reject |
| [`profiles.json`](profiles.json) | The JSON of a public key and of two profiles |

## Format

Each file is a JSON object. Its `source` field names the vectors' repository, pull request and
commit.

### Messages

`messages.json` holds a `vectors` array, and each vector has these fields.

| Field | Meaning |
| ----- | ------- |
| `name` | The type and, for an enum, the variant, such as `KeygenLobbyMessage::StartKeygen` |
| `type` | The type's name, as the spec names the type |
| `kind` | The inner event kind that carries the value, for a value that travels as an event's content |
| `value` | The decoded value, in the notation below |
| `hex` | The value's bincode bytes, in the encoding of [section 5](../nostr-coordination.md#encoding) |
| `content` | The Base64 of `hex`, which is the inner event's `content`, present only for a vector with a `kind` |
| `source` | The Frostsnap file and test that pin the bytes |

#### Notation

- A fixed-size byte string is lower-case hex. Public keys, event ids, device ids, points, scalars,
  binonces (two 33-byte points joined into 66 bytes), randomness and session hashes all use hex.
- A `Vec<u8>`, such as an invite's `ciphertext`, is hex too. Its length prefix is in `hex` only.
- A `ShareIndex` is a JSON number.
- A string, an integer and a `bool` are the matching JSON values. `Option` is `null` or the value.
- A struct is an object with one entry per field of its encoding, in the declared field order. The
  `third_party` field of `DeviceRegistration` and `SharePost` travels in an extension, so no value
  holds the field.
- An enum variant with no fields is the variant's name as a string, such as `"Presence"`. A variant
  with fields is an object with one entry, from the variant's name to its fields, such as
  `{"Share": {…}}` or `{"Ack": "cccc…"}`.
- A `KeyPurpose` is `"Test"`, `"Nostr"` or `{"Bitcoin": "<network>"}`, where the network is
  `Bitcoin`, `Testnet`, `Testnet4`, `Signet` or `Regtest`.

The `Input` and `Certification` keygen payloads come from a seeded random number generator. Their
values are therefore the pinned bytes, decoded with the layout in
[section 6](../nostr-coordination.md#subchannel). The other values are the inputs written in
Frostsnap's tests. Frostsnap's fixtures use the points `k·G` for small `k`. The
`ChannelInitData`'s root key uses `42·G` and `7·G`, and the `Offer`'s binonce uses `10·G` and
`11·G`.

### Channels

`channels.json` holds four fields.

- **`signing_channel`.** It holds an access structure id with the channel secret, `channel_id` and
  `shared_secret` that derive from the id ([section 2](../nostr-coordination.md#2-channels)).
  Frostsnap's test pins `channel_id` and `shared_secret`. No test pins the channel secret, so
  that value serves as a reference.
- **`lobbies`.** Each entry holds a lobby's channel secret and host key with the `channel_id` and
  `shared_secret` they derive.
- **`links`.** Each entry holds a link with the secret and the host key or creation event id that
  the link carries. A parser MUST accept each link, and an emitter given the same parts MUST write
  the link in lower case.
- **`rejected_links`.** Each entry holds a link that a parser MUST reject, and the reason. Where
  the entry has a `parser` field, that field names the parser to try, `keygen` or `channel`.
  Otherwise the link's own scheme names the parser.

### Profiles

`profiles.json` holds a `vectors` array. Each vector gives a type and the exact JSON that
Frostsnap's serializer writes for the value.

## Checks

An implementation passes the vectors when it passes all five checks.

1. For each message vector, it decodes `hex` as `type`, uses every byte, and gets `value`. It then
   encodes `value` and gets `hex` back.
2. For each message vector with a `kind`, it Base64-encodes the bytes and gets `content`. A
   receiver's decoder reads `content` the same way.
3. For each channel vector, it derives `channel_id` and `shared_secret` from the inputs.
4. For each link, it parses the link into its parts and writes the parts back as the lower-case
   link. It rejects every link in `rejected_links`.
5. For each profile vector, it writes the JSON byte for byte and reads it back to the same value.

A decoder that leaves bytes over, or that accepts a rejected link, fails the check.

## Gaps

The vectors don't pin these items:

- a Bitcoin or Nostr sign task
- a full DKG transcript
- a `GroupSignReq` or its session id
- an encrypted outer event
- the signer-kind extension

[Section 9](../nostr-coordination.md#9-signers-from-other-manufacturers) of the spec gives the
extension's bytes after the `Register` and `Share` vectors.
[Section 13](../nostr-coordination.md#13-open-questions) lists the vectors that the protocol still
needs.

## Updates

Do these steps after Frostsnap changes a pinned vector:

1. Copy the new hex from Frostsnap's test.
2. Update the value to match.
3. Name the new commit in each file's `source` field and at the top of this page.

A change to a vector changes the wire format, so the change also needs a new draft of the spec.
