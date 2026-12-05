# Laptop signer

## Parked

The egui laptop app is parked. Its code stays in the repository and still builds and tests,
but no more work is planned on the app and it is not recommended for real funds. Its GUI library
copies secrets it can't wipe. The laptop signer returns as OpenFROST Signer OS, a dedicated
Linux image using `ofw-ui`, TPM sealing and PSBT-style signing. The
[roadmap](../roadmap.md#signer-os) records the new plan.

The rest of this note retains the egui design and its technical details as history. Phase 8a is
built and merged. Phase 8b's offline envelope continues for setup and recovery, and phase 8c's
QR codec moves into a shared crate. Signing moves to PSBTs as described in
[the phone design](phone-signer.md#signing-exchange). Phases 8d, 8e and 8f are dropped. Later egui
screens, camera backends and app changes described below remain abandoned proposals. The sizes
were measured with the test harness on the protocol branch at `ebb5996`.

## Intent

The laptop signer is a FROST signer for a laptop with no network, such as an old laptop with its
Wi-Fi turned off or its Wi-Fi card removed. Like the Pi signer, it holds one share of a Frostsnap
wallet. It reaches the Frostsnap app by the links air-gapped wallets already use. Animated QR codes
go in both directions, files travel on a USB stick or an SD card, and a serial cable joins the
laptop to the app's computer. It was the second OpenFROST reference signer, built on the same
`signer-core`, and manufacturers of air-gapped signers can build on its code.

## Goals

1. **Every flow over every link.** Every Signer Protocol v1 flow works over every link. That
   covers naming, keygen, nonces, signing, address checks, showing and checking a backup,
   restoring, and erasing. Over the serial cable the signer speaks the live protocol, unchanged.
   Over QR codes and files it sends the same messages inside an offline envelope.
2. **One offline format.** A file holds the same bytes as the QR code. Both carry only the
   protocol's existing messages, so going offline adds a link and no new protocol.
3. **One exchange per signature.** Pre-shared nonces keep a signature to one request and one
   reply. The user scans the request into the signer, confirms, and the app scans the reply.
4. **The Pi signer's safety.** The signer shows what it will do before it acts, saves nonce state
   to disk before a share leaves, and seals its state under a device password.
5. **A reusable driver.** The offline driver goes into `signer-core`, so any manufacturer's
   air-gapped signer can use the driver.

## Scope

These are outside version 1.

- **PSBT signing for other wallets.** FROST signing needs the coordinator's nonce choice and its
  share-decryption contribution, and a PSBT can't carry those yet. FROST PSBT fields are the
  fourth goal's work. Until then the Frostsnap app is the coordinator.
- **Coordinating.** The signer never acts as a coordinator.
- **Nostr.** The remote link over Nostr is out of scope.
- **Self-update.** Updates come as a verified release, copied over on a USB stick.
- **Phones.** Phones aren't offline signers in this design.
- **Encrypted envelopes.** Envelopes stay plain (decision 3 at the end of this note).

### Rules

- The signer never puts a secret in a reply, a file or a QR code. Backup words appear only on the
  laptop's screen.
- It never makes a reply that needs the user's answer before the user answers on the laptop.
  Replies that need no answer, such as a nonce top-up, go out automatically.
- It never shares a laptop with a second signer or with the Frostsnap app. Two signers on one
  laptop hold two shares in one place, and a signer beside the app lets one computer hold a share
  and draw the screen that should check the app's requests. Either one weakens the threshold.
- It adds no new messages and no new FROST, nonce or derivation logic. All of that comes
  from `frostsnap_core`, through `signer-core`.
- It never takes another QR code or file as a request, such as a PSBT, an address or another UR
  type.

## Constraints

- **Shared core.** `signer-core` stays as it is (`Flows`, `SignerUi`, `StateDir`, `Session`), and
  the security rules in its README apply here unchanged.
- **Toolkit.** The window uses egui, through eframe. The signer is Rust-native, so the design ruled
  out Flutter and Go. egui won over iced for these reasons.
  - `signer-core` puts a prompt up and polls for the answer, which suits an immediate-mode window
    that draws the current prompt.
  - egui has built-in screen-reader support through AccessKit on Linux, macOS and Windows, and has
    had it for years. iced's support has lagged. Accessibility is not optional.
  - A camera preview and an animated QR code are each one texture upload per frame.
  - `egui_kittest` tests screens headlessly and finds widgets by their accessible names.
  - iced's Elm architecture is at its best in large apps with a lot of state. This app has about
    six screens, and its state machine already lives in `signer-core`.
- **Renderer.** The window draws with glow (OpenGL), which runs on old laptops and needs less than
  wgpu (decision 23 in [decisions.md](../decisions.md)).
- **Platforms.** Linux and macOS come first, and Windows comes later. The signer builds with the
  workspace's pinned toolchain.
- **Pure Rust parsers.** Anything that parses input from outside, such as QR codes, URs, JPEG
  frames and envelopes, is pure Rust, with no C decoders.
- **Upstream first.** The envelope and the app's offline support go to frostsnap as an issue with
  a draft PR. The envelope types live in `frostsnap_comms`, so both sides share one implementation.
- **USB identity.** Apart from Frostsnap's own USB ids, the app opens a serial port only when its
  USB product string is exactly `FROST Signer`. The adapter on the app's side carries that string.
  The laptop's adapter can be any adapter.

## Architecture

```text
laptop, no network
  signer-laptop (egui) ── SignerUi ── signer_core::Flows ── StateDir (sealed)
        │                                   ▲
        ├─ camera → QR → UR ─┐              │
        ├─ file ─────────────┼→ envelope → offline::Exchange ─→ reply → UR → QR on screen / file
        └─ serial port ──────────────────→ session::Session (the live protocol)
```

Phase 8a built the serial path. The session runs on a thread of its own, and the window draws the
session's current prompt (decision 18 in [decisions.md](../decisions.md)). The camera, file and
envelope paths are phases 8b and 8c.

### Envelope

The offline envelope carries exactly the protocol's messages, and nothing new.

| Flow | Request (app to signer) | Reply (signer to app) | Exchanges |
| --- | --- | --- | --- |
| Pairing | none | A *hello* with the announcement, then `SetName` or `NeedName` | one way |
| Keygen | 1 `KeyGen(Begin)`, 2 `KeyGen(CertifyPlease)`, 3 `KeyGen(Check)`, 4 `Naming(Preview)` + `KeyGen(Finalize)` + `Signing(OpenNonceStreams)` | 1 `KeyGen(Response)`, 2 `KeyGen(Certify)`, 3 `KeyGen(Ack)`, 4 `SetName` + `Signing(NonceResponse)` | 4 |
| Nonce top-up | `Signing(OpenNonceStreams)` | `Signing(NonceResponse)` | 1 |
| Signing | `Signing(RequestSign)` | `Signing(SignatureShare)`, with its nonce top-up | 1 |
| Address check | `ScreenVerify(VerifyAddress)` | none | one way |
| Show backup | `Restoration(DisplayBackup)` | `Misc(BackupRecorded)` | 1 |
| Check backup | `Restoration(CheckBackup)` | `Misc(BackupChecked)` | 1 |
| Held shares | `Restoration(RequestHeldShares)` | `Restoration(HeldShares2)` | 1 |
| Restore | 1 `Restoration(EnterPhysicalBackup)`, 2 `Naming(Preview)` + `Restoration(SavePhysicalBackup2)`, 3 `Restoration(Consolidate)` | 1 `PhysicalEntered`, 2 `PhysicalSaved` + `SetName`, 3 `FinishedConsolidation` | 3 |
| Erase | `DataErase` | `Misc(EraseConfirmed)` | 1 |

- **Exclusions.** A request never holds `AnnounceAck`, `Cancel` or the Frostsnap-only bodies
  (`Upgrade`, `GenuineCheck`, `_LegacyChallenge`). Offline, the flow-id rule below drops an
  abandoned flow, so no `Cancel` is needed. A signer ignores any of these bodies in an envelope.
- **The name.** `Naming(Preview)` goes right before `KeyGen(Finalize)` or
  `SavePhysicalBackup2`, in the same request. The signer keeps a pending name in memory only, so the
  name must not have to survive between exchanges.
- **Debug text.** A reply may carry `Debug` text for the app's log, as on the wire.

The envelope has this layout.

```text
offset  size  field
0       6     magic: "frost" 0xff  (66 72 6f 73 74 ff)
6       1     envelope version: 0x01
7       1     kind: 0x00 request (app → signer), 0x01 reply (signer → app)
8       …     body: an OfflineRequest or OfflineReply, bincode with BINCODE_CONFIG
len−4   4     check: the first 4 bytes of SHA-256 over every byte before it
```

```rust
struct OfflineRequest {
    protocol: SignerProtocolVersion,        // what the app speaks to this signer
    to: DeviceId,                           // the one signer it is for
    flow: FlowId,                           // 16 random bytes, one per flow in the app
    messages: Vec<WireCoordinatorSendBody>, // 1 to 16, each EncapsV0
}

struct OfflineReply {
    announcement: SignerAnnouncement,       // as in AnnounceSigner, protocol included
    from: DeviceId,
    in_reply_to: Option<RequestId>,         // None only in a hello
    messages: Vec<WireDeviceSendBody>,      // 0 to 16, each EncapsV0
}
```

`RequestId` is the SHA-256 of the whole request envelope, check included. The shape follows from
three choices.

- **The wire's own bodies.** Each `EncapsV0` is a length followed by the body. A signer skips a
  body it can't decode, as it skips one on the wire, so the protocol's compatibility rules carry
  over unchanged.
- **Bincode inside a fixed binary header.** Every body is bincode already, and CBOR for 60
  bytes of header would add a second encoding for no gain. The language-neutral spec and its JSON
  vectors cover the envelope with the rest of the protocol.
- **The magic first.** The magic comes first, as `psbt 0xff` comes first in a PSBT. A reader
  recognizes a file by its bytes, never by its name.

**Handshake**

- **No magic bytes, ack or 5-second rule.** On the wire, these find where frames start and keep an
  old app from misreading a signer. An envelope delimits itself, and the signer never sends
  anything unasked.
- **Pairing.** The signer shows a *hello*, which is a reply with no `in_reply_to`. It carries the
  announcement, the signer's id, and `SetName` or `NeedName`, exactly what the signer sends after
  the ack on the wire. The app checks the announcement by the protocol's rules and stores the
  signer as an offline signer. Every request needs the signer's id, so pairing comes first.
- **Replies name their signer.** Every reply carries `from` and the full announcement. The app
  accepts a reply only when `in_reply_to` names a request the app issued and hasn't closed, and
  `from` is that request's `to`. On the wire the app believes `from` only on the port where the
  signer announced. Offline, the request plays the part of the port.
- **Requests name their signer.** The signer accepts a request only if `to` is its own id.
  Otherwise it says "This request is for a different signer."
- **A flow is a connection.** A request with a new flow id starts a new connection, and the signer
  drops whatever was in progress, as it drops it when the app's magic bytes arrive after the ack
  (`Flows::reset`). A request with the same flow id continues that connection. The four keygen
  exchanges share one flow id, and the next request of any other flow drops an abandoned keygen.
- **Keygen in memory.** Keygen state lives in memory, as on every signer. If the laptop signer
  restarts in the middle of keygen, the next keygen request fails cleanly, and the user starts
  wallet creation again.
- **Versions.** The request names the protocol version the app speaks. The signer refuses one it
  doesn't support with "This request needs a newer version of this signer." The reply's
  announcement names the signer's version, and the app refuses an unsupported one, as over USB.

**Integrity**

- **Corruption.** The 4-byte check catches a damaged envelope, and UR's CRC-32 also checks each QR
  part. The signer refuses a damaged envelope before it decodes any of the body.
- **Binding.** `in_reply_to` is the hash of the exact request. A reply can't be replayed against
  another request, and the app ignores a duplicate.
- **No signatures.** Envelopes add no signatures. The app already checks everything
  that matters cryptographically, such as keygen certificates and each signature share against
  the signer's share image. What stays unauthenticated, such as a name or "backup recorded", is no
  easier to forge than over USB. The only place to forge it is the online computer, which runs
  the app anyway.

An envelope is at most 64 KiB and holds at most 16 messages. Each body decodes under
`BINCODE_CONFIG`'s 32 KiB limit, as on the wire. A 30-input signing request is under 6 KiB. The
largest common reply, a four-stream nonce top-up, is 8 KiB. A list of held shares or a backup's key
grows with the number of wallets and their threshold, so the limits still apply to those replies.
Readers check the limit before they read a file, and before a QR decoder allocates memory.

### QR codes

- **BC-UR.** Codes use BC-UR (Blockchain Commons, BCR-2020-005), which Sparrow, Keystone and the
  Frostsnap app already use for PSBTs. The type is `ur:frost-envelope`, and its payload is a CBOR
  byte string holding the envelope's bytes, as `crypto-psbt` holds a PSBT. The type goes into
  Blockchain Commons' UR type registry (BCR-2020-006) once the envelope is finalized in OpenFROST. The
  name says FROST, so nobody mistakes it for a Gordian Envelope (`ur:envelope`).
- **Fountain codes.** A payload longer than one fragment becomes an animated multipart UR. With
  fountain codes the receiver needs about as many good frames as there are fragments, in any
  order. A missed frame costs one more frame, and never another full loop.
- **Fragment sizes.** The app shows the signer 200-byte fragments. In alphanumeric mode that is
  about QR version 11 (61 × 61 modules), which a fixed-focus 720p webcam can read off a phone. The
  signer shows the app 400-byte fragments, the size the app uses for PSBTs, because a laptop
  screen is large. "Easier to scan" on the signer switches to 200 bytes, with twice the frames and
  bigger squares. The signer draws its codes in uppercase, so they fit alphanumeric mode, with
  error correction L and a new part every 100 ms. The app's `AnimatedQr` uses error correction L
  and 100 ms too, but draws its codes in byte mode.
- **Crates.** The signer uses `ur` at the revision the app pins (nickfarrow/ur-rs `2e267e5`), so
  both ends share one fountain implementation. It draws codes with `qrcode` and reads them with
  `rqrr`, like the app.

These are the fewest frames possible, with every frame read. They allow 100 bytes for the
envelope and use the `ur` crate's own fragmenter. Body sizes are bincode bytes.

**Signing with 2 outputs**

| Inputs | Request | Frames at 200 B | Reply | Frames at 400 B |
| ---: | ---: | ---: | ---: | ---: |
| 1 | 483 B | 3 | 2.1 KB | 6 |
| 2 | 663 B | 4 | 2.1 KB | 6 |
| 5 | 1.2 KB | 7 | 2.2 KB | 6 |
| 10 | 2.1 KB | 12 | 2.4 KB | 7 |
| 20 | 3.9 KB | 21 | 2.7 KB | 7 |
| 30 | 5.7 KB | 30 | 3.0 KB | 8 |

- **Requests.** A request is about 300 + 180 × *N* bytes for *N* inputs. Each input costs 66 bytes
  of nonces and about 114 bytes of transaction template. 65 of those bytes are the master appkey,
  repeated for every input. A protocol v2 could drop the repeat, and
  [adoption.md](adoption.md) tracks the change.
- **Replies.** A reply is about 2,040 + 32 × *N* bytes. Almost all of it is the 30-nonce top-up
  that `frostsnap_core` sends with every signature.
- **The limit.** 30 inputs is today's limit, because one stream holds 30 nonces
  ([frostsnap#244](https://github.com/frostsnap/frostsnap/issues/244)). Beyond that, option C in
  [nonces.md](nonces.md) adds an exchange. 100 inputs would take about 18 KB, or 92 frames, which
  is a job for files and the cable.
- **Time.** At 10 parts a second, with a third more frames for misses, a 10-input request scans in
  about 2 s and its reply in about 1 s.

**Keygen for 2-of-3 / 3-of-5 wallets**

| Exchange | Request | Frames at 200 B | Reply | Frames at 400 B |
| --- | ---: | ---: | ---: | ---: |
| 1, Begin to Response | 164 / 230 B | 2 / 2 | 280 / 377 B | 1 / 2 |
| 2, CertifyPlease to Certify | 672 / 1,029 B | 4 / 6 | 116 B | 1 |
| 3, Check to Ack | 540 / 800 B | 4 / 5 | 51 B | 1 |
| 4, Preview + Finalize + OpenNonceStreams to SetName + NonceResponse | about 105 B | 2 | 8.0 KB | 21 |

Every other flow (pairing, address, backup, restore and erase) fits in 1 or 2 frames each way in
a typical wallet. The
last keygen reply takes about 3 s to scan.

The camera needs a capture API on each system.

| OS | API | Crate |
| --- | --- | --- |
| Linux | V4L2 | `v4l` 0.14, through Frostsnap's `frostsnap_desktop_camera` |
| Windows | Media Foundation | `windows` 0.58, through `frostsnap_desktop_camera` |
| macOS | AVFoundation | `objc2-av-foundation`, as a new backend for `frostsnap_desktop_camera` |

- **Frostsnap's camera crate.** The app ships `frostsnap_desktop_camera` (MIT OR Apache-2.0) to
  scan QR codes on Linux and Windows. On macOS the app uses Flutter's `mobile_scanner` instead.
  Reusing the crate gives both sides one camera stack, fixed once. The macOS backend is new work,
  and useful upstream too.
- **A grayscale output.** Today the crate turns every raw frame into a JPEG, and the app decodes
  that JPEG back to pixels to find the QR code. The signer asks for YUYV or NV12 and reads the luma
  plane directly. That is faster, and it keeps a JPEG decoder out of the path. A pure-Rust decoder
  handles a camera that only gives MJPEG.
- **`nokhwa`.** One crate for all three systems was considered and rejected, because Frostsnap's
  crate already does this job in production, and sharing it keeps fixes flowing both ways.
- **Packaging.** macOS needs `NSCameraUsageDescription`, so the signer ships as an `.app` bundle.

### Files

- **One envelope per file.** A file holds one binary envelope, the same bytes as the QR payload.
  The extension is `.frost`, and the MIME type is `application/octet-stream` until a vendor type
  is registered. Readers go by the magic bytes, never by the name or the MIME type.
- **Names.** Following the PSBT-tool habit of a request with its reply beside it, the app writes
  `<signer>-<what>-<id8>.frost`, such as `Vault-sign-3f2a9c1e.frost`. The signer writes
  `<signer>-<what>-<id8>-reply.frost`, such as `Vault-sign-3f2a9c1e-reply.frost`. `<id8>` is the
  first 8 hex digits of the request id. Names only help people and file pickers, and the content
  decides. Unlike a PSBT, nobody edits the request in place, and the reply is a new, small file.
- **The stick.** Only request and reply files go on the stick, and a file picker finds them at the
  stick's top level. Nothing on the stick is secret. A request does carry the wallet's public key
  (`rootkey` and the master appkey), so a lost stick reveals the wallet's addresses, like a lost
  xpub. Once the reply is in, both sides offer to delete the files.
- **Writing.** A file is written to `<name>.tmp`, fsynced and renamed. A write never overwrites a
  file, and adds a `(2)` suffix in its place. Then the signer tells the user "Eject the stick
  before unplugging."
- **Reading.** Files open through the system's file dialog (`rfd`). A file over 64 KiB is refused
  without being read.

### Cable

Phase 8a built the cable, and [the laptop signer's README](../../crates/signer-laptop/README.md)
explains how to wire and use the cable.

- **The live protocol.** `signer-core`'s `Session` runs over a `Transport` built on the
  `serialport` crate, with the magic bytes, `AnnounceSigner` and the wait for the ack. It works
  with the app from the protocol branch with no change to the app.
- **Wiring.** Two USB-serial adapters join TX to RX in both directions and ground to ground. The
  power pins stay unconnected. Both adapters use the same logic level, 3.3 V.
- **The product string.** The adapter on the app's side has the product string `FROST Signer`. FTDI
  chips (programmed with `ftdi_eeprom`) and the CP2102N can be reprogrammed. Many CH340 variants
  have a fixed string. The app's filter (`is_signer_port` over `DesktopSerial`) accepts any USB
  serial port with that string. The laptop's adapter can use any chip, because the user picks its
  port.
- **The line.** The line runs at 19200 baud, 8N1, the app's setting (`BAUDRATE`). Over CDC-ACM the
  rate is ignored, but a real UART enforces the rate. 19200 baud is about 1.9 KB/s, so the 8 KB
  nonce top-up takes about 4 s, and a 30-input request about 3 s.
- **The reset signal.** A serial adapter stays on the bus when the signer behind it stops. The
  cable sends the reset signal whenever it takes up or lets go of a port, so the app drops the old
  session and starts again (decision 20 in [decisions.md](../decisions.md)). The port is remembered
  beside the state directory (decision 21).
- **Windows.** The app on Windows can't see product strings, so the cable works only with the app
  on Linux or macOS.

### Driver

The offline driver is a new module, `signer_core::offline`, beside `session`.

```rust
pub struct Exchange<U> { /* Flows<U>, the current flow id */ }

impl<U: SignerUi> Exchange<U> {
    /// The pairing code: a reply with no `in_reply_to`.
    pub fn hello(&self) -> Envelope;
    /// Checks a request, then hands its messages to `Flows::handle`.
    pub fn accept(&mut self, request: &[u8]) -> Result<(), Refused>;
    /// Waiting, Reply(Envelope), NothingToSend or Erase.
    pub fn poll(&mut self) -> io::Result<Progress>;
}
```

- **`accept`.** It checks the envelope's magic, version, check, size, `to` and protocol. On a new
  flow id it resets `Flows`. Then it hands each message to `Flows::handle`.
- **`poll`.** It runs `Flows::poll`, for the nonce work and the user's answer, and collects every
  `Send` into one reply. The reply exists only once nothing is pending, after the user has
  answered and the nonces are made.
- **Erase.** An erase works like `Session::erase`. It wipes the state, replies
  `EraseConfirmed`, and goes back to setup with a new device id.
- **Lower layers.** `Flows`, `SignerUi` and `StateDir` don't change. The window shows the
  envelope errors ("not a request", "damaged", "for a different signer", "needs a newer signer")
  before anything reaches `Flows`.

### Window

`signer-laptop` is an eframe binary that implements `SignerUi`.

- **State.** The state directory lives in the system's local app data. On Linux it is
  `$XDG_DATA_HOME/openfrost-signer/state`. On macOS it is
  `~/Library/Application Support/org.openfrost.signer/state`, excluded from Time Machine. On
  Windows it will be `%LOCALAPPDATA%\OpenFROST\Signer`, which is local, never roaming, and never in
  a OneDrive folder. `--state <dir>` runs the signer on another state directory.
- **One signer per laptop.** The signer uses one state directory, and `StateDir` locks the
  directory.
- **Announcement.** The signer announces the manufacturer `OpenFROST` and the model `Laptop Signer`.

## Screens

**Phase 8a**

1. **Setup.** At first start the user chooses a device password and types it twice, under a
   one-line definition of a device password.
2. **Unlock.** The user enters the device password at every start. The signer locks after 10
   minutes without input in the window, and when the user clicks **Lock**.
3. **Home.** The home screen shows the signer's name and short id, whether the app is connected,
   and the cable's port.
4. **Prompts.** Each prompt shows what the request asks, and nothing happens until the user
   answers on the laptop.

**Phases 8b and 8c**

1. **Pairing.** After setup, "Add this signer to the Frostsnap app" offers the pairing code as a QR
   code, "Save to file…", or the cable.
2. **Home.** The home screen also lists the keys the signer holds, and offers **Scan request**,
   **Open request file** and "Show pairing code".
3. **Scanning.** The scan screen shows the camera preview and a progress bar. Anything that isn't
   a `frost-envelope` gets a plain answer, such as "This is a PSBT. Open it in the Frostsnap app,
   then scan the request the app shows."
4. **Steps.** Flows with several exchanges show a step, such as "Wallet creation, step 2 of 4".
5. **Reply.** The reply screen says "Scan this with the Frostsnap app" above the animated QR code,
   with "Save to file…" and "Done". A request that needs no reply, such as an address check, says
   "The app needs no reply".

Every prompt shows what protocol section 6 asks for, through `SignerUi`.

- **Keygen.** The prompt shows the wallet name, the threshold, the number of signers, and the
  check code to compare with the app and every other signer.
- **Signing.** The prompt shows each output's full address in groups of four with its amount,
  marks change as change, and shows the fee and the fee rate. A banner warns when the network
  isn't mainnet.
- **Address.** The prompt shows the address and its index.
- **Backup.** The signer asks first, then shows the share number and 25 words, then asks whether
  the user has written down the words.
- **Restore or check.** The user enters the words, with completion from the `frost_backup` word
  list.
- **Erase.** The user types the signer's name to confirm, or the word `erase` if it has no name.

Three rules hold for every prompt.

- Text from the app is shown inert. Control characters, bidirectional overrides and other hidden
  characters are replaced.
- No button is the default, so Enter signs only after the user moves to **Sign** with Tab.
- Input meant for an earlier screen can't answer a prompt. A prompt's buttons work only once it has
  been up for 0.6 s (decision 19 in [decisions.md](../decisions.md)).

The abandoned Frostsnap app proposal described the following flow. In that proposal,
"Add offline signer" scans the signer's pairing code,
and the signer then appears with an "Offline" tag. Where a USB signer would act by itself, an
offline one gets an exchange card. The card first says "Show this to Vault", with the QR code and
"Save file…". Then it says "Scan Vault's reply", with the camera and "Open file…".

## App

The upstream app plan below is dropped. It remains a record of the proposed integration.
OpenFROST Wallet will implement phone exchanges, and no Frostsnap app changes are planned.

1. **The envelope in `frostsnap_comms`.** The crate gets the envelope's types, encoding and
   decoding with the limits, JSON test vectors, and a new section, "9. Offline exchange", in
   `docs/signer-protocol.md`. Both sides share this code.
2. **Stored offline signers.** Today a signer's manufacturer and model live only with a live
   connection. An offline signer is never connected, so the app must store its id, announcement and
   name. That takes a new record and a migration.
3. **Pairing.** "Add offline signer" reads a hello from a QR code or a file, and checks it as it
   would check an `AnnounceSigner`.
4. **One exchange component.** Every flow uses one component. It shows a request as an animated QR
   code with "Save file…", and takes the reply with the camera or "Open file…". It checks
   `in_reply_to` and `from`. It hands the reply's bodies to the coordinator as if they came from
   that signer's port. It keeps outstanding requests with their session, so a reply scanned after
   the app restarts still lands. It reuses the app's existing components. `PsbtQrDecoder` becomes a
   general UR decoder that returns a PSBT or an envelope by UR type, with the caps from the
   security section. `QrEncoder` and `AnimatedQr` take the UR type and fragment size as parameters.
   `NativeCameraWidget` (Linux and Windows) and `MobileCameraWidget` (macOS and mobile) stay
   unchanged. `FilePicker` opens and saves files, as on the PSBT page.
5. **Each flow's offline step.** Signing picks the offline signer, does one exchange, then says
   "Vault signed". An address check shows the request, and the user compares on the laptop. Showing
   a backup takes one exchange, and checking it takes one more exchange. Wallet creation takes four
   exchanges per offline signer, with the nonce top-up in the last, while USB devices continue
   automatically. Restoring a share into an offline signer takes three exchanges. An erase takes one
   exchange, and then the app forgets the signer. The app offers a nonce top-up when an offline
   signer runs low, but the top-up in every signature reply keeps it full day to day.
6. **The unanswered-request rule.** The nonce section below explains the rule.
7. **Nothing new for the cable.** The product-string discovery from protocol v1 already finds the
   cable.

## Security

### Network

The signer doesn't check for a network, and it runs with or without a network connection (decision 1
at the end of this note). Users judge their own threat and take the laptop offline by hand. The
signer's README explains how, from turning radios off and unplugging Ethernet to removing the Wi-Fi
card for a stronger gap.

### Inputs

The online computer chooses every pixel the camera sees and every byte on the stick. The design
assumes it is hostile.

- **Pure-Rust decoders.** The signer decodes with `rqrr`, `ur`, and a pure-Rust JPEG decoder only
  for MJPEG cameras, in a worker thread. A panic there drops the scan and leaves the signer
  running.
- **Capped UR parts.** `ur-rs` trusts the sequence count a part declares. For a mixed part it builds
  a table that size (`choose_fragments` in `fountain.rs`), so one forged frame that claims four
  billion fragments exhausts memory. The signer parses each part's header first. It refuses the part
  unless the declared message length is at most 64 KiB and the sequence count is exactly the ceiling
  of the message length divided by the part's fragment length. The app's PSBT scanner hands parts
  straight to the decoder today, so it has the same weakness
  ([frostsnap#705](https://github.com/frostsnap/frostsnap/issues/705)).
- **One type.** Only `ur:frost-envelope` parts reach the decoder. One envelope comes per scan, and
  the signer checks it before it decodes the body.
- **The camera.** The camera runs only on the scanning screen.
- **Attack surface.** A USB stick is the widest surface, because the system parses its file system
  and a malicious stick can pose as a keyboard. QR codes are the narrowest. The cable sits between
  them, as a fixed adapter that never leaves the desk. The docs rank the links in that order.
  Windows users should turn off AutoPlay.

### State

The state is sealed by `signer-core`'s `StateDir`. There is one state directory, sealed with
ChaCha20-Poly1305 under a key from the device password (Argon2id, 64 MiB). The signer asks for the
device password at every start, and always calls it the "device password", never a
"passphrase".

Laptops add two defences. The signer locks itself after 10 minutes without input in its window.
It keeps its state directory out of Time Machine on macOS, by writing the extended attribute that
`tmutil addexclusion` writes (decision 22 in [decisions.md](../decisions.md)). On Linux the user
excludes it from their backup tool, and on Windows the state will stay out of roaming profiles and
synced folders.

### Nonces

- **On disk first.** Nonce state is on disk before a share leaves, as in `signer-core`, for QR
  codes, files and the cable alike. No reply exists before the nonce state is on disk.
- **A lost reply is safe.** `frostsnap_core` keeps a session's shares in its nonce slot. Scanning
  the same request again returns the same shares and uses no new nonce, as long as no later
  session has used that stream. That holds after a crash, after a restart, and when nobody scanned
  the reply.
- **An abandoned request is the offline hazard.** Offline, a user can let the signer sign and then
  never bring the reply to the app. The app's view of that nonce stream is then behind the signer's
  view. Once the fix tracked by [frostsnap#697](https://github.com/frostsnap/frostsnap/pull/697)
  is included in the pinned fork, the signer
  never hands out nonces below the app's index, and it refuses an index it has already used. The app
  must not plan the next session on a stream whose last offline request went unanswered. An
  `OpenNonceStreams` for that stream, bundled into the next exchange, must reconcile it first.
  Abandoned requests are routine offline, so the app-side follow-up to
  [frostsnap#694](https://github.com/frostsnap/frostsnap/issues/694), retiring streams that can't be
  refilled, matters more here than over USB.
- **Rollback and copies.** Laptops get backed up, imaged and cloned more readily than a Pi's SD
  card. The design keeps the state directory out of backups, and tells the user plainly "Never
  restore this laptop from a backup or image to recover the signer. Restore the share from its
  backup words." Fresh nonce streams require a fix in the pinned fork (frostsnap#694).
  Phone integration must resolve the same rollback problem.
- **Randomization.** Randomizing every signing session stays the app's duty, unchanged
  ([protocol section 7](../protocol.md#7-randomization)).

### Leaks

Replies hold only what the wire would carry. That is keygen inputs and certificates, nonces,
signature shares, names, and acknowledgements. Backup words appear only on screen. Requests left on
a stick reveal the wallet's public key, as the files section explains.

## Tests

No test needs hardware, except the hands-on tests.

**Phase 8a**

- **End to end.** The session, its cable and the prompts run against the app's real
  `UsbSerialManager` over an in-memory serial line. The whole window runs the same way, from the
  device password to the app connecting and an erase.
- **Screens.** `egui_kittest` puts every prompt on screen and clicks and types into it by
  accessible name. The tests cover arming, focus and Enter, inert text, the word picker, and a
  name for every control.
- **Parts.** Other tests cover the cable's reset signal, answers counted once and only for their
  screen, word completion, port listing, the state directory, and the serial link over a
  pseudo-terminal.

**Phases 8b and 8c**

- **Envelope.** The tests use JSON byte vectors quoted in the spec and round trips. They check
  refusals of a wrong magic, version or kind, a bad check, a truncated envelope, an envelope over
  64 KiB and one with over 16 messages. An unknown body inside is skipped, as on the wire, and a
  file's bytes equal the QR code's payload.
- **End to end through envelopes.** `frostsnap_core`'s coordinator, stand-in `FrostSigner`s and
  this signer pass every message through encode, bytes and decode. The tests cover pairing, a
  2-of-3 keygen in four exchanges with the nonce top-up in the last, signing with the aggregated
  signature checked, an address check, showing and checking a backup, a restore with
  consolidation, and an erase with a new id afterwards.
- **Binding.** The tests refuse a reply to another request, a reply from another id, a duplicate
  reply, and a request for a different signer. A new flow id drops a keygen in progress, and an
  old keygen request after a restart fails cleanly.
- **Nonces.** A lost reply followed by the same request gives identical shares and uses no index
  twice. After an abandoned request the app never plans on that stream until it is reconciled.
  `signer-core`'s two rollback tests run through envelopes too.
- **QR codes.** Codes are encoded, drawn and read back with `rqrr` at both fragment sizes. Decoding
  works with random frames dropped and reordered. A forged part with a huge sequence count is
  refused before anything is allocated.
- **Fuzzing.** `cargo fuzz` covers envelope decoding, UR part ingestion, and QR decoding on
  arbitrary images.

The hands-on tests use webcams on Linux and macOS reading the app's codes off a phone and off a
monitor, and the FTDI cable on Linux and macOS with the app from the protocol branch.

## Phases

| Phase | Scope | Status |
| --- | --- | --- |
| 8a | It built the laptop window, setup, unlock and serial cable. | It is merged and the laptop is now parked. The adapter test is no longer planned. |
| 8b | It defines the offline envelope, encoding, vectors and core exchange driver. | It continues as the protocol between OpenFROST Wallet and phone signers. Laptop file support is parked. |
| 8c | It defines the bounded UR codec, QR encoding and decoding, and fuzzing. | The codec moves into the shared `signer-qr` crate for both phone apps. Laptop camera work is parked. |
| 8d | It proposed offline support in the Frostsnap app upstream. | It is dropped. No upstream Frostsnap changes are planned. |
| 8e | It proposed a hands-on Pi and laptop test with a Frostsnap device on signet. | It is dropped. |
| 8f | It proposed Windows support and packaging for the laptop signer. | It is dropped. |

Phase 8b lands before phone integration. The [phone phases](phone-signer.md#phases) replace the
remaining laptop work. Fixes to shared Frostsnap crates go openly into the pinned fork.

## Decisions

These decisions record the original laptop plan. The upstream PR and Windows plans are dropped.

1. **No air-gap check.** The design weighed three options. The signer could (a) refuse while any
   radio is on or any link is up, (b) refuse whenever network hardware exists at all, or (c) warn
   only. Most laptops have soldered-in Wi-Fi, which (b) would rule out, and software can't check
   everything that matters. The project chose none of the three options. Users judge their own
   threat and turn network access off themselves, so the signer doesn't detect or refuse networks,
   and the docs explain how to take a laptop offline. The same rule applies to the Pi signer, which
   has no runtime check, though its setup still turns Wi-Fi and Bluetooth off by default (decision
   15 in [decisions.md](../decisions.md)).
2. **Public names.** The names are `ur:frost-envelope`, `.frost` files, and the magic `frost 0xff`.
   Once wallets adopt these names, they are hard to change. They are vendor-neutral, like the
   product string `FROST Signer`, and they stay clear of Gordian Envelope's `ur:envelope`.
3. **Plain envelopes in v1.** A request on a lost stick reveals the wallet's public key, like a lost
   xpub. Encrypting requests to the signer's device key would hide it, but both sides
   would need a new key agreement, it gains nothing for QR codes, and PSBT files have the same
   exposure. So envelopes stay plain in v1, users delete the files after use, and the question
   comes back with the PSBT work of the fourth goal.
4. **The first upstream PR.** The first PR covers pairing, signing and address checks. Wallet
   creation goes over the cable, which already works. The other flows come in later PRs. That is
   the smallest PR that makes the laptop useful day to day, and it is small enough for the
   maintainers to review quickly. Keygen's four-exchange screens deserve a separate PR.
5. **Platforms.** Linux and macOS come first, and Windows comes later. Linux is the usual air-gap
   system, and macOS needs the new camera backend anyway. On Windows the app can't find the cable
   yet, so Windows would get QR codes and files only. Windows stays marked as untested until
   someone tests it on real hardware.

Phase 8a settled the remaining choices for the window. It uses the crate layout of a
`signer-laptop` binary in this workspace, glow as the renderer, and its own screen layouts and
wording. The abandoned phases left fragment sizes, frame rate, file dialogs, camera internals and
packaging unresolved. Phone measurements and platform choices now belong to the phone design.
