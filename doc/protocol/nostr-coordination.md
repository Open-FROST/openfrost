# Nostr Coordination Protocol, Draft 0.1

This protocol lets FROST coordinators in different places run keygen, signing and recovery for one
wallet over Nostr relays. Each person runs their own coordinator, such as the Frostsnap app, with
their own signers on USB. The coordinators carry protocol messages to each other in encrypted Nostr
channels. A signer never speaks Nostr. It talks only to its own coordinator, over the
[Signer Protocol](../protocol.md). This design lets a signer from any manufacturer join a wallet
that people in different places share.

## Status

This document is Draft 0.1 of an open standard for many manufacturers. It describes the protocol
that Frostsnap's coordinator implements, so a Frostsnap app at one site and another coordinator at
another site can share a wallet. [Section 12](#12-compatibility) names the Frostsnap revision it
matches. The wire format isn't frozen yet, and [section 13](#13-open-questions) lists the open
questions.

### History

| Version | Date | Changes |
| ------- | ---- | ------- |
| 0.1 | 2026-12-04 | This is the first draft. It follows Frostsnap's wire spec in frostsnap#715 and the hardened code in frostsnap#719. It includes the newest-Finish rule for recovery, the optional signer-kind extension and the device check at keygen start. |

### Origin

Frostsnap designed this protocol and wrote its first implementation, the `frostsnap_nostr` crate
and the remote parts of `frostsnap_core`, in
[frostsnap#678](https://github.com/frostsnap/frostsnap/pull/678) and
[frostsnap#509](https://github.com/frostsnap/frostsnap/pull/509). Frostsnap releases its code under
the MIT license. OpenFROST wrote this text from Frostsnap's code, from Frostsnap's wire spec in
[frostsnap#715](https://github.com/frostsnap/frostsnap/pull/715) and from the test vectors in
[frostsnap#707](https://github.com/frostsnap/frostsnap/pull/707). The text is OpenFROST's, under the
same MIT license as the rest of this repository.

### Conventions

The key words MUST, MUST NOT, SHOULD and MAY in this document have the meanings that RFC 2119
defines.

- **Coordinator.** A coordinator is a wallet app that speaks this protocol. It runs keygen with its
  own signers, builds transactions, and collects and combines signature shares. It holds no share.
- **Signer.** A signer holds one or more shares of a wallet and talks to one coordinator over USB.
  The protocol calls a signer a device when a coordinator registers the signer for a keygen or
  posts its share for a recovery.
- **Identity.** Each coordinator has a long-term Nostr keypair. Its 32-byte x-only public key names
  the coordinator in every channel, and `0x02 || pubkey` is its 33-byte coordinator id.
- **Member.** A member is a coordinator that holds a channel's secret and takes part in the
  channel.
- **Host.** The host is the coordinator that opens a keygen lobby. The coordinator that opens a
  recovery lobby is the lobby's leader.

`||` joins byte strings. `u8(n)` is one byte and `u32_be(n)` is four big-endian bytes. `ser33` is
the 33-byte compressed SEC1 encoding of a secp256k1 point. Hex on the wire is lower case unless a
rule says otherwise.

The types carry the names of Frostsnap's Rust types, such as `KeygenLobbyMessage`, so a reader can
find each type in Frostsnap's code. `nostr::` means Frostsnap's `frostsnap_nostr` crate and
`core::` means `frostsnap_core`. The encodings follow the versions Frostsnap's `Cargo.lock` pins,
which are `bincode 2.0.1`, `nostr 0.44.8`, `nostr-sdk 0.44.1`, `schnorr_fun 0.13.0`,
`secp256kfun 0.12.1`, `vrf_fun 0.12.1`, `bitcoin 0.32.8` and `rand_chacha 0.3.1`.

## 1. Overview

A wallet's people run three flows, each in its own kind of channel.

- **Keygen.** People meet in a keygen lobby and register their signers. The host picks the
  coordinators and the threshold and starts the keygen. The selected coordinators then run the
  `certpedpop` DKG in a private subchannel. Each signer takes part through its own coordinator.
  Everyone compares the keygen check code at the end.
- **Signing.** Each wallet has one signing channel, derived from the wallet's access structure id.
  Members request signatures there, offer nonces for their signers, send signature shares and
  combine the shares into one signature. The channel also carries group chat and shared receive
  addresses.
- **Recovery.** People who hold shares of a lost wallet post public share images to a recovery
  lobby. The leader picks shares that rebuild the wallet's key, and every member saves the
  recovered wallet.

| Channel | Secret | Keys | Expiration | Link |
| ------- | ------ | ---- | ---------- | ---- |
| Keygen lobby | 16 random bytes | Bound to the host | 24 hours | `frostsnap://keygen/…` |
| Keygen subchannel | 16 random bytes, sent in the start | Secret only | 24 hours | None |
| Signing channel | Derived from the access structure id | Secret only | None | `frostsnap://channel/…` |
| Recovery lobby | 16 random bytes | Bound to the leader | 30 days | `frostsnap://recovery/…` |

Every message is a Nostr event, encrypted under a key that every member of the channel shares
([section 4](#4-transport)). Inside the encryption sits a signed inner event from the sender's
Nostr identity ([section 5](#5-inner-events)).

## 2. Channels

Every channel derives from a 16-byte channel secret (`nostr::ChannelSecret`).

### Derivation

Channel derivation uses one tagged SHA-256 helper.

```text
prefix_hash(prefix, data) = SHA-256(u8(len(prefix)) || prefix_utf8 || data)
```

`len(prefix)` is one unsigned byte. The UTF-8 bytes of `prefix` follow it, and then `data`.

From a channel secret, a member derives two 32-byte values.

```text
channel_id    = prefix_hash("NOSTR_CHANNEL_ID",            channel_secret)
shared_secret = prefix_hash("NOSTR_CHANNEL_SHARED_SECRET", channel_secret)
```

- `channel_id` is the public value that relays index under the `h` tag, written as 64 lowercase hex
  characters.
- `shared_secret` is the symmetric key that encrypts and authenticates every outer event in the
  channel.

A signing channel and a keygen subchannel use these keys. A keygen or recovery lobby binds its host
into its keys instead. The derivation input is the 16-byte secret followed by the host's 32-byte
x-only public key from the link.

```text
channel_id    = prefix_hash("NOSTR_LOBBY_CHANNEL_ID/1",    channel_secret || host_pubkey)
shared_secret = prefix_hash("NOSTR_LOBBY_SHARED_SECRET/1", channel_secret || host_pubkey)
```

A link with a swapped host key leads to a different, empty channel.

### Secrets

A keygen lobby, a keygen subchannel and a recovery lobby each draw 16 fresh bytes from a CSPRNG. A
signing channel derives its secret from the wallet's 32-byte access structure id
(`core::AccessStructureId`). Every member of a wallet thus finds the same channel with no link.

```text
channel_secret = prefix_hash("NOSTR_CHANNEL_SECRET/6", access_structure_id)[0..16]
```

The access structure id hashes the wallet's application polynomial, which is the root polynomial
with only its constant term moved to the application key `m/0`.

```text
I                   = HMAC-SHA512(key = [0x00; 32], data = ser33(root_poly[0]) || u32_be(0))
app_poly            = [root_poly[0] + (int_be(I[0..32]) mod n)·G, root_poly[1], …, root_poly[t-1]]
access_structure_id = SHA-256(u8(19) || "ACCESS_STRUCTURE_ID" || ser33(app_poly[0]) || … || ser33(app_poly[t-1]))
```

The coefficient list has no length prefix. Every wallet finds its signing channel through the
`"NOSTR_CHANNEL_SECRET/6"` tag. A change to the tag disconnects existing wallets from their channel
history, so Frostsnap's code treats the tag as frozen.

`channels.json` in [the vectors](vectors/README.md) pins the derived keys of a signing channel and
of two lobbies.

## 3. Links

A channel secret travels out of band, as a link. The scheme selects the flow, and the second
segment says whom to trust.

| Flow | Link |
| ---- | ---- |
| Keygen lobby | `frostsnap://keygen/<32-hex secret>/<64-hex host pubkey>` |
| Signing channel | `frostsnap://channel/<32-hex secret>/<64-hex creation event id>` |
| Recovery lobby | `frostsnap://recovery/<32-hex secret>/<64-hex leader pubkey>` |

- Emitters write lower-case hex.
- A parser requires the exact lower-case prefix, 32 hex characters, one `/`, 64 hex characters and
  no further text. Hex is case-insensitive.
- A lobby link's public key MUST decode to a valid x-only secp256k1 point.
- Parsers MUST reject a link that carries only the secret, because otherwise anyone could strip the
  second segment.

Keygen, signing and recovery links are 116, 117 and 118 bytes long. Each fits a version 6 QR code
in byte mode at error-correction level L.

### Host-bound links

A lobby link carries the host's or leader's public key, and the lobby's keys bind that key
([section 2](#2-channels)). A joiner accepts only a creation event that the named key signed
([section 5](#creation-events)). Someone who learns the secret and swaps the key lands in a
different channel. That person can't take control of the lobby with a backdated creation event of
their own.

### Pinned links

A signing channel's creation event comes from a throwaway key, so no member vouches for it by
signature. A signing link names the inner id of the creation event that the sender's client
accepted. A joiner who opens the link accepts only that creation event ([section 7](#channel)).

## 4. Transport

### Outer events

Every message on the wire is a standard NIP-01 event that wraps an encrypted inner event.

| Field | Value |
| ----- | ----- |
| `kind` | `4` |
| `pubkey` and `sig` | A fresh random keypair for each outer event, used once |
| `created_at` | The current Unix time in seconds |
| `tags` | `["h", "<channel_id hex>"]`, and an optional NIP-40 `["expiration", "<unix secs>"]` |
| `content` | Standard Base64 (RFC 4648, with `+`, `/` and `=` padding) of the raw NIP-44 v2 payload |

A receiver checks kind 4 and looks for a tag whose first two elements are `h` and the expected
channel id. It ignores unrelated tags and extra elements on a recognized tag. Only the inner
event identifies the author of a message.

Clients subscribe to a channel with this NIP-01 filter.

```json
{ "kinds": [4], "#h": ["<64-char lowercase hex channel_id>"] }
```

### Expiration

Short-lived channels put an `expiration` tag on every outer event, set to the current time plus a
lifetime.

| Channel | Lifetime |
| ------- | -------- |
| Keygen lobby | 24 hours (86,400 s) |
| Keygen subchannel | 24 hours (86,400 s) |
| Recovery lobby | 30 days (2,592,000 s) |
| Signing channel | None, with no `expiration` tag |

Expiration is advisory, and nothing authenticates the tag.

- Relays MAY ignore the tag and keep expired events.
- The tag sits outside the encryption. A relay, or anyone who sees the `h` tag, can copy an outer
  event's `content` into a new outer event. The copy can carry a later expiration or none.
  Receivers accept the copy. The lifetime guarantees neither deletion nor freshness.
- Frostsnap's relay pool drops an event whose expiration has passed as the event arrives from a
  relay. Its replay from the local database doesn't check the tag, so whether an expired event
  replays from the cache depends on the database.

### Encryption

The outer `content` encrypts the UTF-8 JSON of the signed inner event with NIP-44 v2, with one
deliberate difference from peer-to-peer NIP-44.

- The NIP-44 conversation key is the channel's `shared_secret`, used directly. The key
  derivation has no ECDH step and no `HKDF-extract("nip44-v2", …)` step, so every holder of the
  channel secret shares one conversation key.
- The sender then encrypts each message as standard NIP-44 v2, in these steps.
  1. It draws a random 32-byte `nonce`.
  2. It derives 76 bytes of message keys with `HKDF-expand(shared_secret, nonce, 76)`. These are a
     32-byte ChaCha20 key, a 12-byte ChaCha20 nonce and a 32-byte HMAC-SHA256 key.
  3. It pads the plaintext with its 2-byte big-endian length prefix and NIP-44's chunked zero
     padding.
  4. It encrypts the padded plaintext with ChaCha20.
  5. It computes `mac = HMAC-SHA256(hmac_key, nonce || ciphertext)`.
- The raw payload before Base64 is `0x02 || nonce[32] || ciphertext[2 + padded_len] || mac[32]`.
- A sender MUST put the version byte `0x02` first. The MAC doesn't cover the version byte, so
  receivers MUST reject any other value.

### Limits

- A sender's plaintext MUST be 1 to 65,408 bytes long. Frostsnap's `nostr 0.44.8` implements only
  NIP-44's original 2-byte length prefix and sends at most `65_536 - 128` bytes. Its decoder accepts
  any 2-byte length up to 65,535 whose padding and payload size are valid. Binary payloads are
  Base64 inside the inner JSON event, so a bincode payload has room for about 48 KiB.
- A leading `#` signals an unsupported encryption version. Receivers MUST check the length of
  `content` before decoding Base64. The 99 to 65,603 raw bytes require 132 to 87,472 Base64
  characters. Receivers MUST reject invalid Base64 and
  a payload shorter than 99 bytes or longer than 65,603 bytes. They MUST reject a failed HMAC-SHA256
  check, invalid padding and plaintext that isn't UTF-8.

## 5. Inner events

An outer event decrypts to the UTF-8 JSON of a complete, signed NIP-01 event.

### Verification

- A receiver MUST parse the JSON as a NIP-01 event. It MUST check both the event's `id` and its
  BIP-340 signature before it acts on the event. The `id` is the SHA-256 of the canonical
  `[0, pubkey, created_at, kind, tags, content]` array. The receiver drops an inner event that fails
  either check.
- `inner.pubkey` is the sender's long-term Nostr identity. The one exception is a signing channel's
  creation event, which a throwaway key signs. That throwaway author never counts as a member.
- A member processes each inner event once, by inner id, however many outer events carry the inner
  event.

### Kinds

| Kind | Content | `e` tags | Channels |
| ---- | ------- | -------- | -------- |
| `0` | NIP-01 metadata JSON | None | Signing channel and both lobbies |
| `40` | Base64 bincode of the channel's creation data | None | Signing channel and both lobbies |
| `42` | Plain UTF-8 chat text | None, or one for a reply | Signing channel |
| `7800` | Base64 bincode `ReceiveAddressPayload` | None | Signing channel |
| `9001` | Base64 bincode `SigningMessage` | None for `Request`, one for the others | Signing channel |
| `9002` | Base64 bincode `KeygenLobbyMessage` or `KeygenProtocolMessage` | Per message ([section 6](#6-keygen)) | Keygen lobby and keygen subchannel |
| `9003` | Base64 bincode `RecoveryLobbyMessage` | None | Recovery lobby |

Frostsnap's code names the custom kinds `KIND_FROSTSNAP_RECEIVE_ADDRESS` (7800),
`KIND_FROSTSNAP_SIGNING` (9001), `KIND_FROSTSNAP_KEYGEN_LOBBY` and `KIND_FROSTSNAP_KEYGEN_PROTOCOL`
(both 9002), and `KIND_FROSTSNAP_RECOVERY_LOBBY` (9003). Lobbies ignore kind `42`.

### Tags

Messages refer to each other only by inner event id, never by an outer event's id. A reference is a
plain NIP-10 `e` tag, `["e", "<64-char lowercase hex inner id>"]`, with no relay hint or marker.
Emitters MUST send exactly the `e` tags in the table above and in each message's description.

- For a message that takes one reference, a receiver reads only the first `e` tag. It drops the
  reference when that tag isn't a valid event id.
- A `StartKeygen` takes 1 to 64 `e` tags. A receiver rejects the start when any `e` tag lacks its
  id or holds an invalid id.

### Encoding

All binary payloads use bincode 2's standard configuration with a limit of `1 << 20` bytes. Kinds
`40`, `7800`, `9001`, `9002` and `9003` carry these payloads. Standard Base64 wraps each encoded
payload.

- Integers are little-endian varints. An unsigned integer up to 250 takes 1 byte, and a larger value
  takes a marker byte (`251`, `252` or `253`) followed by a 2-, 4- or 8-byte little-endian `u16`,
  `u32` or `u64`. The encoder first zigzag-encodes a signed integer, as
  `(n << 1) ^ (n >> (bits - 1))`, and then writes the result as an unsigned varint. Use the shortest
  width, with marker 251 starting at 251, 252 at 65,536 and 253 at 4,294,967,296. This also applies
  to discriminants and lengths.
- Each enum value starts with its 0-based variant index as a varint. `Vec<T>` and `String` start
  with their element or UTF-8 byte count as a varint. `Option<T>` is `0x00` for `None`, and `0x01`
  followed by `T` for `Some(T)`. `bool` is `0x00` or `0x01`. `BTreeSet<T>` is a count followed by
  the elements in ascending order.
- Fixed-size arrays and structs carry no length prefix, and a struct's fields follow in their
  declared order.
- The limit counts bytes read and the memory that bincode's own collections claim. Fields that pass
  through serde, such as `WireSignTask::Nostr` and parts of `TransactionTemplate`, don't count their
  sequences against the limit. Those collections need limits of their own.

| Type | Encoding |
| ---- | -------- |
| `PublicKey` | 32 bytes, an x-only secp256k1 key. JSON uses 64 lowercase hex characters. See [section 7](#channel) for roster keys. |
| `EventId`, `WireEventId` | 32 bytes. |
| `DeviceId` | 33 bytes, a compressed secp256k1 point. A coordinator's id is `0x02 \|\| xonly_pubkey`. |
| `ShareIndex` | A 32-byte big-endian non-zero scalar. Index 0 has no encoding. |
| `Point` that may be zero | 33 bytes, compressed (`0x02` or `0x03` followed by `x`), or 33 zero bytes for the point at infinity. |
| `SharedKey` | A varint coefficient count (the threshold) followed by that many 33-byte points. The count MUST be at least 1, and the first coefficient MUST NOT be zero. |
| `ShareImage` | A `ShareIndex` followed by a 33-byte point that may be zero. |
| `binonce::Nonce` | 66 bytes, two non-zero compressed points `[R_1, R_2]`. |
| `binonce::Nonce<Zero>` | 66 bytes, two compressed points that may be zero. |
| `SignatureShare` | A 32-byte big-endian scalar that may be zero. |
| `RemoteSignRandomness`, `SessionHash` | 32 bytes. |
| `KeyPurpose` | `0x00` is `Test`. `0x01 <net>` is `Bitcoin`, where `<net>` is `0x00` Bitcoin, `0x01` Testnet, `0x02` Testnet4, `0x03` Signet or `0x04` Regtest. `0x02` is `Nostr`. |
| `DeviceKind` | `0x00` is `Frostsnap` and `0x01` is `AppKey`. |

### Extensions

A receiver decodes one value from the payload and ignores any bytes after the value. That rule lets
a message grow without breaking older members. A newer member writes extra fields in an extension
after the message's own bytes. An older member stops at the end of the message and never reads the
extension.

Encoders MUST NOT write bytes after a message, except an extension that this document defines.
Draft 0.1 defines one extension, for `Register` and `Share`
([section 9](#9-signers-from-other-manufacturers)). A receiver MUST ignore an extension that doesn't
decode, or that doesn't fit the message, and still act on the message. Only the enclosing event
provides a boundary for these optional fields. A discarded extension consumes no message bytes.

### Profiles

A coordinator's identity has one of two modes.

- **Imported.** The user brought a Nostr key that already has a public kind-0 profile on public
  relays. The client MUST NOT publish an encrypted kind-0 event inside any channel. Peers fetch the
  public profile from relays.
- **Generated.** The app made the key, and the key has no public profile. The client publishes an
  encrypted kind-0 inner event after its local database replay finishes
  ([section 10](#10-history)). The event's `content` is the profile's NIP-01 metadata JSON. The
  client doesn't publish the event when that replay already holds the same profile from this
  author. The JSON has no `pubkey` field, because the author comes from `inner.pubkey`. The inner
  event carries the current time as its `created_at`.

A receiver treats JSON null like an absent optional field. If in-channel metadata includes a
`pubkey`, the receiver ignores it and uses the verified author.

An in-channel kind-0 event always wins over a profile fetched from public relays. Among several
in-channel kind-0 events from one author, the one with the strictly greater `created_at` wins.

### Creation events

Every channel but the keygen subchannel has a kind-40 creation event. A member checks each kind-40
inner event and ignores one that fails the check.

- A keygen or recovery lobby accepts only a kind-40 whose `inner.pubkey` is the host or leader key
  in the link.
- A signing channel applies the rules in [section 7](#channel).

A member keeps the first creation event it accepts, and never swaps that event for a later accepted
event. A member processes each batch of history oldest first, and in one second the higher outer
event id comes first ([section 10](#reads)). Members that read the same history in one batch keep
the same oldest accepted event.

A member keeps the first accepted creation event it processes in each of these cases, so two
members can keep different accepted events.

- The member finds a creation event in its local database.
- The member reads the relays in more than one batch.
- The member gets the creation event live.

## 6. Keygen

Remote keygen runs in two channels. People meet in a keygen lobby, register their signers and agree
on who takes part. The selected coordinators then run the `certpedpop` DKG in a private keygen
subchannel.

### Lobby

1. The host draws a random 16-byte secret and shares the link
   `frostsnap://keygen/<secret>/<host pubkey>`. It derives the lobby keys bound to its own key. It
   then publishes a kind-40 creation event that its own identity signs and that carries
   `LobbyChannelMetadata`.

   ```rust
   pub struct LobbyChannelMetadata {
       pub key_name: String,
       pub purpose: KeyPurpose,
   }
   ```

   A joiner that gets the creation event takes the host as the lobby's initiator, records
   `key_name` and `purpose`, and lists the host as joining. The joiner takes the host as the
   initiator even when the metadata doesn't decode. That lobby can never start a keygen, because
   every start needs the name and purpose (check 4 in [Start](#start)).
2. A joiner opens the lobby and sends `Presence`, so the others list the joiner too.

A member sends no lobby message until its replay of the lobby's history is complete
([section 10](#10-history)). Each member's lobby messages carry strictly rising `created_at`
values, at least a second apart. The stamps continue past the member's own messages in the history.
A member's newest message thus sorts last, even after the member reopens the lobby. A member that
leaves at once first stops its automatic `Presence`, or waits for the `Presence` to go out, so its
`Leave` comes last.

### Messages

Keygen lobby messages are inner kind `9002`.

```rust
pub enum KeygenLobbyMessage {
    Presence,                                                       // 0x00, no e tags
    Register { devices: Vec<DeviceRegistration> },                  // 0x01, no e tags
    StartKeygen { invites: Vec<SubchannelInvite>, threshold: u16 }, // 0x02, e tags name Registers
    Leave,                                                          // 0x03, no e tags
    CancelLobby,                                                    // 0x04, no e tags
    AckKeygen,                                                      // 0x05, e tag names the start
}

pub struct DeviceRegistration {
    pub device_id: DeviceId,  // 33 bytes
    pub name: String,
    pub kind: DeviceKind,     // 0x00 Frostsnap or 0x01 AppKey
}

pub struct SubchannelInvite {
    pub recipient: DeviceId,  // 0x02 || recipient's x-only pubkey
    pub ciphertext: Vec<u8>,  // raw NIP-44 v2 bytes, 99 bytes for a 16-byte secret
}
```

A `Register` can carry an extension that names each device's manufacturer and model
([section 9](#9-signers-from-other-manufacturers)).

### Membership

A member's place in the lobby comes from its latest `Presence`, `Register` and `Leave`, so every
delivery order gives the same lobby.

- **`Presence`.** The lobby lists an unknown sender as joining. A member who registered stays
  registered. A `Presence` counts only when it's newer than the author's latest `Leave`.
- **`Register`.** The lobby takes the sender's devices and marks the sender ready. A member's
  `Register` with the newest `created_at` wins, and the lower event id wins a tie in one second.
  Each `device_id` MUST be a valid compressed secp256k1 point, distinct within the registration and
  distinct from the sender's own coordinator id. A `Register` that arrives before any keygen
  resolves retries the earliest held `StartKeygen` that names it, by `(created_at, event id)`. The
  lobby considers only the initiator's starts.
- **`Leave`.** The lobby removes the author. A `Leave` from the same second as the author's
  `Presence` or `Register`, or later, wins. A `Leave` cancels the lobby when the start has resolved
  and selected the author. A `Leave` older than the author's `Register` doesn't count.
- **`CancelLobby`.** Only the initiator can cancel, and the lobby ignores a `CancelLobby` from
  anyone else. A cancel is terminal, and a cancelled lobby MUST ignore every later lobby message.

### Start

The host picks an ordered list of coordinators, each with the devices from its `Register`, and a
threshold. It draws a fresh 16-byte `protocol_secret` and encrypts the secret separately for each
selected coordinator. Each encryption uses standard NIP-44 v2 ECDH between the host's key and the
coordinator's key.

```text
shared_x         = x-coordinate of host_secret_key · lift_x(recipient_pubkey)   (32 bytes, unhashed)
conversation_key = HKDF-extract(salt = "nip44-v2", ikm = shared_x)
ciphertext       = nip44_v2_encrypt(conversation_key, protocol_secret)
```

`SubchannelInvite.ciphertext` holds the raw 99-byte payload,
`0x02 || nonce[32] || ciphertext[34] || mac[32]`, with no Base64, because it travels inside bincode.

The `StartKeygen` carries one `e` tag per selected coordinator, in order, and each tag names that
coordinator's `Register`. The devices of each named `Register`, joined in `e`-tag order, form the
device order. Share indices `1, 2, …, n` follow that order, and every coordinator MUST agree on the
order, or the DKG won't converge.

A receiver MUST apply these checks to a `StartKeygen`.

1. The lobby MUST NOT be cancelled.
2. The author MUST be the initiator. A start that arrives before the creation event waits, and the
   creation event's arrival retries the start. A start or `CancelLobby` whose `created_at` isn't
   newer than the creation event's comes from another lobby with the same host. The lobby ignores
   the message.
3. The first start that resolves wins. A host that reopens the lobby sends its earlier start again
   and refuses to start with another selection or threshold. Members cancel the lobby in any
   delivery order when the host signed two different `StartKeygen` events, valid or not. The cancel
   reason is that the host equivocated. Keep the verified id, author and time of a decoded start
   even if its references fail check 5.
4. `key_name` and `purpose` MUST already be known from the creation event.
5. The start MUST carry 1 to 64 valid `e` tags.
6. The start resolves only once every named `Register` is present. A receiver queries the relays
   for the missing ones in one lookup. The start waits while a named `Register` is still missing.
   After an incomplete lookup, Frostsnap looks again after waits of 5, 10, 20 and 40 seconds. Every
   named event MUST decode as a `Register` from a distinct author. Together, the coordinator ids and
   the selected device ids MUST be valid compressed points with no duplicates.
7. The threshold MUST satisfy `1 <= threshold <= number of selected devices`.

A start also cancels the lobby when it selects a member whose `Leave` is from the same second as
the member's named `Register` or later.

**Keygen id.** `core::KeygenId` is the first 16 bytes of the `StartKeygen`'s inner event id. Honest
starts never collide. An author who grinds their own events can collide a 16-byte prefix with about
2^64 work, so the keygen id isn't unique across channels.

**Invites.** A receiver MUST check that the start selected its own key before it decrypts an
invite or joins the keygen. It finds the invite whose `recipient` is `0x02 || own x-only pubkey`
and derives the ECDH conversation key with the start's author. It then decrypts `ciphertext`,
checks that the plaintext is 16 bytes, and derives the subchannel's keys from the plaintext as a
channel secret.
A member that the start didn't select still records the start, so its user sees that the keygen
began without the member. That member MUST NOT join the keygen.

**Acks.** A selected member accepts the start with `AckKeygen`, whose one `e` tag names the
`StartKeygen`. The host's start counts as the host's ack. The lobby ignores acks from unselected
members and acks whose first `e` tag names another start. It counts acks that arrived before the
start resolved. The members that joined the keygen begin the DKG after every selected member acks.

### Subchannel

Selected coordinators open the private subchannel derived from `protocol_secret`. The subchannel
has no creation event and no profiles.

Every subchannel message is inner kind `9002`, MUST carry one `e` tag naming the `StartKeygen`'s
inner id, and carries a `KeygenProtocolMessage`.

```rust
pub struct KeygenProtocolMessage {
    pub from: DeviceId,
    pub payload: RemoteKeygenPayload,
}

pub enum RemoteKeygenPayload {
    Input(certpedpop::KeygenInput),           // 0x00
    Certification(vrf_cert::CertVrfProof),    // 0x01
    Ack(SessionHash),                         // 0x02, 32 bytes
}
```

The DKG payloads use the `schnorr_fun 0.13.0` and `vrf_fun 0.12.1` encodings.

```text
KeygenInput  = com:              Vec<Point>   // the contributor's t commitments, 33 bytes each
               pop:              [u8; 64]     // proof-of-possession signature on com[0]
               encrypted_shares: Vec<Scalar>  // one 32-byte scalar per receiver, in share-index order
               encryption_nonce: Point        // 33 bytes
CertVrfProof = gamma:            Point        // 33 bytes
               challenge:        [u8; 32]
               response:         Scalar       // 32 bytes, may be zero
```

The rules for aggregation, the proof of possession, share encryption and the VRF certificate come
from `certpedpop` in `schnorr_fun 0.13.0`, and this document doesn't restate those rules.

A receiver MUST drop a subchannel message unless all three conditions hold.

1. Its `e` tag names the `StartKeygen`.
2. Its author is one of the selected coordinators.
3. `from` is that coordinator's own id, `0x02 || inner.pubkey`, or one of the devices that
   coordinator registered in the start.

### Rounds

Each selected coordinator joins `certpedpop` as an auxiliary contributor with its Nostr keypair,
whose public key is `0x02 || xonly_pubkey`. The coordinator negates its secret scalar when `nsec·G`
has an odd y, so its proofs verify against that even key. Each registered device joins as a share
receiver, in the device order.

1. **Inputs.** Each coordinator sends `Keygen::Begin` to its own signers over USB, sends its own
   `Input`, and relays each of its signers' keygen responses as an `Input`. It ignores a second
   input from the same party.
2. **Certificates.** After all `coordinators + devices` inputs arrive, each coordinator
   aggregates them with the `frost-v0` fingerprint (18 bits a coefficient, 36 bits in all) and
   computes its VRF certificate with `VrfCertScheme<Sha256>("cert-vrf-v0")`. It asks its own signers
   to certify, sends its own `Certification`, and relays its signers' certifications.
3. **Acks.** After every VRF proof verifies, each coordinator derives the 32-byte session hash with
   `certified_keygen.vrf_security_check(Sha256::default().ds("frost-dkg-security-check"))`. It
   sends `Keygen::Check` to its signers and shows the hash's check code to its user. It relays each
   signer's ack as `Ack(session_hash)`. An ack with another session hash, or from an unknown device,
   aborts the keygen.
4. **Finish.** After every device acks, each coordinator saves the wallet with only its own signers
   in its share map. It then tells its signers to save their shares.

A message for a later phase waits in a buffer and replays once the phase changes. A coordinator
keeps the rest of the buffer at a phase change and skips a buffered message that fails. It buffers
only a bounded number of messages, from parties it knows. Frostsnap keeps two early messages for
each sender and kind.

A coordinator aborts its part of the keygen at once when a selected device that it registered
isn't connected to it as the keygen begins. Such a device would never send its `Input`, so
the keygen would wait for the device forever. The coordinator then runs its usual cleanup for a
signer unplugged during a keygen, which cancels the keygen on its own signers.

### Check

Each person compares the check code on their signers with the code in their coordinator. People in
different places SHOULD also compare the code with each other out of band, such as by phone. Only
that comparison shows that a hijacked host didn't split them into separate keygens.

## 7. Signing

A wallet's signing channel lasts as long as the wallet, derives from the wallet's access structure
id, and sets no expiration. It carries the channel's creation data, chat, shared receive addresses
and signing rounds.

### Channel

The creation event carries `ChannelInitData`.

```rust
pub struct ChannelInitData {
    pub key_name: String,
    pub purpose: KeyPurpose,
    pub root_shared_key: SharedKey,
    pub participants: Vec<ParticipantShares>,
}

pub struct ParticipantShares {
    pub pubkey: PublicKey,
    pub share_indices: Vec<ShareIndex>,
}
```

A member encodes `ChannelInitData` in a kind-40 inner event that a fresh throwaway key signs. A
receiver MUST decode `ChannelInitData` and MUST check these rules.

- The access structure id of `root_shared_key` equals the wallet's, and `purpose` equals the
  wallet's purpose.
- Every `ShareIndex` fits in `1..=u32::MAX`.
- The receiver treats `ParticipantShares.pubkey` as 32 opaque bytes. It does not require the
  roster entry to encode a curve point.
- No `ShareIndex` and no `pubkey` appears twice.

A member that publishes its own creation data accepts only a creation event that gives the same
share indices to the same keys. Display fields such as `key_name` may differ, so two creators of one
wallet keep the same oldest event. A creator refuses to publish data that names a share index or a
key twice, since every member would ignore that event. Any other member requires the event to give
every share index in the member's saved owner list to the same key. It ignores an event that gives
one of those indices to another key. The event may name indices that the saved list lacks.

A member that joins from a signing link accepts only the creation event whose inner id the link
pins. A member builds the links it shares from the creation event it accepted.

A member holds up to 256 signing events until the creation event arrives, so the owner list is
complete before the member takes any offer.

### Chat

Inner kind `42` carries plain UTF-8 text in `content`, with no bincode or Base64. It carries an
optional single `e` tag that names the message it answers.

### Addresses

```rust
pub struct ReceiveAddressPayload {
    pub derivation_index: u32,
    pub memo: String,
}
```

A member shares a receive address with kind `7800`, with no `e` tags. The payload holds only the
external-keychain index in the default Bitcoin account, `m/0/0/0/0/0/<index>`, and a memo. The index
MUST be below `2^31`, a normal BIP32 index. Receivers derive the address from their own wallet
descriptor, so a peer can't insert an address of its own choice. Frostsnap's receiver doesn't check
the bound yet ([section 12](#12-compatibility)).

### Messages

Signing messages are inner kind `9001`.

```rust
pub enum SigningMessage {
    Request {                                    // 0x00, no e tags
        sign_task: WireSignTask,
        message: String,
        randomness: RemoteSignRandomness,
    },
    Offer {                                      // 0x01, e tag names the request
        binonces: Vec<ParticipantBinonces>,
    },
    Partial {                                    // 0x02, e tag names the request
        offer_subset: Vec<WireEventId>,
        signature_shares: ParticipantSignatureShares,
    },
    Cancel,                                      // 0x03, e tag names the request
}

pub struct ParticipantBinonces {
    pub share_index: ShareIndex,
    pub binonces: Vec<binonce::Nonce>,           // one per signature
}

pub struct ParticipantSignatureShares {
    pub share_index: ShareIndex,
    pub signature_shares: Vec<SignatureShare>,   // one per signature
}

pub struct RemoteSignRandomness(pub [u8; 32]);
```

A member applies its own signing message locally only after at least one relay accepts the event.

### Request

Any member may publish a `Request`.

- `sign_task` is a `WireSignTask`.
  - `0x00 Test { message: String }` works with any purpose. It signs under the x-only key of
    `m/0/1`, the application key's child at tweak kind 1, with no further tweak. The signed message
    is `"frostsnap-test"` zero-padded to 33 bytes, followed by the UTF-8 bytes of `message`.
  - `0x01 Nostr { event: UnsignedEvent }` requires the `Nostr` purpose. It passes through serde,
    and its layout follows the list.
  - `0x02 BitcoinTransaction(TransactionTemplate)` requires a `Bitcoin` purpose, and its layout
    follows the list.
- `message` is a note for people, shown in chat.
- `randomness` is 32 random bytes, and the requester MUST draw them fresh for each request.
  Coordinators share `randomness` in the channel and MUST NOT send it to a signer. It blinds the
  final nonce against someone who sees only the signature ([section 11](#guarantees)).

**Keys.** Each task signs under a key that non-hardened BIP32 steps derive from the wallet's
application key `m/0`. Frostsnap's
[key derivation design](https://github.com/frostsnap/frostsnap/blob/master/docs/key-derivation-design.md)
defines the key tree. The root key's chain code is 32 zero bytes. A `Test` task signs under the
x-only key of `m/0/1`, and a `Nostr` task under the x-only key of `m/0/2`. Each of the wallet's own
inputs in a Bitcoin task signs under
`m/0/0/<account kind>/<account index>/<keychain>/<address index>`, from the input's `bip32_path`.
The input's key takes a BIP-341 key-path tweak with no script tree.

**Nostr task.** `UnsignedEvent` encodes its fields in this order.

```text
id:         String            // varint length + UTF-8, the hex event id
pubkey:     [u8; 32]          // x-only, no length prefix
created_at: i64               // zigzag varint
kind:       u64               // varint
tags:       Vec<Vec<String>>
content:    String
hash_bytes: Vec<u8>           // varint length + bytes, the 32-byte event hash that gets signed
```

The id is 64 lowercase hex characters and the public key must be a valid x-only secp256k1 point.
Checking their representation does not establish that the hash matches the event or the wallet
controls the key. The signing flow must check both before approval.

**Bitcoin task.** `TransactionTemplate<Unscoped>` encodes its `scope` as zero bytes and then these
fields.

```text
version:   i32 (serde)        // zigzag varint, so version 2 is 0x04
lock_time: u32 (serde)        // the consensus value as a varint
inputs:    Vec<Input>
outputs:   Vec<Output>

Input            = outpoint: 0x20 || txid[32] || vout varint   // serde, txid in internal byte order
                   value:    u64 varint                         // satoshis
                   owner:    SpkOwner
                   sequence: u32 varint (serde)
Output           = value: u64 varint, owner: SpkOwner
SpkOwner         = 0x00 Foreign(script: varint length || bytes)
                 | 0x01 Local { master_appkey: [u8; 65], bip32_path: BitcoinBip32Path }
BitcoinBip32Path = account kind (0x00 Segwitv1), account index varint,
                   keychain (0x00 External | 0x01 Internal), address index varint
```

The txid's internal byte order is the reverse of the hex that block explorers show.
`master_appkey` is the application key's 33-byte point followed by its 32-byte chain code, and the
decoder rejects an invalid point. Both path indices MUST be below `2^31`.

Every receiver checks the task before it records the request. The check first treats every `Local`
owner whose `master_appkey` isn't the wallet's as `Foreign`. It then refuses a Bitcoin task in each
of these cases.

- An owned output uses an account other than the default.
- An owned output uses an address index of 200,000 or more.
- The task's inputs include none of the wallet's.
- The task's inputs total less than its outputs.

The task's items to sign are the BIP-341 key-path sighashes (`SIGHASH_DEFAULT`) of the wallet's own
inputs, and each sighash covers every input's prevout. A receiver drops an invalid request. An
offer, partial or cancel that arrives before its request waits for the request.

### Offer

A coordinator that wants to sign reserves nonces for each of its signers that takes part. It picks
a nonce stream that no other session holds, reserves one binonce per signature, and saves the
reservation. A repeat reservation for the same request and signer returns the same binonces.

The coordinator publishes one `Offer` with one `ParticipantBinonces` for each of its signers, and
one `e` tag naming the request. A receiver runs these checks on each offer, in this order, before
it takes the offer.

1. An offer whose request hasn't arrived waits for the request.
2. The receiver drops an offer for an already confirmed or cancelled round.
3. `binonces` MUST NOT be empty, and each entry MUST hold one binonce per signature.
4. No `share_index` may repeat within the offer.
5. No `share_index` may belong to another key in the owner list from the creation event and the
   member's saved list. An index that the owner list lacks stays open to any member.
6. No `share_index` may already belong to an earlier offer for this request, and the earlier offer
   keeps the index.

### Selection

Each client picks the signing subset with a timer. This rule is provisional
([section 13](#13-open-questions)).

- Every accepted offer starts or resets the request's settling timer of 4,000 ms.
- After the timer ends with no new offer, the client counts the offered shares across all offers.
  Below the threshold, the round stays open. At the threshold or above, the client sorts the offers
  by `(created_at, inner event id)` and compares the ids byte by byte. It takes whole offers in that
  order while it holds fewer shares than the threshold. A whole offer can take the count past the
  threshold. The client then confirms the round.

### Blinding

All coordinators derive the same blinded aggregate nonces and the same session id from
`(sign_task, access_structure_id, selected binonces, randomness)`, in any order of the offers.

1. Sort the selected `ParticipantBinonces` by `share_index`, ascending.
2. Encode the sorted list with bincode's standard configuration.
3. For each sign item `i` in `0..n_signatures`, derive a blinding scalar and add its point to the
   first component of the aggregate nonce.

   ```text
   seed          = SHA-256("frostsnap/remote-sign-randomness" || randomness[32] || u32_be(i) || sorted_binonces_bincode)
   stream        = the ChaCha20 keystream (RFC 8439 block function) with key = seed, block counter 0
                   and an all-zero nonce, as rand_chacha 0.3.1's ChaCha20Rng::from_seed produces
   blinding      = int_be(stream[0..32]) mod n
   agg_nonces[i] = [ΣR_1 + blinding·G, ΣR_2]
   ```

4. Build `GroupSignReq { parties, agg_nonces, sign_task, access_structure_id }`, encoded in that
   field order. `parties` is a `BTreeSet<ShareIndex>`, `agg_nonces` is a `Vec<Nonce<Zero>>`,
   `sign_task` is the `WireSignTask`, and `access_structure_id` is 32 bytes.
5. The session id is `SHA-256(bincode(GroupSignReq))`.

The signing rounds use `schnorr_fun 0.13.0`'s FROST, from the paper "Practical Schnorr Threshold
Signatures Without the Algebraic Group Model". It isn't RFC 9591 FROST and isn't compatible with
other FROST libraries such as secp256k1-zkp. A second implementation has to reproduce the crate's
binding coefficient and nonce negation.

### Partial

For each of its signers in the confirmed subset, the coordinator builds the blinded signing
session and asks the signer to sign. A signer signs only when the confirmed set holds its own
reserved binonces. The coordinator publishes one `Partial` per signer, with one `e` tag naming the
request.

- `offer_subset` holds the inner event ids of the offers whose binonces went into this signer's
  session.
- `signature_shares` holds the signer's share index and one signature share per sign item.

A receiver records a partial only after these checks.

- It rejects an empty `offer_subset` and an id that repeats in the subset.
- A partial whose request or named offers haven't arrived waits for the first missing event.
- It rejects a partial unless one of the named offers comes from the partial's author and carries
  the partial's share index.
- The receiver takes the binonces from the named offers and derives the session id by the steps in
  [Blinding](#blinding).
- It doesn't check whether the round is confirmed or cancelled, or whether the named offers are
  the subset it selected. It doesn't check the shares or whether those offers reach the threshold.
  The combiner checks every share.

### Combine

Any member that holds signature shares for every share index in the selected offers can combine the
shares. The combiner checks that the share indices match the selected binonces exactly, with no
repeats. It checks that the indices number at least the threshold and that each holds one share
per sign item. It verifies every share against its tweaked verification share, combines the shares,
and checks that every resulting 64-byte BIP-340 signature verifies.

### Cancel

`Cancel` has one `e` tag naming the request, and no fields after its variant index.

- A cancel that arrives before its request waits for the request.
- Its author MUST be the request's author, and receivers drop a cancel from anyone else.
- A round that is still collecting offers ends. Members also see a cancel for a confirmed round, so
  their signers can stop.
- A cancel frees the request's open reservations without spending their nonces, so the next offer
  from the same stream repeats the same binonces ([section 11](#guarantees)).

### Nonces

A coordinator MUST save both the session it pins and the nonces it spends in one atomic write. It
MUST make that write before it sends a sign request to a signer. A cancel removes every reservation
for its request, and the nonces of a reservation in use stay spent. A session in use accepts a
retry only with the same session id, so a different subset can't reuse its nonces. The signer
spends each nonce as it signs.

## 8. Recovery

Recovery lets people rebuild a wallet's `SharedKey` polynomial from public share images, taken
from signers or from backups. No secret share travels over Nostr. Every outer event in a recovery
lobby expires after 30 days.

A share image needs a non-zero `ShareIndex`, so nobody can post the index-0 shares on threshold-1
backup cards. People can still recover a 1-of-n wallet from signer shares at non-zero indices. That
recovery needs either a threshold hint of 1 or two posts with no hint. A 1-of-n key carries no
fingerprint bits. Without a hint, the search runs out of work on a pool of more than ten such
shares. The same happens with a `Finish` that names more than eight ([Shares](#shares)).

### Lobby

1. The leader draws a random 16-byte secret and shares the link
   `frostsnap://recovery/<secret>/<leader pubkey>`. It derives the lobby keys bound to its own key.
   It then publishes a kind-40 creation event that its own identity signs and that carries
   `RecoveryChannelMetadata`.

   ```rust
   pub struct RecoveryChannelMetadata {
       pub key_name: String,
       pub purpose: KeyPurpose,
       pub threshold_hint: Option<u16>,
   }
   ```

2. A joiner holds every kind-`9003` event until the creation event arrives, and holds at most 256.
   In a full store, a leader's event takes the place of the oldest event from anyone else. A
   joiner announces itself with `Presence`. Recovery lobby sends follow the rules for keygen lobby
   sends ([section 6](#lobby)).
3. After the leader's creation event arrives, the lobby records the metadata, lists the leader and
   processes the held events. It processes each share before any `Finish` that names the share.
   Leader metadata that doesn't decode cancels the lobby.

### Messages

Recovery messages are inner kind `9003` and carry no `e` tags. `Finish` names the shares it uses in
its body.

```rust
pub enum RecoveryLobbyMessage {
    Presence,                            // 0x00
    Share(SharePost),                    // 0x01
    Finish { share_refs: Vec<EventId> }, // 0x02
    Leave,                               // 0x03
    CancelLobby,                         // 0x04
}

pub struct SharePost {
    pub device_id: DeviceId,
    pub device_name: String,
    pub device_kind: DeviceKind,
    pub share_image: ShareImage,         // ShareIndex + 33-byte point
    pub needs_consolidation: bool,
}
```

A `Share` can carry an extension that names the device's manufacturer and model
([section 9](#9-signers-from-other-manufacturers)).

A cancelled or finished lobby MUST ignore every later lobby message.

### Shares

- **`Presence`.** The lobby lists the author as present.
- **`Share`.** `share_image.index` MUST fit in `1..=u32::MAX`, and receivers MUST drop a share with
  an index outside that range on arrival. Otherwise the lobby lists the author as present, adds the
  share to its pool and runs the pool search.
- **`Leave`.** A member counts as gone when their latest `Leave` is at least as new as their latest
  `Presence` or `Share`, by `created_at`. Every delivery order thus gives the same lobby.

A peer's share post carries no wallet name, purpose, threshold or access structure. A receiver sets
none of these from the post, so a peer can't inject trusted wallet data.

The pool keeps only the newest share per member and device, by `(created_at, inner event id)`, so
the higher id wins within one second. It holds at most 32 shares per member and 64 in all.

A member runs the search once over the whole pool, off its event loop. The search uses the
`frost-v0` fingerprint (18 bits a coefficient, 36 bits in all) and the threshold hint, if the lobby
has a hint. It first tries every share at once and then searches subsets within a work limit. Every
honest pool of up to 64 shares recovers at any threshold of 2 or more. A search that runs out of
work keeps a key that carries every fingerprint bit its threshold can hold.

The member's user sees that the lobby holds too many shares when the pool refuses a share or a
search runs out of work. Anyone with the link can cause that state with posted shares, so the remedy
is a new lobby whose link goes only to the group.

Frostsnap's search is `frost_backup::recovery::find_valid_subset_within`. A candidate subset of `k`
shares costs `k²` units of work, and Frostsnap allows 60,000 units for the pool and 6,000 for a
`Finish`. The search tries subset sizes from smallest to largest, or only the hint's size when the
lobby has a hint. Within a size it takes indices in ascending order, and the posts at one index in
their given order. It keeps a candidate only when the candidate checks more fingerprint bits than
the best so far, and it stops at 36 bits.

Apart from the pool, the lobby remembers up to 256 `Share` events by event id. A `Finish` can then
name a share that a newer share from the same device replaced in the pool. With that memory full,
the lobby keeps each further share that the newest `Finish` names beside that `Finish`.

### Finish

Only the leader can finish, and the lobby ignores a `Finish` from anyone else. A `Finish` whose
`created_at` isn't newer than the creation event's comes from another lobby with the same leader,
and the lobby ignores the `Finish`.

**The newest Finish wins.** A member orders the leader's `Finish` events by `(created_at, inner
event id)`, and the higher id is newer within one second. A member MUST keep the newest `Finish` it
took, whether that `Finish` waits for shares, waits for its check, or finishes the lobby. It MUST
ignore a `Finish` that isn't newer, even a malformed one or one whose shares are all present. A
repeat of the newest `Finish` changes nothing.

A newer `Finish` that passes step 1 below replaces the older one at every stage. It stops the older
`Finish`'s lookup, and the member drops any later check result for the older `Finish`. Among the
`Finish` events a member gets before the lobby finishes, the newest wins in every delivery order.
Members that see the same events finish with the same share list.

A receiver checks each `Finish` that is newer than the newest one it took.

1. If `share_refs` is empty, has more than 64 entries, repeats an id, or has fewer entries than the
   threshold hint, the member reports a failed finish at once. A malformed `Finish` doesn't replace
   the newest `Finish`.
2. Otherwise the `Finish` becomes the newest `Finish`. The member holds a `Finish` that names a
   share the member hasn't seen ([Held Finish](#held-finish)).
3. With every named share present, the member searches only those shares, with the threshold hint
   and the fingerprint, within the `Finish` work limit. The search MUST find a key, or the member
   reports a failed finish and the lobby stays open.
4. On success, the member adds the named shares to the lobby's state and latches the lobby as
   finished.

The check shows only that some subset of the named shares recovers a key. The lobby keeps
`share_refs` as sent, including refs to shares that don't fit the key. The recovered wallet's
roster comes from all of the refs ([Result](#result)). Every member needs the same refs to build the
same roster, so a member keeps every ref. A failed finish is never terminal, and the leader can
publish a newer `Finish`.

### Held Finish

A member holds at most one `Finish`, the newest. It records each named share as the share arrives,
whether or not the pool keeps that share. A share can arrive from the replay, from the live
subscription or from a lookup.

- After its replay is complete ([section 10](#10-history)), the member runs a relay lookup for
  the missing inner event ids in the channel's history. The lookup lasts up to 5 seconds and takes
  only `Share` messages.
- The member reports a failed finish once when a named share is still missing 3 seconds after the
  lookup ends. The member continues to hold the `Finish`, so a late share still finishes the lobby.
- A `CancelLobby` from the leader drops the held `Finish`.

### Result

Each coordinator saves the recovered wallet. Its share map holds only its own signers, which are
the devices in the `SharePost`s that its own identity wrote. The map leaves out any of those devices
whose share doesn't fit the recovered key. The coordinator queues each of those signers whose post
set `needs_consolidation` to consolidate its share.

The creation data of the recovered wallet's signing channel lists, for each author, the share
indices of the shares in the finished `share_refs`. The list omits an index outside `1..=u32::MAX`
and an index that two members posted, because every member ignores creation data that names an
index twice. The list doesn't check that each share fits the recovered key.

### Cancel

Only the leader can cancel, and the lobby ignores a `CancelLobby` from anyone else. A cancel is
terminal. A `CancelLobby` whose `created_at` isn't newer than the creation event's comes from
another lobby with the same leader, and the lobby ignores the cancel.

## 9. Signers from other manufacturers

`DeviceKind` has two values, `Frostsnap` and `AppKey`. A signer from another manufacturer registers
as `Frostsnap`, because a new `DeviceKind` value would break every member that predates the value. A
bincode decoder can't skip an enum value it doesn't know. An optional extension names such a
signer's manufacturer and model instead.

```rust
pub struct ThirdPartySigner {
    pub manufacturer: String,
    pub model: String,
}
```

A coordinator fills the two fields from the signer's Signer Protocol announcement, the `maker` and
`model` fields. Each field MUST be 1 to 32 bytes of printable ASCII, `0x20` to `0x7e`. Each field
MUST NOT start or end with a space. These rules match the announcement's rules. A receiver discards
a device's manufacturer and model when either field breaks these rules. It still keeps the device or
share, with the rest of the message. A receiver also discards a label on an `AppKey`. Only a
device registered as `Frostsnap` can carry a third-party signer label.

**Register.** After a `Register`'s own bytes, the extension is a `Vec<Option<ThirdPartySigner>>`
with one entry per device, in the order of `devices`. A sender writes the extension only when at
least one device has a signer from another manufacturer. A receiver ignores an extension that
doesn't decode, or whose length isn't the number of devices.

**Share.** After a `Share`'s own bytes, the extension is one `ThirdPartySigner`. A sender writes the
extension only when the device comes from another manufacturer.

A message without the extension keeps its original bytes. A member that predates the extension
reads the message and skips the extension. Only `Register` and `Share` carry the extension, so a
receiver never parses bytes after any other message. The fields serve people only, for example in a
lobby that shows which manufacturers hold shares. No rule about what a device may do depends on the
fields.

This `Register` registers the `alpha` and `beta` devices of the `Register` vector, with `alpha` a
signer from manufacturer `OpenFROST`, model `Reference Signer`.

```text
01 …                                 the Register vector's 81 bytes, unchanged
02                                   2 entries
01                                   alpha: Some
09 4f70656e46524f5354                manufacturer: "OpenFROST"
10 5265666572656e6365205369676e6572  model: "Reference Signer"
00                                   beta: None
```

The same signer's `Share` adds `09 4f70656e46524f5354 10 5265666572656e6365205369676e6572` after
the `Share`'s own bytes.

## 10. History

A member needs a channel's whole history before it acts, because lobby state and signing rounds
fold every message the channel holds. This section describes how Frostsnap reads and sends, and
what another coordinator needs to match.

### Reads

A member reads its local database first and processes those events oldest first. It opens the live
subscription before it reads the relays, so no event falls between the relays' history and the live
feed. It then processes live events as they arrive, and each batch that a relay read returns, oldest
first. A creator with no creation event in its local database reads the relays before it processes
anything, as **Creation** below explains.

- **Relays.** A member reads each relay's history page by page, 500 events a page, newest first,
  with its own cursor for each relay. It keeps only outer events that decrypt under the channel key,
  at most 10,000 events and 32 MiB in one read.
- **Creation.** A member that opens a channel with its own creation data first searches for an
  existing creation event. It publishes its own only when a lookup shows that the channel has none.
  After an incomplete lookup, it looks again after 2 seconds and doubles the wait each time, up to
  60 seconds. It publishes after six lookups that couldn't tell. A publish at that point is safe,
  because the event carries the creator's own data and members keep the oldest creation event they
  accept.

A read is complete only when all three conditions hold.

- The read stayed within those limits.
- At least one relay read in full.
- Every other relay read in full or was unreachable.

A relay reads in full when it showed its oldest event and the reader could show that it read every
second in full. A page that sits wholly in one second and brings nothing new can mean that the relay
truncated that second. The reader then checks the second with a longer page, a query for one event
more than it saw, or a NIP-45 `COUNT`. A relay that doesn't connect within 2 seconds, or closes the
query with an `auth-required:`, `restricted:` or `blocked:` prefix, counts as unreachable.

Each of these faults makes the read incomplete.

- A timeout
- A failed relay, or no relay at all
- An event newer than the page asked for, or outside the filter
- More than 200 pages
- A second that the reader can't check

The replay is complete after the member processes its local database and a complete read of the
relays. After an incomplete read, the member reads again after 1, 2 and 4 seconds. After the fourth
read, it treats the replay as complete with the events it holds. Lobby sends and a held `Finish`'s
lookup wait for the complete replay.

### Sends

- A sender applies a signing or lobby message locally only after at least one relay accepts its
  outer event. The sender MUST purge the outer event from its local database when no relay accepts
  the event, so the event can't replay later.
- Chat and shared addresses show at once as pending, and the sender records the inner id once a
  relay accepts the event.
- Apart from the creation event's retries in [Reads](#reads), nothing republishes a rejected or
  missed event to the relays automatically.

## 11. Security

### Visibility

| Observer | Visible | Hidden |
| -------- | ---- | ----------- |
| A relay without the channel secret | A fresh outer key per event, the `h` tag, outer kind 4, `created_at` and arrival times, the padded ciphertext length, the optional expiration (which distinguishes keygen, recovery and signing channels), and client IP and session data unless the client uses Tor or a proxy | Inner kinds and signatures, chat, sign tasks and transactions, the access structure id, the wallet's xpub and addresses, device ids and roles |
| A holder of the channel secret (a member, an invitee, a leaked link, or anyone who learns the access structure id) | Every inner event, including chat, full sign tasks with amounts, receive-address indices and memos, member keys and profiles, the wallet's root key and so its xpub and history, the request randomness, signers' raw binonces and unblinded signature shares, registered device ids, and in a recovery lobby every share image | Signers' secret shares and secret nonces, and for members a keygen didn't select, the keygen subchannel |
| A signer over USB | The selected coordinators' public keys, the aggregate keygen input, the VRF certificates and session hash, the blinded aggregate nonces, the sign task, and the access structure id, which derives the signing channel's secret | The request randomness, coordinators' Nostr secret keys, profiles, chat and relay traffic |

A relay can't forge an inner event past the HMAC check, though it can wrap an existing ciphertext
in a new outer event.

### Guarantees

1. **Nonces.** A coordinator reserves a nonce stream that no other session uses and pins the
   session id when it signs. It saves the spent nonces before the sign request leaves. Signers
   destroy nonces as they sign, so two coordinators that disagree on a subset lose the round, and
   they never lose a secret share.
2. **Blinding.** The request randomness blinds the final nonce against an observer who sees only
   the signature on chain. Signers commit to their binonces before the randomness exists, and an
   honest coordinator sends its signer only the blinded aggregate nonces. Signer firmware that acts
   alone then can't steer the on-chain nonce. That guarantee holds only while the signer's own
   coordinator is honest and the requester draws fresh, secret randomness for each request. The
   blinding hides nothing from members.
   - Every member sees each signer's raw binonces and unblinded signature shares. Firmware that
     colludes with any member can leak its share through those nonces without touching the chain.
   - A requester can steer the final nonce. A cancel frees reservations without spending their
     nonces, so the next offer from each freed stream repeats the same binonces. A requester who saw
     those binonces can grind the next request's randomness before it publishes the request.
   - A member that offers can wait for the randomness and the other offers and then grind its own
     binonces with a modified signer. That biases the final nonce, though it leaks at most the
     colluding signer's own share, never an honest member's share.
3. **Checks.** A coordinator verifies signature shares before it keeps them and again before it
   combines them, and verifies every final signature.
4. **Keygen.** Every coordinator and device certifies the same aggregate keygen input with VRF
   proofs, so tampering aborts the keygen and can't skew the key. The check code comparison
   ([section 6](#check)) shows that everyone took part in the same keygen.
5. **Subchannel.** Each keygen gets a fresh subchannel secret, encrypted for each selected
   coordinator, so members a keygen didn't select can't read the DKG.
6. **Input.** Receivers check inner events by id and signature, and the bincode decoder has a 1 MiB
   limit. Sign tasks pass their checks before anyone accepts a task, and a shared address carries
   only an index.

### Weaknesses

- **Wallet swap.** The `frost-v0` fingerprint checks 0 bits for a threshold of 1, 18 bits for 2 and
  36 bits for 3 or more. The search returns its best match even below 36 bits. A member can post
  share images for a key of their own choice that passes the check at a low threshold. A `Finish`
  that names those shares recovers that member's key. The key can also pass through an honest
  member's share image, so a check that a local share fits the key still passes.

  Members SHOULD refuse to save a recovered wallet unless the key matches a wallet reference from a
  trusted source. One such source is a local signer that still holds its share with that wallet's
  data. A check code that members compare shows that they recovered the same key, and can't show
  that the key is the original wallet's.
- **Recovery images.** Posted share images reveal the polynomial in the exponent. Any lobby member
  can then compute valid images at other indices and post them under any device id. A leader's
  `Finish` can also name shares that don't fit the recovered key, and their authors and indices
  still enter the recovered wallet's creation data. A rule that binds each device id to its first
  author would close part of the gap.
- **Permanent secret.** A signing channel's secret is a fixed function of the access structure id,
  and its events never expire. Anyone who ever learns the id, including a compromised signer during
  signing, can read and write the channel for good. The channel has no rotation and no eviction.
  Threshold share images in a recovery lobby let anyone with the recovery link rebuild the
  polynomial. That person can then derive the signing channel's secret while the 30-day posts last.
- **Replay across lobbies.** Inner events carry no signed tag that binds them to one channel. The
  creation-time rule stops replays from older lobbies of the same host, though not from a lobby
  that is still open.
- **Watch-only keygen.** A coordinator with no signers of its own saves the key without checking the
  other devices' acks.
- **Profiles.** On first sight of a member's key, a client checks its local cache and then queries
  public relays for the member's kind-0 profile. Those relays can link the client's IP to the
  group's keys.
- **Logs.** Implementations MUST NOT log a channel secret, a shared secret, an `nsec`, decrypted
  inner events, sign tasks or the root key. Apps MUST NOT store the Nostr secret key in plain text.
  They MUST seal the key with an AEAD under a key that the platform key store holds. Clearing the
  identity MUST delete the sealed key and wipe the local Nostr event database.

## 12. Compatibility

Draft 0.1 matches Frostsnap's implementation in
[frostsnap#719](https://github.com/frostsnap/frostsnap/pull/719) at commit `6d2173fd`, which
hardens the libraries of [frostsnap#678](https://github.com/frostsnap/frostsnap/pull/678). The
draft describes the same wire format and rules as those libraries. A coordinator that follows the
draft can share a wallet with a Frostsnap coordinator built on those libraries. Either side can host
the keygen, request a signature or lead the recovery.

OpenFROST applies these receiver checks to malformed input. Honest senders use the same wire
format in both implementations.

- **NIP-44.** OpenFROST requires version `0x02` and rejects any nonzero padding byte
  ([section 4](#encryption)). Frostsnap's `nostr 0.44.8` checks the padded length but skips
  the individual padding bytes. Its v2 reader also skips the version check.
- **Addresses.** OpenFROST rejects a shared address index of `2^31` or more
  ([section 7](#addresses)). Frostsnap at `6d2173fd` accepts these indices.
- **Chat replies.** Both channel receivers read only the first `e` tag. If they can't parse
  its id, they keep the chat without a reply reference, even if a later tag is valid.
  OpenFROST requires lowercase hex ([section 5](#tags)). Frostsnap also accepts uppercase
  letters. Its pending message display for a local send uses the first valid id and can take
  a later tag.
- **Coordinator keys.** Both receivers treat each roster key as 32 opaque bytes when they
  check for duplicate keys and compare share owners ([section 7](#channel)).

OpenFROST also checks the shortest varint width and the spelling of an unsigned event id on
decode. Frostsnap uses bincode's decoder and a string field for the id. Its normal encoder and
event constructor already produce the required forms.

Two parts of the draft are newer than `6d2173fd`, and both keep wire compatibility with that
revision.

- **Signer kind.** The extension in [section 9](#9-signers-from-other-manufacturers) is a proposal
  for frostsnap#719. A member at `6d2173fd` ignores the bytes after a message. It reads a `Register`
  or `Share` that carries the extension and sees the device as `Frostsnap`.
- **Keygen start.** The device check at keygen start in [section 6](#rounds) is a proposal for
  frostsnap#719 too. It changes only a coordinator's local behavior, and no message changes.

frostsnap#678 alone, at commit `7100ee45`, predates the host-bound and pinned links. Its links carry
the secret only, and its lobbies derive their keys from the secret alone. A coordinator that follows
this draft can't join a frostsnap#678 lobby, and the frostsnap#678 parser refuses this draft's
links. Its signing channel keys and message bytes match this draft.

The vectors in [vectors/](vectors/README.md) come from frostsnap#707, whose tests build on most of
the frostsnap#719 changes. Every vector holds against Frostsnap's code at `6d2173fd` too.

The links keep Frostsnap's `frostsnap://` scheme and the custom kinds keep Frostsnap's numbers, so
the two implementations read each other's links and events.

## 13. Open questions

These questions stay open before the wire format becomes final. Frostsnap's wire spec in
frostsnap#715 tracks most of them too.

- **Subset selection.** Each client runs its own settling timer, so two clients that see different
  offers when their timers end pick different subsets and stall the round. A subset message from
  the requester would remove split rounds.
- **Unpicked nonces.** A reservation with an unpicked offer never frees its nonce stream.
  Frostsnap's coordinator keeps four nonce streams for each signer, so four unpicked rounds exhaust
  the signer's capacity until someone cancels the reservations. Unpicked reservations need a release
  after a round confirms, and that release must never free the nonces of a reservation in use.
- **Cancelled nonces.** A cancel frees reservations without spending their nonces, which lets a
  requester grind its randomness against binonces it has seen. A cancel could spend the reserved
  nonces instead.
- **Rosters.** A member with no saved owner list and no pinned link can't tell a forged roster from
  the real roster. Share indices that the owner list lacks stay open to any member. To close those
  gaps, the protocol needs a roster that every member can authenticate.
- **Channel binding.** A signed inner `h` tag on every inner event, checked on receipt, would stop
  replays across channels.
- **Signing secret.** Signing channels could use an independent secret that members can rotate, in
  place of a secret derived from the access structure id.
- **Recovery.** A recovered key needs a check against an authenticated wallet reference. The
  search could also take its threshold from the hint alone. The work limits that decide whether a
  `Finish` verifies are Frostsnap's choice and not yet part of the protocol. Two implementations
  with different limits can disagree on a large `Finish`. A change that drops the refs whose share
  doesn't fit the key would need every member to change at once.
- **Outer kind.** Some relays restrict kind 4 or require NIP-42 authentication. A regular custom
  kind would avoid those limits. The keygen subchannel could get its own inner kind in place of the
  shared `9002`. Inner kinds `9001` to `9003` overlap NIP-29's moderation kinds, which is harmless
  while they stay encrypted.
- **Secret output.** Frostsnap's `ChannelSecret` and `ChannelKeys` still print their bytes in debug
  output, which the logging rule in [section 11](#weaknesses) keeps out of any log.
- **Receiver checks.** Frostsnap's receiver needs the NIP-44 version-byte check and the address
  index bound that the draft requires ([section 12](#12-compatibility)).
- **Size.** About 48 KiB of payload fits one event, so a large transaction or DKG transcript can
  exceed the limit. NIP-44's extended length prefix, chunking or larger framing would lift the
  limit.
- **Profiles.** Profile lookups on public relays can link a client to the group's keys. A generated
  identity per channel, private relays and Tor or proxy support would reduce the leak.
- **Memory.** Several stores still have no bound, such as the sets of seen event ids and a
  channel's member list. The keygen lobby's events, the signing rounds with their offers and the
  recovery lobby's member list have no bound either.
- **Nostr tasks.** Before the `Nostr` purpose signs anything, the task check MUST verify that the
  canonical NIP-01 hash of the event equals `hash_bytes` and the event id. The same check MUST
  verify that the event's key is the wallet's x-only key. Stock Frostsnap firmware doesn't sign
  Nostr tasks.
- **Vectors.** No test pins a Bitcoin or Nostr sign task, a full DKG transcript, a `GroupSignReq`
  or its session id, or an end-to-end signing round.
- **Scheme.** A neutral `frost://` scheme next to `frostsnap://` would suit a standard that many
  manufacturers share.

## 14. Vectors

[vectors/README.md](vectors/README.md) holds the wire vectors from frostsnap#707, with their format
and how to check an implementation with the vectors. They cover every message type in this document,
the channel keys and the links.

## References

- [Frostsnap](https://github.com/frostsnap/frostsnap) is the origin of this protocol, and its code
  is under the MIT license.
- [frostsnap#678](https://github.com/frostsnap/frostsnap/pull/678) holds the libraries for remote
  keygen, signing and recovery, and [frostsnap#509](https://github.com/frostsnap/frostsnap/pull/509)
  holds the app.
- [frostsnap#715](https://github.com/frostsnap/frostsnap/pull/715) is Frostsnap's wire spec.
- [frostsnap#719](https://github.com/frostsnap/frostsnap/pull/719) holds the hardening that this
  draft follows.
- [frostsnap#707](https://github.com/frostsnap/frostsnap/pull/707) holds the tests and wire vectors.
- [NIP-01](https://github.com/nostr-protocol/nips/blob/master/01.md),
  [NIP-10](https://github.com/nostr-protocol/nips/blob/master/10.md),
  [NIP-40](https://github.com/nostr-protocol/nips/blob/master/40.md),
  [NIP-44](https://github.com/nostr-protocol/nips/blob/master/44.md) and
  [NIP-45](https://github.com/nostr-protocol/nips/blob/master/45.md) define the Nostr parts.
- [RFC 2119](https://www.rfc-editor.org/rfc/rfc2119) defines the key words.
- The [Signer Protocol](../protocol.md) is how a signer talks to its coordinator.
