# Frostsnap Signer Protocol

> **Copy.** The v1 sections of this page copy
> [`docs/signer-protocol.md`](https://github.com/ostermayer/frostsnap/blob/d66a08e80b313f4648e26169983fde07f1da2543/docs/signer-protocol.md)
> from branch `third-party-signers` of `ostermayer/frostsnap`, taken at commit `d66a08e8`. That
> branch holds draft PR [frostsnap#696](https://github.com/frostsnap/frostsnap/pull/696).
> OpenFROST reworded that v1 copy in plain English and changed no v1 rule. The upstream file at
> that commit stays the source of truth for v1. This copy can fall behind the PR, so check the PR
> before you rely on a v1 detail. [Section 4](#signer-protocol-v2) adds OpenFROST's Signer
> Protocol v2 (`0x4f02`) extension. Paths on this page are relative to the frostsnap repository.
> To update the v1 copy, copy the file again from a newer commit. Then change the commit named in
> this note.

This document describes how a FROST signer talks to the Frostsnap app over USB. Frostsnap devices
speak this protocol, and any other manufacturer's signer can speak it too, so one wallet can hold
shares on signers from different manufacturers.

The Rust types that this document names are the authority. Where this document gives bytes, a test
pins those bytes: `frostsnap_comms/src/signer_protocol.rs` for the frames, and
`frostsnap_coordinator/tests/third_party_signer.rs` for how the app treats a signer. In any
disagreement between the code and this document, the code is right and this document has a bug.

This document uses the key words MUST, MUST NOT, SHOULD and MAY with their RFC 2119 meanings.

## 1. Transport

### Discovery

A signer is a USB CDC-ACM serial device. The app opens a serial port when either of these holds:

- its USB vendor and product ids are Frostsnap's, `303a:1001` (decimal 12346 and 4097), or
- its USB product string is exactly `FROST Signer`
  (`frostsnap_comms::signer_protocol::SIGNER_USB_PRODUCT`).

The app compares the string exactly, in the form the platform reports. The match is
case-sensitive, the app trims nothing, and a prefix doesn't count. The app doesn't open
`FROST signer`, `FROST Signer ` or `My FROST Signer` (but see Linux below). The app never opens a
port that matches neither rule.

A signer from another manufacturer SHOULD keep its manufacturer's own USB ids and MUST set the product string.

### Platforms

- **Android** matches the product string with a `product-name` entry in the app's USB device
  filter (`frostsnapp/android/app/src/main/res/xml/device_filter.xml`).
- **Linux** needs the app's udev rule to open the port. The rule matches
  `ATTRS{product}=="FROST Signer"`. The desktop app reads the product string from sysfs through
  the `serialport` library, which trims whitespace at both ends. The udev match ignores trailing
  whitespace. So the app finds and opens `FROST Signer ` with a trailing space. The app finds
  ` FROST Signer` with a leading space, but the udev rule doesn't match that string. An
  unprivileged app then can't open the port and keeps retrying. A signer's string MUST be exactly
  `FROST Signer`.
- **macOS** reads the IOKit `USB Product Name`.
- **Windows.** The serial port library the app uses (`serialport` 4.9) reports the port's Windows
  friendly name, such as `USB Serial Device (COM3)`, in place of the USB product string. As a
  known limitation, the app on Windows finds signers only by Frostsnap's USB ids.

### Line settings

The app opens the port at 19200 baud (`frostsnap_comms::BAUDRATE`). Nothing enforces the rate
over USB CDC, so a signer MAY ignore the rate.

### Framing

Both directions carry a stream of frames with no separators. Each frame is one
`frostsnap_comms::ReceiveSerial<D>` encoded with `frostsnap_comms::BINCODE_CONFIG`. This
configuration is bincode 2's standard configuration, which is little-endian with variable-length
integers. It also sets a limit of 32 KiB (`1 << 15`) per frame on decoding. bincode values are
self-delimiting.

`D` names the receiver: the app reads `ReceiveSerial<Downstream>` and writes
`ReceiveSerial<Upstream>`. The first byte of a frame is its kind:

| Byte   | Frame        | Meaning                                                   |
| ------ | ------------ | --------------------------------------------------------- |
| `0x00` | `MagicBytes` | Seven magic bytes follow. The frame starts the handshake. |
| `0x01` | `Message`    | A message follows (section 2).                            |
| `0x02` | `Conch`      | It's for flow control, and v1 doesn't use this frame.     |
| `0x03` | `Reset`      | The sender is about to restart. Nothing follows.          |

The protocol reserves kinds `0x04` to `0x0c` (`Unused8` to `Unused0`), and a receiver ignores
those frames. Any other kind is a decode error. On a decode error, the app drops the port and starts
a new handshake. Frostsnap firmware treats a decode error in a frame from the app as fatal: it shows
a panic screen and stops until a power cycle. A decode error in a frame from a device behind the
Frostsnap device ends only that link: the firmware reports `DisconnectDownstream` and keeps running.

### Magic bytes

| From         | Frame                     | Constant                     |
| ------------ | ------------------------- | ---------------------------- |
| App → signer | `00 ff 5d a3 85 d4 ee 5a` | `MAGICBYTES_RECV_UPSTREAM`   |
| Signer → app | `00 ff e4 31 b8 02 8b 08` | `MAGICBYTES_RECV_DOWNSTREAM` |

The last magic byte carries a version signal: the sender adds the signal to the constant's last
byte. The app adds 0, and the signer adds 2 (`0x06 + 2 = 0x08`). The app turns on conch flow
control only when the signal is 1. A signer MUST send the bytes above exactly, and Frostsnap
firmware sends the same bytes. Those bytes leave conch flow control disabled.

The app writes its magic bytes every 100 ms (`MAGIC_BYTES_PERIOD`) until it reads the signer's magic
bytes.

### Reset

`0x03` on its own is the reset signal. Frostsnap firmware sends it right before it restarts, after
an erase or a firmware upgrade. The app treats the signal as the loss of the port and starts again
with magic bytes. A signer SHOULD send the signal before it restarts.

### Daisy chain

Frostsnap devices have a second, downstream port. That port is a UART link between devices, not
USB. Each device forwards frames from the devices behind it to the app and from the app to them, so
several devices can share one port. Messages name their sender and their destination devices
(section 2).

A v1 third-party signer has no downstream port and need not forward any frames. A USB signer can't
sit behind a Frostsnap device unless the signer also speaks that UART link. The Frostsnap device
forwards the messages of a signer that speaks the link like those of any other device. But the app
won't upgrade Frostsnap firmware until the user unplugs that signer. Otherwise the Frostsnap device
would forward the image to the signer, and Frostsnap firmware waits for every device behind it to
take each chunk. This rule applies to any signer that announced behind a Frostsnap device,
including a signer that the app refused.

The app keeps a record of the signers that each port carried, with at most 16 per port. An
announcement on another port never changes the record, and a full record still counts. The app
clears the record when the port goes, or when a Frostsnap device on the port reports its
downstream gone. A Frostsnap device reports its downstream gone when the user unplugs the signer
from that device. That report clears the whole record for the port. v1 third-party signers have no
downstream port, so every signer on the port was behind the device that reported.

The app checks the record at these times:

- when the upgrade starts
- while the user confirms
- right before it sends the image

For a signer in the record, the app says: "Unplug {name} before upgrading: it is chained behind a
Frostsnap device."

**Known limitation.** The app may not read a signer chained on in the last moments before the app
sends the image, so the app misses that signer. In the worst case, the Frostsnap device in front of
the signer stalls its upgrade until it is replugged. Any downstream device that misbehaves can
already cause that stall. v1 third-party signers attach directly by USB, so they don't sit in a
chain.

## 2. Messages

### Signer to app

A `Message` frame from a signer is a `frostsnap_comms::DeviceSendMessage<WireDeviceSendBody>`:

- `from` is the signer's `frostsnap_core::DeviceId`, the 33-byte compressed secp256k1 public key of
  its long-term keypair. Keygen encrypts the signer's share to this key, and the signer certifies
  keygen with it, so a signer MUST keep it while it holds shares.
- `body` is a `frostsnap_comms::WireDeviceSendBody`. A signer MUST send every body as `EncapsV0`
  (`0x07`), which holds a varint length and then one bincode-encoded
  `frostsnap_comms::DeviceSendBody`. The other variants exist for older Frostsnap firmware.

The app believes `from` only on the port where that id announced. The app drops every message
except `AnnounceSigner`, `Announce` and `Debug` from an id that hasn't announced on the port where
the message arrived.

### App to signer

A `Message` frame from the app is a
`frostsnap_comms::CoordinatorSendMessage<WireCoordinatorSendBody>`:

- `target_destinations` is `0x00` for every device, or `0x01`, a varint count and that many 33-byte
  device ids. A signer acts on a message for every device or for its own id, and ignores the rest.
- `message_body` is a `frostsnap_comms::WireCoordinatorSendBody`, which has these variants:

  | Byte   | Variant       | Meaning                                                                   |
  | ------ | ------------- | ------------------------------------------------------------------------- |
  | `0x02` | `AnnounceAck` | The app registered the signer.                                            |
  | `0x03` | `Cancel`      | It tells the signer to stop whatever is in progress (section 5).          |
  | `0x04` | `Upgrade`     | It's only for Frostsnap firmware (section 4).                             |
  | `0x05` | `EncapsV0`    | A varint length follows, then one `frostsnap_comms::CoordinatorSendBody`. |

  The app never sends `0x00` or `0x01`. A signer MUST ignore an `EncapsV0` body it can't decode.

For example, cancel to every device is `01 00 03`, and a name preview of "Bob" for the device with
id `id` is `01 01 01 <id> 05 06 01 00 03 42 6f 62`.

## 3. Handshake

1. The app writes its magic bytes every 100 ms.
2. When the signer reads them, it writes its own magic bytes once.
3. The signer sends `DeviceSendBody::AnnounceSigner(SignerAnnouncement)`.
4. The signer MUST wait for `AnnounceAck` before it sends any other frame.
5. After the ack, the signer sends `SetName { name }` if it has a name, or `NeedName` if it has no
   name.

### Announcement

`frostsnap_comms::signer_protocol::SignerAnnouncement` has four fields:

| Field              | Type                    | Meaning                                                           |
| ------------------ | ----------------------- | ----------------------------------------------------------------- |
| `protocol`         | `SignerProtocolVersion` | It's the protocol version the signer speaks, a `u16`.             |
| `maker`            | `String`                | It names the signer's manufacturer. The app shows it to the user. |
| `model`            | `String`                | It names the signer's model. The app shows it to the user.        |
| `software_version` | `String`                | It's the signer's software version. The app shows it to the user. |

Each string MUST be 1 to 32 bytes (`ANNOUNCE_FIELD_MAX`) of printable ASCII, `0x20` to `0x7e`,
and MUST NOT start or end with a space. The app neither acks nor registers an announcement that
breaks these rules, or that names a protocol version the app doesn't support (section 4). The app
logs the announcement and ignores any name the signer sends. The signer stays unregistered.

An announcement starts a new connection, even under an id the app knows. A refused announcement
ends the registration of its id on the port where the announcement arrived, as if the device had
gone. The app drops whatever it had queued for that device. A refused announcement doesn't change
a registration on another port, because anything can claim an id.

The announcement of protocol v1, manufacturer "Acme", model "S1" and software version "0.1.0" is this
`WireDeviceSendBody`:

```text
07                 EncapsV0
10                 16 bytes follow
0a                 DeviceSendBody::AnnounceSigner
01                 protocol: v1
04 41 63 6d 65     maker: "Acme"
02 53 31           model: "S1"
05 30 2e 31 2e 30  software_version: "0.1.0"
```

On the wire it is the frame `01`, then the signer's 33-byte id, then those 18 bytes.

### Ack

The app acks with `01 01 01 <id> 02`. That's a message for the signer's id alone, with body
`AnnounceAck`.

A signer MUST wait for the ack. An older app can't decode `AnnounceSigner`, so that app ignores the
announcement and never acks. A signer that sent `NeedName` anyway would give that app a name
request for a device it never registered. The `expect("invariant")` in `append`
(`frostsnapp/rust/src/device_list.rs`) then panics. With the wait, an older app never acks, and the
signer stays unregistered. Frostsnap firmware waits the same way: it queues its name message right
after its announce, but sends nothing more until the ack (`dequeue_message` in `device/src/lib.rs`).

A signer that receives no `AnnounceAck` within 5 seconds of the app's magic bytes MUST tell its
user: "This Frostsnap app doesn't support other signers yet. Update the app." The message covers
both an app too old for any signer and an app too old for the signer's protocol version.

### Naming

`NeedName` is `07 01 05`. `SetName` with the name "Bob" is `07 05 03 03 42 6f 62`. A name is a
`frostsnap_comms::DeviceName`.

A third-party signer's name MUST follow the announcement's rule, with 14 bytes as the limit. The
name MUST be printable ASCII with no space at either end (`validate_signer_name`). The app ignores
a name that breaks the rule, and doesn't register the signer under that name. Names from the app
already meet the rule: the app's name field takes only letters, digits, spaces, `_`, `-` and
apostrophes, and trims the ends.

The app lists a signer once the signer asks for a name or gives its name. The app registers a
signer only after it accepts the name that the signer gave on this connection. The app registers
the signer under exactly that name. The app doesn't use a name that it kept from an earlier
connection, and `NeedName` clears the kept name. A registered signer is ready to sign.

A signer sends `NeedName` only at the start of a connection, right after the ack. The app ignores
`NeedName` from a signer that already gave a name on the same connection.

While the user names a signer, the app sends `Naming(NameCommand::Preview(name))` for the signer to
show. A signer MUST keep the latest preview as its pending name, and drop it on `Cancel` and
whenever the handshake restarts. The signer saves the name and sends `SetName` when one of the
operations below finishes with a name pending. Frostsnap firmware saves its name at the same
points:

- `KeyGen(Finalize)`, which Frostsnap firmware refuses to finish without a pending name.
- `Restoration(SavePhysicalBackup2)` or `Restoration(SavePhysicalBackup)`, which Frostsnap
  firmware also refuses to finish without a pending name.
- `Restoration(Consolidate)`, if a name is pending.

### Restarts

The app's magic bytes mean different things at different points:

- **Before the signer replies,** they start the handshake (step 2).
- **Between its reply and the ack,** a few more can arrive. The app writes them every 100 ms until
  it reads the reply, so some cross the reply in flight. A signer MUST NOT treat those as a
  restart. A signer that keeps receiving them MUST start over at step 2, because the app didn't
  see the reply. Frostsnap firmware starts over once more than 9 of its reads end with the app's
  magic bytes (`MAGIC_BYTES_RESET_THRESHOLD` in `device/src/esp32_run.rs`). At the app's 100 ms
  period, that takes about a second.
- **After the ack,** they mean the app started over, for example after it reopened the port. The
  signer MUST drop whatever is in progress, its pending name included, and start over at step 2.

A signer MUST NOT send magic bytes except in reply to magic bytes from the app. The app drops a
port that sends them after the handshake, and starts a new handshake.

## 4. Versioning

A protocol version is a `frostsnap_comms::signer_protocol::SignerProtocolVersion`, a `u16` value.
Upstream Frostsnap shows a version as `v{n}`, and its `SUPPORTED_SIGNER_PROTOCOLS` holds only v1.
OpenFROST specifies [Signer Protocol v2](#signer-protocol-v2) (`0x4f02`) below, and OpenFROST's
Frostsnap fork holds its first stages. OpenFROST's signers (`signer-core`) and OpenFROST Wallet
adopt v2 in a coming release. Frostsnap devices keep v1, and OpenFROST Wallet talks v1 to
Frostsnap devices without change.

### Guarantees

v1 is the message set of Frostsnap firmware 0.4, without the Frostsnap-only parts: firmware
upgrade, the genuine check and factory attestation. It covers the framing, the handshake and the
catalog in section 5. v2 adds signer-owned nonce generations on top of v1.
`SignerProtocolVersion::features` gives each version's features:

| Feature                 | v1    | v2 (`0x4f02`) |
| ----------------------- | ----- | ------------- |
| `check_backup`          | true  | true          |
| `genuine_check`         | false | false         |
| `upgrade_digest_no_sig` | false | false         |
| `nonce_generations`     | false | true          |

The app treats a signer that announces a supported version in these ways:

- It is up to date (`FirmwareUpgradeEligibility::NotApplicable`), so it can join wallets and sign
  once it has a name.
- The app never offers it firmware, and the signer never blocks another device's upgrade, except
  when chained behind a Frostsnap device (section 1).
- The app never sends it a genuine-check challenge and never shows it as genuine. Its badge reads
  "Unverified".
- The app shows its manufacturer and model with its name.

An app never acks a signer that announces a version it doesn't support. The app logs the
announcement and excludes the signer. The signer then never becomes ready, and the app never
sends it a request it might misread. An older app also leaves the signer unregistered. The signer's
5-second rule (section 3) tells its user to update the app.

### Breaking changes

A change is breaking if a signer and an app that both claim the same version could misread each
other's messages. A change needs a new version number when it does any of these things:

- It changes, removes or reorders a variant or field of any type in section 5.
- It changes, removes or reorders a variant or field of the frame and message types in sections 1
  and 2.
- It changes the framing, the magic bytes, `BINCODE_CONFIG` or the handshake.
- It makes a message ask something different of a signer, or turns an optional reply into a
  required reply.

A new variant appended to an enum is not breaking if the app never sends the variant to a signer
that announced an older version. The new variant is also not breaking if such a signer can safely
ignore the variant.

### Frostsnap firmware

Frostsnap firmware doesn't announce a protocol version. It still announces
`Announce { firmware_digest }`, and the app still finds the version and features from the digest in
its list of releases (`frostsnap_comms/src/firmware_version.rs`). Protocol versions number the
signer protocol, starting at v1. They don't renumber Frostsnap's releases.

A third-party signer MUST NOT send `Announce`. The app ignores `Announce` on a port it opened only
for its product string, so the app can't mistake such a port for Frostsnap hardware. Such an
`Announce` ends any registration of the sender's id on that same port. A refused announcement from
that id on that same port also ends the registration.

**Known limitation.** Nothing authenticates announcements. A signer with Frostsnap's own USB ids
could send `Announce` with a Frostsnap digest, and the app would treat the signer as Frostsnap
firmware. The genuine check identifies real Frostsnap hardware. Such a signer would fail the check
and stay "Unverified".

### Frostsnap-only messages

- **Firmware upgrade.** These are `CoordinatorSendBody::Upgrade` (`PrepareUpgrade`,
  `PrepareUpgrade2`, `EnterUpgradeMode`) and the firmware image that follows.
- **The genuine check, including factory attestation.** These are
  `CoordinatorSendBody::GenuineCheck` (`RequestFactoryAttestation`,
  `RequestIdentityAttestation`) and `_LegacyChallenge`.

The app never addresses one of these messages to a third-party signer's id. The app never sends
one on a port where third-party signers are the only devices. A signer chained behind a Frostsnap
device can still receive such a message. The Frostsnap device forwards each message it receives
with its original destinations, less its own id. A message for every device, or for devices
further down the chain, therefore reaches the signer unchanged. A signer MUST ignore any of these it receives,
even one for every device.

A v1 signer MUST NOT send the replies to these messages: `GenuineCheck`, `Misc(AckUpgradeMode)`,
`_LegacyAckUpgradeMode` and `_LegacySignedChallenge`. It has no downstream port, so it doesn't
send `DisconnectDownstream` either.

### Signer Protocol v2

OpenFROST specifies Signer Protocol v2, named "Signer Protocol, OpenFROST generations", as an
extension of Signer Protocol v1. Upstream Frostsnap is frozen, so OpenFROST publishes v2 in this
document. On the wire, v2 uses `SignerProtocolVersion` value `0x4f02`, where `0x4f` is ASCII `O`
for OpenFROST. OpenFROST reserves the `0x4f00` to `0x4fff` (`0x4fxx`) range for OpenFROST
extensions so a future upstream v2 cannot collide with this protocol. Throughout this section,
"v2" means wire version `0x4f02`.

OpenFROST's Frostsnap fork holds the first stages of v2, and OpenFROST's signers (`signer-core`)
and OpenFROST Wallet adopt v2 in a coming release. Frostsnap devices keep v1, and OpenFROST
Wallet talks v1 to Frostsnap devices without change.

In v2, the signer chooses every nonce stream in random generations. `SignerProtocolVersion::features`
sets `nonce_generations` to `true` for v2 and `false` for v1. v2 keeps v1's framing, handshake,
confirmation, randomization, Frostsnap-only exclusions and all other v1 messages.

#### Negotiation

- A signer announces the highest protocol version that it speaks in `AnnounceSigner` and in its
  offline hello.
- In an offline envelope, each request's `protocol` field names the version that the wallet
  chooses, one that both sides speak. The signer answers in that version or refuses the request.
- A signer that enforces generations MUST NOT accept v1 requests, because v1 lets the wallet name
  streams.
- A manufacturer MAY keep a signer on v1 when the manufacturer accepts the rollback risk for that
  device. Frostsnap devices stay on v1 because upstream is frozen. An attacker with physical
  access to a Frostsnap device can rewrite its flash, and a lying wallet can then cause a nonce
  reuse.
- A v2 wallet keeps v1 behaviour unchanged for v1 signers.
- A signer refuses a request in a newer version than it speaks with "This request needs a newer
  version of this signer."
- A signer refuses a request in an older version, such as v1, with "This wallet needs an update
  to use this signer."
- A wallet that speaks only v1, including the Frostsnap app, never acks or stores a signer that
  announces v2. Over USB, the signer's 5-second rule (section 3) tells the user to update the app.
  A v2 signer's pairing screen states the required version in words: "This signer needs a wallet
  that supports Signer Protocol v2."

#### Messages

v2 appends two enum variants, so every v1 message keeps its exact wire encoding.

```rust
pub struct GenerationId(pub [u8; 16]);

// Wallet to signer: CoordinatorSigning::SyncNonceStreams, variant 2.
pub struct SyncNonceStreams {
    pub generation: Option<GenerationId>, // the generation the wallet holds for this signer
    pub wide: Option<WideWindow>,         // one stream that needs more than 30 binonces
}

pub struct WideWindow {
    pub stream_id: NonceStreamId,
    pub count: u32,                       // 31 to 90 binonces from the next unused index
}

// Signer to wallet: DeviceSigning::GenerationNonces, variant 2.
pub struct GenerationNonces {
    pub generation: GenerationId,          // the live generation
    pub segments: Vec<NonceStreamSegment>, // exactly one per live stream, in slot order
    pub refused: Option<SignSessionId>,    // the session this reply refuses, if any
}
```

`GenerationNonces` always describes the whole live generation, with one segment per live stream in
slot order. A v2 generation fills 4 live slots (`NONCE_SLOTS`). `GenerationNonces` answers
`SyncNonceStreams`, fills the offline hello, accompanies every refusal and closes a health check.
The nonces that follow a signature stay in `SignatureShare.replenish_nonces`, as one segment on
the live stream that the session used. `RequestSign` keeps its v1 layout and identifies its
generation through its stream id, because each generation draws fresh random 16-byte stream ids.

#### Refusals

- **Request digest.** Each signing request has a digest:
  `SHA-256("openfrost/request-digest" || session_id || bincode(DeviceSignReq))`, encoded with
  `BINCODE_CONFIG` and `nonces.remaining` set to `0`. For a PSBT, the signer builds the same
  `DeviceSignReq` from the PSBT fields.
- **Unconditional checks.** A v2 signer applies four refusal rules in order to every `RequestSign`
  and every PSBT. No setting, flag, wallet message or user answer overrides a refusal.
  1. A generation that the request names is not the live generation, or its stream is not a live
     stream.
  2. The request carries more than 90 sign items, or breaks the envelope's other bounds.
  3. A live slot holds the request's session id, and the request names another stream or carries a
     different request digest.
  4. The request is not an exact replay under rule 3, and its index sits below its stream's next
     unused index.
- **Exact replays.** Within the live generation, a request whose session id and request digest
  match a live slot's saved record is an exact replay. The signer returns the saved signature
  shares and uses no nonce. After a restart, the signer opens a new generation, wipes saved shares
  and refuses every replay from an earlier generation.

#### Signer

A signer MUST NOT announce v2 unless the signer obeys every rule in this list.

- **Fresh generations.** At every start, restore and import, the signer opens a new generation
  from a trusted entropy source before answering any nonce or signing request. It draws an
  independent random 16-byte `GenerationId`, plus a 16-byte stream id and 32-byte seed material
  for each slot, at index `0`. It wipes old seeds and saved shares, drops queued nonce jobs and
  commits the new state atomically to disk.
- **Process continuity.** A running process MAY keep its live generation across lock and unlock
  only when the sealed state file matches the SHA-256 of its last commit. Any mismatch or new
  process opens a new generation.
- **No wallet-named streams.** The signer never opens a stream on a wallet's request. It refuses
  `OpenNonceStreams` with `GenerationNonces`.
- **Sync replies.** The signer answers `SyncNonceStreams` with `GenerationNonces`, starting each
  segment at its stream's next unused index with 30 binonces. When the wallet names the live
  generation, a valid `wide` window (`count` 31 to 90) extends that one live stream to `count`
  binonces. A sync reply then holds at most 180 binonces across 4 streams, about 12 KB. The signer
  ignores a `wide` window on a non-live stream or with an out-of-range count. A sync never moves a
  slot. If a concurrent signature moves a slot, the signer rebuilds that stream's segment so the
  reply includes every live stream. A stream too close to `u32::MAX` for its window receives an
  empty segment.
- **Refusal replies.** The signer applies the four refusal rules in order to every `RequestSign`
  and every PSBT. It answers a refusal with `GenerationNonces` naming the session in `refused`,
  and shows no confirmation prompt.
- **Durable commits.** The signer commits updated nonce state to disk before any byte of a
  signature share leaves the signer.
- **Saved digests.** The signer saves the request digest with the signature shares and answers an
  exact replay within the live generation from those saved shares.
- **Signature top-ups.** The signer keeps `SignatureShare.replenish_nonces` as one segment on the
  live stream that the session used.
- **No bundled signing.** The signer refuses any offline envelope that bundles `SyncNonceStreams`
  with `RequestSign`.

#### Wallet

A wallet that speaks v2 follows these rules for every v2 signer.

- **No chosen ids.** The wallet MUST NOT choose a stream id for a v2 signer, and MUST NOT send
  `OpenNonceStreams` to a v2 signer.
- **Pending sessions.** A session stays pending from the moment its request goes to the signer
  until its reply arrives or the wallet abandons the session. Before syncing a signer, the wallet
  settles every pending session on that signer by applying the reply or abandoning the session.
- **Generation switch.** On a `GenerationNonces` reply that counts for a generation the wallet
  does not hold, the wallet MUST drop every stream for that signer. It stores the reply's segments
  and abandons every unfinished session that reserved nonces from the dropped generation.
- **Same-generation sync.** On a `GenerationNonces` reply that counts for its current generation,
  the wallet replaces its view of every stream with no pending session. Any stream with a pending
  session keeps its view until that session settles.
- **Replenishment.** On `SignatureShare.replenish_nonces` in a reply that counts, the wallet
  replaces its view of that stream.
- **Abandoned indexes.** Reassigning an index to a new session after a sync stays safe even if an
  abandoned request named that index. The signer signs each index at most once and refuses the
  second request.
- **Wide windows.** Before one signer signs more than 30 inputs in one request, the wallet syncs
  with a `wide` window on one stream. One request signs at most 90 inputs per signer, and the
  wallet refuses a larger spend before building the transaction.
- **Session isolation.** The wallet MUST NOT combine shares from two sessions. It abandons a
  refused session and starts a new session with a new session id.
- **Share verification.** The wallet verifies every signature share against the binonce that it
  reserved for that signer in that session, and drops any failing share.
- **Reply order.** Offline replies can arrive out of order. A reply counts only when the wallet
  has not yet applied a reply to a later request sent to the same signer.
- **Exact resends.** An exact resend of a sign request is the same request and takes no place of
  its own in the reply order. The wallet judges every reply to a resend, whether a share or a
  refusal, as a reply to the first send. A reply to a resend therefore never overrules a reply to
  an intervening request. A signer that changes generation between the first send and the resend
  can teach the wallet its new generation one request late.
- **Offline hellos.** A live QR hello counts as a reply to a request sent at scan time. The signer
  draws a live QR hello from its live generation. A hello read from a file can be old, so that
  hello counts only when the wallet holds no generation for that signer.
- **Duplicate-copy warning.** The wallet keeps the ids of the last 16 generations that each signer
  used. When a reply that counts names a replaced generation, the wallet accepts that generation
  and warns the user. The warning reads: "Two copies of this signer may be in use. Keep one and
  erase the other."
- **Randomization.** The wallet randomizes every v2 signing session as section 7 requires.

#### Offline

- **Offline envelope.** Envelope version 1 carries v2 bodies through its `protocol` field. After a
  signer commits a generation, its hello carries `GenerationNonces` after `SetName` or `NeedName`.
  The signer can show its hello at any time. Keygen exchange 4, restore exchange 3 (after
  `Consolidate`) and nonce top-ups use `SyncNonceStreams` and `GenerationNonces`. A health check
  reply carries `GenerationNonces` and follows the reply-order rule above, never the live-hello
  rule. For v2, the wallet and replay rules above replace v1's cross-restart replay and
  stream-recreation rules.
- **FROST PSBTs.** A wallet sends a FROST PSBT only to a signer that announces v2. For each
  signer, the PSBT lists one `(input, generation id, stream id, index)` tuple per signed input.
  The tuples run consecutively in sign-item order on one live stream, up to 90 inputs. The reply
  PSBT carries the replenished segment with the signature shares, or a full `GenerationNonces`
  with `refused` set and no partial signature.
- **Nostr coordination.** Each wallet maps its own signers' binonces to
  `(generation, stream, index)` locally inside the existing
  [Nostr Coordination Protocol](protocol/nostr-coordination.md) wire format. A wallet MUST NOT
  offer binonces from a retired generation. When a signer refuses because its generation moved,
  that round cannot finish until the author cancels the round and starts a new round.

## 5. Catalog

"App" means the coordinator, and "signer" means the device. Core messages travel inside `Core`:
`CoordinatorSendBody::Core(frostsnap_core::message::CoordinatorToDeviceMessage)` from the app, and
`DeviceSendBody::Core(frostsnap_core::message::DeviceToCoordinatorMessage)` from the signer.
`frostsnap_core::device::FrostSigner` implements the signer's side of every core message.

Paths below are relative to those crates: `comms::` is `frostsnap_comms` and `core::` is
`frostsnap_core`.

### Handshake and naming

| Message           | Direction    | Purpose                                                                | Rust type                                    |
| ----------------- | ------------ | ---------------------------------------------------------------------- | -------------------------------------------- |
| `AnnounceSigner`  | signer → app | The signer announces its manufacturer, model and versions (section 3). | `comms::signer_protocol::SignerAnnouncement` |
| `AnnounceAck`     | app → signer | The app registered the signer.                                         | `comms::CoordinatorSendBody::AnnounceAck`    |
| `NeedName`        | signer → app | The signer has no name yet.                                            | `comms::DeviceSendBody::NeedName`            |
| `SetName`         | signer → app | The signer gives its saved name.                                       | `comms::DeviceSendBody::SetName`             |
| `Naming(Preview)` | app → signer | The app sends the name that the user types, for the signer to show.    | `comms::NameCommand::Preview`                |

### Cancel

| Message  | Direction    | Purpose                                                                                | Rust type                            |
| -------- | ------------ | -------------------------------------------------------------------------------------- | ------------------------------------ |
| `Cancel` | app → signer | The signer dismisses whatever is in progress or on screen, and drops the pending name. | `comms::CoordinatorSendBody::Cancel` |

The app sends `Cancel` only at these times:

- The app sends it **to every device** when it cancels the request it has running. That request
  can be keygen, signing, nonce generation, address verification, or showing, checking or
  entering a backup. The app cancels the request when the user cancels or closes that screen, and
  when a restoration's dialog closes. The app sends nothing when no request is running at that
  moment, for example because the wait for the device already finished.
- The app sends it **to particular signers by id** at these times:
  - during wallet creation, when the user clears a signer's name or leaves wallet creation
  - when the user closes a restoration while the restoration is naming the signer
  - when the user cancels an erase before the user confirms the erase on the signer
- The app sends **no** `Cancel` when the user goes back within a restoration in one of these ways:
  - from naming the signer
  - from entering a backup
  - to choosing a device

  A name preview, or a request to enter a backup, can then stay pending on the signer.

A signer MUST dismiss whatever it has in progress or on screen when `Cancel` comes, and drop its
pending name. Because `Cancel` doesn't always come, a signer MUST also replace its pending name
with each new preview. For the same reason, a signer MUST save a pending name only when one of the
operations in section 3 finishes.

### Keygen

| Message                 | Direction    | Purpose                                                                                       | Rust type                                      |
| ----------------------- | ------------ | --------------------------------------------------------------------------------------------- | ---------------------------------------------- |
| `KeyGen(Begin)`         | app → signer | The app starts keygen with the signers, threshold, key name and purpose.                      | `core::message::keygen::Begin`                 |
| `KeyGen(Response)`      | signer → app | The signer sends its keygen input.                                                            | `core::message::KeyGenResponse`                |
| `KeyGen(CertifyPlease)` | app → signer | The app sends the aggregated input for the signer to check and certify.                       | `core::message::keygen::Keygen::CertifyPlease` |
| `KeyGen(Certify)`       | signer → app | The signer sends its VRF certificate over the aggregated input.                               | `core::message::keygen::DeviceKeygen::Certify` |
| `KeyGen(Check)`         | app → signer | The app sends every signer's certificate. The signer shows the keygen check to its user.      | `core::message::keygen::Keygen::Check`         |
| `KeyGen(Ack)`           | signer → app | The user confirmed the check on the signer.                                                   | `core::message::KeyGenAck`                     |
| `KeyGen(Finalize)`      | app → signer | The app tells the signer to save the key. The signer then saves its name and sends `SetName`. | `core::message::keygen::Keygen::Finalize`      |

### Nonces

| Message                     | Direction    | Purpose                                                     | Rust type                                              |
| --------------------------- | ------------ | ----------------------------------------------------------- | ------------------------------------------------------ |
| `Signing(OpenNonceStreams)` | app → signer | The app asks for nonces on these streams, ahead of signing. | `core::message::signing::OpenNonceStreams`             |
| `Signing(NonceResponse)`    | signer → app | The signer sends the nonces it made.                        | `core::message::signing::DeviceSigning::NonceResponse` |

### Signing

| Message                   | Direction    | Purpose                                                                               | Rust type                                               |
| ------------------------- | ------------ | ------------------------------------------------------------------------------------- | ------------------------------------------------------- |
| `Signing(RequestSign)`    | app → signer | The app asks the signer to sign a task. The signer shows the user what it is signing. | `core::message::RequestSign`                            |
| `Signing(SignatureShare)` | signer → app | The signer sends its signature shares after the user confirms, and maybe new nonces.  | `core::message::signing::DeviceSigning::SignatureShare` |

### Address verification

| Message                       | Direction    | Purpose                                                               | Rust type                                    |
| ----------------------------- | ------------ | --------------------------------------------------------------------- | -------------------------------------------- |
| `ScreenVerify(VerifyAddress)` | app → signer | The app asks the signer to show the address at this derivation index. | `core::message::screen_verify::ScreenVerify` |

### Backup display and check

| Message                        | Direction    | Purpose                                                                                         | Rust type                                              |
| ------------------------------ | ------------ | ----------------------------------------------------------------------------------------------- | ------------------------------------------------------ |
| `Restoration(DisplayBackup)`   | app → signer | The app asks the signer to show this share's backup after the user confirms on the signer.      | `core::message::CoordinatorRestoration::DisplayBackup` |
| `Misc(BackupRecorded)`         | signer → app | The user confirmed on the signer that they wrote down the backup.                               | `comms::CommsMisc::BackupRecorded`                     |
| `Restoration(CheckBackup)`     | app → signer | The app asks the signer to check this share's backup, which the user enters on the signer.      | `core::message::CoordinatorRestoration::CheckBackup`   |
| `Misc(BackupChecked)`          | signer → app | The user finished the check.                                                                    | `comms::CommsMisc::BackupChecked`                      |
| `Misc(DisplayBackupConfrimed)` | signer → app | Older firmware sends this message. It's deprecated, so a signer sends `BackupRecorded` instead. | `comms::CommsMisc::DisplayBackupConfrimed`             |

### Restoration

| Message                              | Direction    | Purpose                                                                                      | Rust type                                                    |
| ------------------------------------ | ------------ | -------------------------------------------------------------------------------------------- | ------------------------------------------------------------ |
| `Restoration(RequestHeldShares)`     | app → signer | The app asks which shares the signer holds.                                                  | `core::message::CoordinatorRestoration::RequestHeldShares`   |
| `Restoration(HeldShares2)`           | signer → app | The signer lists the shares it holds.                                                        | `core::message::HeldShare2`                                  |
| `Restoration(HeldShares)`            | signer → app | Older firmware sends the same list in this form.                                             | `core::message::HeldShare`                                   |
| `Restoration(EnterPhysicalBackup)`   | app → signer | The app asks the signer to have the user enter a backup.                                     | `core::message::CoordinatorRestoration::EnterPhysicalBackup` |
| `Restoration(PhysicalEntered)`       | signer → app | The signer sends the entered backup's share image.                                           | `core::message::EnteredPhysicalBackup`                       |
| `Restoration(SavePhysicalBackup2)`   | app → signer | The app tells the signer to keep the entered share for this key.                             | `core::message::CoordinatorRestoration::SavePhysicalBackup2` |
| `Restoration(SavePhysicalBackup)`    | app → signer | This is the same request in an older form. This app sends `SavePhysicalBackup2`.             | `core::message::CoordinatorRestoration::SavePhysicalBackup`  |
| `Restoration(PhysicalSaved)`         | signer → app | The signer kept the share.                                                                   | `core::message::DeviceRestoration::PhysicalSaved`            |
| `Restoration(Consolidate)`           | app → signer | The app tells the signer to turn the kept share into a share encrypted like one from keygen. | `core::message::ConsolidateBackup`                           |
| `Restoration(FinishedConsolidation)` | signer → app | The signer finished the consolidation.                                                       | `core::message::DeviceRestoration::FinishedConsolidation`    |

### Erase

| Message                | Direction    | Purpose                                                                           | Rust type                               |
| ---------------------- | ------------ | --------------------------------------------------------------------------------- | --------------------------------------- |
| `DataErase`            | app → signer | The app asks the signer to erase everything once the user confirms on the signer. | `comms::CoordinatorSendBody::DataErase` |
| `Misc(EraseConfirmed)` | signer → app | The user confirmed, and the erase started. The signer then sends `Reset`.         | `comms::CommsMisc::EraseConfirmed`      |

After an erase, a signer MUST start over with a new device id. Frostsnap firmware gets a new id
too. An erase wipes the seed of the firmware's keypair, and the firmware makes a new seed when it
restarts. Nothing about the erased signer, its name included, carries over to the new id.

### Diagnostics

| Message | Direction    | Purpose                                       | Rust type                      |
| ------- | ------------ | --------------------------------------------- | ------------------------------ |
| `Debug` | signer → app | The signer sends free text for the app's log. | `comms::DeviceSendBody::Debug` |

## 6. Confirmation

The app can't see a signer's screen, so it can't check what the signer shows. A signer MUST show
its user what it is about to do, and MUST act only after the user confirms the action on the
signer.

### Operations

- **Keygen.** The signer shows the keygen check, and sends `Ack` only after the user confirms that
  the check matches the app.
- **Signing.** The signer shows what it signs, and sends its signature shares only after the user
  confirms.
- **Backup.** The signer shows its backup only after the user confirms on the signer. It reports
  the backup recorded or checked only after the user confirms that result on the signer.
- **Erase.** The signer erases only after the user confirms on the signer.

A signer with no way to show its user these things can't meet this protocol.

## 7. Randomization

A signer chooses its own nonces, and the app can't check that they are honestly random. A
malicious or buggy signer could leak its key share through the nonces in its signatures, the
attack known as [Dark Skippy](https://darkskippy.com/). To close that channel, the coordinator
adds its own randomness to every signature:

- A coordinator MUST start every signing session as a randomized session. In a randomized
  session, the coordinator adds a fresh random point to the aggregate binonce, and the matching
  scalar to the final signature. The Frostsnap app starts these sessions with `schnorr_fun`'s
  `Frost::randomized_coordinator_sign_session` (`frostsnap_core/src/coordinator.rs`,
  `SignSessionProgress::new`).
- The nonce in every published signature is then uniformly random, whatever nonces the signers
  chose. A signer can't steer that nonce, so nothing about its share reaches the blockchain
  through the nonce.
- Randomization matters more with signers from several manufacturers, because a user shouldn't
  have to trust each manufacturer's nonce generation. Any app that coordinates signing with
  signers that speak this protocol MUST randomize every signing session.

The randomization doesn't cover two cases:

- The randomization assumes an honest coordinator. A coordinator that skips the randomization, or
  a compromised computer running the app, can still receive a leak.
- A signer can still send data to the app directly: its nonce commitments, `Debug` text and other
  free-form fields. That only helps an attacker who also controls the app's computer, but a signer
  that leaks this way still doesn't deserve trust.

## 8. Threat model

A *t*-of-*n* wallet stays safe while fewer than *t* of its signers misbehave. Signers from one
manufacturer don't misbehave independently: they share firmware, an update signing key and a
supply chain. In a wallet that can hold signers from several manufacturers, two numbers matter.
One is the number of bad signers. The other is the number of signers that run one manufacturer's
firmware.

- **Theft** needs *t* bad signers. Users should keep any one manufacturer's firmware on fewer than *t* of
  their signers.
- **Lockout** needs *n − t + 1* signers that refuse to sign.
- **A bad app** can't sign. It can show a false receive address, or ask the user to sign a payment
  they didn't mean. The defence is section 6, where the user checks on the signer. One
  manufacturer's firmware working with the app can't fake an address checked on signers from two
  manufacturers.
- **A bad signer** can leak only its own share. Section 7 keeps that share off the blockchain. An
  app working with the bad signer gets that one share anyway, which is still fewer than *t*.
- **A signer must stay safe even with a bad app.** It never uses a nonce twice. It saves its nonce
  state before any signature share leaves, and never returns to an earlier nonce
  ([frostsnap#694](https://github.com/frostsnap/frostsnap/issues/694)).
  [Signer Protocol v2](#signer-protocol-v2) enforces this rule by letting the signer open a fresh
  nonce generation at every start, restore and import. Under v1, a lying wallet can still cause a
  rolled-back or copied signer to reuse a nonce.
- **Shared code.** Signers built on the same libraries share their bugs. This protocol doesn't
  require any one implementation, and closer alignment with BIP 445 (section 9) would let signers
  share less code.

## 9. BIP 445 and ChillDKG

Frostsnap uses these parts of `schnorr_fun` 0.13:

- **Keygen.** Keygen uses `schnorr_fun::frost::chilldkg::certpedpop`, certified with VRF proofs
  (`certpedpop::vrf_cert::VrfCertScheme<Sha256>`, scheme id `cert-vrf-v0`,
  `frostsnap_core::message::keygen::VRF_CERT_SCHEME_ID`).
- **Signing.** Signing uses FROST from `schnorr_fun::frost`, which produces BIP 340 signatures.
- **Nonces.** Frostsnap makes nonces ahead of time in nonce streams
  (`frostsnap_core/src/nonce_stream.rs`, `frostsnap_core/src/device_nonces.rs`).

This document makes no claim of compatibility with BIP 445 (FROST signing) or the ChillDKG draft.
These questions are still open:

- [ ] Does `schnorr_fun`'s FROST signing compute nonce commitments, binding factors, the challenge
      and signature shares as BIP 445 specifies? Does it use the same tagged hashes, encodings
      and even-y handling?
- [ ] Do Frostsnap's nonce streams, made ahead of signing and replenished with each signature,
      meet BIP 445's requirements for nonce generation?
- [ ] How do Frostsnap's tweaks and derivation (`frostsnap_core/src/tweak.rs`, `MasterAppkey`)
      relate to BIP 445's tweak handling?
- [ ] How does `certpedpop` relate to ChillDKG's SimplPedPop, EncPedPop and CertEq, given it
      certifies with VRF proofs?
- [ ] How does encrypting each share to the signer's `DeviceId` key compare with EncPedPop's share
      encryption?
- [ ] Do share indices and the encodings of shared keys and share images match?
- [ ] Does ChillDKG's recovery data correspond to anything Frostsnap keeps, and how does
      Frostsnap's backup format (`frost_backup`) relate to that recovery data?
