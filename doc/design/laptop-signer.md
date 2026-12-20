# Laptop signer

## Parked

The project parked the egui laptop app. Its code stays in the repository and still builds and
tests. The project plans no more work on the app and doesn't recommend the app for real funds.
Its GUI library copies secrets that the app can't wipe. The laptop signer returns as OpenFROST
Signer OS, a dedicated Linux image with `ofw-ui`, TPM sealing and PSBT-style signing. The
[roadmap](../roadmap.md#signer-os) records the new plan.

The rest of this note keeps the egui design and its technical details as history. The project
built and merged phase 8a. Phase 8b's offline envelope continues for setup and recovery, and phase
8c's QR codec moves into a shared crate. Signing moves to PSBTs, as
[the phone design](phone-signer.md#signing-exchange) describes. This historical note describes Signer Protocol v1. For the continuing offline envelope,
[Signer Protocol v2](../protocol.md#signer-protocol-v2)
([decision 51](../decisions.md#51-the-signer-names-its-nonce-streams-in-generations)) supersedes
this note's nonce flows and post-restart replay rule. It also supersedes this note's no-new-messages
promise, `frostsnap#697` plan and 30-input limit. The project dropped phases 8d, 8e and 8f, and the
later egui screens, camera backends and app changes below remain abandoned proposals. The test
harness on the protocol branch at `ebb5996` measured the sizes in this note.

## Intent

The laptop signer is a FROST signer for a laptop with no network. An example is an old laptop with
its Wi-Fi turned off or its Wi-Fi card removed. The signer holds one share of a Frostsnap wallet.
It reaches the Frostsnap app by the links that air-gapped wallets already use.

- Animated QR codes go in both directions.
- Files travel on a USB stick or an SD card.
- A serial cable joins the laptop to the app's computer.

The laptop signer was an OpenFROST reference signer, built on `signer-core`. Manufacturers of
air-gapped signers can build on its code.

## Goals

1. **Every flow over every link.** Every Signer Protocol v1 flow works over every link. The flows
   are naming, keygen, nonces, signing, address checks, backup display and check, restore, and
   erase. Over the serial cable, the signer speaks the live protocol without change. Over QR codes
   and files, it sends the same messages inside an offline envelope.
2. **One offline format.** A file holds the same bytes as the QR code. Both carry only the
   protocol's existing messages, so the offline path adds a link and no new protocol.
3. **One exchange per signature.** Pre-shared nonces keep a signature to one request and one
   reply. The user scans the request into the signer and confirms the request. The app then scans
   the reply.
4. **The core signer's safety.** The signer shows what it will do before it acts. It saves nonce
   state to disk before a share leaves. It seals its state under a device password.
5. **A reusable driver.** The offline driver goes into `signer-core`, so any manufacturer's
   air-gapped signer can use the driver.

## Scope

Version 1 excludes these features.

- **PSBT signing for other wallets.** FROST signing needs the wallet app's nonce choice and its
  share-decryption contribution, and a PSBT can't carry these values yet. FROST PSBT fields are
  the fourth goal's work. The Frostsnap app coordinates the signers until those fields exist.
- **Coordination.** The signer never coordinates other signers.
- **Nostr.** The remote link over Nostr is out of scope.
- **Self-update.** Updates come as a verified release on a USB stick.
- **Phones.** Phones aren't offline signers in this design.
- **Encrypted envelopes.** Envelopes stay plain (decision 3 at the end of this note).

### Rules

- The signer never puts a secret in a reply, a file or a QR code. Backup words appear only on the
  laptop's screen.
- The signer never makes a reply that needs the user's answer before the user answers on the
  laptop. It sends replies that need no answer, such as a nonce top-up, automatically.
- The signer never shares a laptop with a second signer or with the Frostsnap app. Two signers on
  one laptop hold two shares in one place. A signer beside the app lets one computer hold a share
  and draw the screen that should check the app's requests. Either case weakens the threshold.
- The signer adds no new messages and no new FROST, nonce or derivation logic. The messages and
  the logic all come from `frostsnap_core`, through `signer-core`.
- The signer never accepts another kind of QR code or file as a request, such as a PSBT, an
  address or another UR type.

## Constraints

- **Shared core.** `signer-core` (`Flows`, `SignerUi`, `StateDir`, `Session`) doesn't change. The
  security rules in its README apply here without change.
- **Toolkit.** The window uses egui, through eframe. The signer is Rust-native, so the design
  rejected Flutter and Go. The design chose egui over iced for these reasons.
  - `signer-core` shows a prompt and polls for the answer. This model suits an immediate-mode
    window that draws the current prompt.
  - egui has built-in screen-reader support through AccessKit on Linux, macOS and Windows. This
    support is several years old. iced's support lags behind egui's. Accessibility is not
    optional.
  - A camera preview and an animated QR code are each one texture upload per frame.
  - `egui_kittest` tests screens headlessly and finds widgets by their accessible names.
  - iced's Elm architecture is at its best in large apps with much state. This app has about six
    screens, and its state machine already lives in `signer-core`.
- **Renderer.** The window draws with glow (OpenGL), which runs on old laptops and needs less than
  wgpu (decision 23 in [decisions.md](../decisions.md)).
- **Platforms.** Linux and macOS come first, and Windows comes later. The signer builds with the
  workspace's pinned toolchain.
- **Pure Rust parsers.** Every parser of outside input is pure Rust, with no C decoders. This rule
  covers QR codes, URs, JPEG frames and envelopes.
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
session's current prompt (decision 18 in [decisions.md](../decisions.md)). Phases 8b and 8c cover
the camera, file and envelope paths.

### Envelope

The offline envelope carries only the protocol's existing messages and adds no new message.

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
  abandoned flow, so the app needs no `Cancel`. A signer ignores any of these bodies in an envelope.
- **The name.** `Naming(Preview)` goes directly before `KeyGen(Finalize)` or
  `SavePhysicalBackup2`, in the same request. The signer keeps a pending name in memory only, so
  the name must not have to survive between exchanges.
- **Debug text.** A reply may carry `Debug` text for the app's log, as on the wire.

**Layout**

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

`RequestId` is the SHA-256 of the whole request envelope, including the check. Three choices set
this shape.

- **The wire's own bodies.** Each `EncapsV0` is a length followed by the body. A signer skips a
  body that it can't decode, as on the wire. The protocol's compatibility rules therefore apply
  without change.
- **Bincode inside a fixed binary header.** Every body already uses bincode, and CBOR for 60 bytes
  of header would add a second encoding for no gain. The language-neutral spec and its JSON vectors
  cover the envelope with the rest of the protocol.
- **The magic first.** The magic comes first, as `psbt 0xff` comes first in a PSBT. A reader
  recognizes a file by its bytes, never by its name.

**Handshake**

- **No magic bytes, ack or 5-second rule.** On the wire, these mechanisms find where frames start
  and stop an old app from misreading a signer. An envelope delimits itself, and the signer never
  sends anything unasked.
- **Pairing.** The signer shows a *hello*, which is a reply with no `in_reply_to`. The hello
  carries the announcement, the signer's id, and `SetName` or `NeedName`. These are exactly the
  messages that the signer sends after the ack on the wire. The app checks the announcement by the
  protocol's rules and stores the signer as an offline signer. Every request needs the signer's id,
  so pairing comes first.
- **Replies name their signer.** Every reply carries `from` and the full announcement. The app
  accepts a reply only when `in_reply_to` names an open request from the app and `from` is that
  request's `to`. On the wire, the app trusts `from` only on the port where the signer announced.
  Offline, the request takes the place of the port.
- **Requests name their signer.** The signer accepts a request only if `to` is its own id.
  Otherwise, the signer says "This request is for a different signer."
- **A flow is a connection.** A request with a new flow id starts a new connection, and the signer
  drops any flow in progress. On the wire, the app's magic bytes after the ack cause the same drop
  (`Flows::reset`). A request with the same flow id continues that connection. The four keygen
  exchanges share one flow id, and the next request of any other flow drops an abandoned keygen.
- **Keygen in memory.** Keygen state lives in memory, as on every signer. A restart of the laptop
  signer in the middle of keygen makes the next keygen request fail cleanly. The user then starts
  wallet creation again.
- **Versions.** The request names the protocol version that the app speaks. The signer refuses an
  unsupported version with "This request needs a newer version of this signer." The reply's
  announcement names the signer's version, and the app refuses an unsupported version, as over
  USB.

**Integrity**

- **Corruption.** The 4-byte check catches a damaged envelope, and UR's CRC-32 checks each QR
  part. The signer refuses a damaged envelope before it decodes any part of the body.
- **Binding.** `in_reply_to` is the hash of the exact request. Nobody can replay a reply against
  another request, and the app ignores a duplicate reply.
- **No signatures.** Envelopes add no signatures. The app already checks everything that matters
  cryptographically, such as keygen certificates and each signature share against the signer's
  share image. What stays unauthenticated, such as a name or "backup recorded", is no easier to
  forge than over USB. An attacker could forge such data only on the online computer, which runs
  the app anyway.

An envelope is at most 64 KiB and holds at most 16 messages. Each body decodes under
`BINCODE_CONFIG`'s 32 KiB limit, as on the wire. A 30-input signing request is under 6 KiB. The
largest common reply, a four-stream nonce top-up, is 8 KiB.

A list of held shares or a backup's key grows with the number of wallets and their threshold. The
limits therefore still apply to those replies. Readers check the limit before they read a file, and
before a QR decoder allocates memory.

### QR codes

- **BC-UR.** Codes use BC-UR (Blockchain Commons, BCR-2020-005), which Sparrow, Keystone and the
  Frostsnap app already use for PSBTs. The type is `ur:frost-envelope`, and its payload is a CBOR
  byte string that holds the envelope's bytes, as `crypto-psbt` holds a PSBT. The type goes into
  Blockchain Commons' UR type registry (BCR-2020-006) after OpenFROST finalizes the envelope. The
  name says FROST, so nobody mistakes it for a Gordian Envelope (`ur:envelope`).
- **Fountain codes.** A payload longer than one fragment becomes an animated multipart UR. With
  fountain codes, the receiver needs about as many good frames as the payload has fragments, in
  any order. A missed frame costs one more frame and never another full loop.
- **Fragment sizes.** The app shows the signer 200-byte fragments. In alphanumeric mode, that size
  gives about QR version 11 (61 × 61 modules), which a fixed-focus 720p webcam can read from a
  phone. The signer shows the app 400-byte fragments, the size the app uses for PSBTs, because a
  laptop screen is large. "Easier to scan" on the signer switches to 200 bytes, with twice the
  frames and bigger squares. The signer draws its codes in uppercase, so they fit alphanumeric
  mode, with error correction L and a new part every 100 ms. The app's `AnimatedQr` uses error
  correction L and 100 ms too, but draws its codes in byte mode.
- **Crates.** The signer uses `ur` at the revision that the app pins (nickfarrow/ur-rs `2e267e5`),
  so both ends share one fountain implementation. It draws codes with `qrcode` and reads them with
  `rqrr`, like the app.

The frame counts below are the minimum, and they assume that the camera reads every frame. They
allow 100 bytes for the envelope and use the `ur` crate's own fragmenter. Body sizes are bincode
bytes.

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
- **Replies.** A reply is about 2,040 + 32 × *N* bytes. Almost all of the reply is the 30-nonce
  top-up that `frostsnap_core` sends with every signature.
- **The limit.** 30 inputs is today's limit, because one stream holds 30 nonces
  ([frostsnap#244](https://github.com/frostsnap/frostsnap/issues/244)). Beyond that, option C in
  [nonces.md](nonces.md) adds an exchange. 100 inputs would take about 18 KB, or 92 frames. Files
  and the cable suit a request of that size.
- **Time.** The estimate assumes 10 parts a second and a third more frames for misses. At that
  rate, a 10-input request scans in about 2 s and its reply in about 1 s.

**Keygen for 2-of-3 / 3-of-5 wallets**

| Exchange | Request | Frames at 200 B | Reply | Frames at 400 B |
| --- | ---: | ---: | ---: | ---: |
| 1, Begin to Response | 164 / 230 B | 2 / 2 | 280 / 377 B | 1 / 2 |
| 2, CertifyPlease to Certify | 672 / 1,029 B | 4 / 6 | 116 B | 1 |
| 3, Check to Ack | 540 / 800 B | 4 / 5 | 51 B | 1 |
| 4, Preview + Finalize + OpenNonceStreams to SetName + NonceResponse | about 105 B | 2 | 8.0 KB | 21 |

In a typical wallet, every other flow (pairing, address, backup, restore and erase) fits in 1 or 2
frames each way. The last keygen reply takes about 3 s to scan.

The camera needs a capture API on each system.

| OS | API | Crate |
| --- | --- | --- |
| Linux | V4L2 | `v4l` 0.14, through Frostsnap's `frostsnap_desktop_camera` |
| Windows | Media Foundation | `windows` 0.58, through `frostsnap_desktop_camera` |
| macOS | AVFoundation | `objc2-av-foundation`, as a new backend for `frostsnap_desktop_camera` |

- **Frostsnap's camera crate.** The app ships `frostsnap_desktop_camera` (MIT OR Apache-2.0) to
  scan QR codes on Linux and Windows. On macOS, the app uses Flutter's `mobile_scanner` instead.
  The signer reuses the crate, so both sides share one camera stack and fix each bug once. The
  macOS backend is new work that upstream can use too.
- **A grayscale output.** Today the crate turns every raw frame into a JPEG, and the app decodes
  that JPEG back to pixels to find the QR code. The signer asks for YUYV or NV12 and reads the
  luma plane directly. This method is faster and keeps a JPEG decoder out of the path. A pure-Rust
  decoder handles a camera that only gives MJPEG.
- **`nokhwa`.** The design considered and rejected `nokhwa`, one crate for all three systems.
  Frostsnap's crate already does this job in production, and a shared crate keeps fixes flowing in
  both directions.
- **Packaging.** macOS needs `NSCameraUsageDescription`, so the signer ships as an `.app` bundle.

### Files

- **One envelope per file.** A file holds one binary envelope, the same bytes as the QR payload.
  The extension is `.frost`, and the MIME type is `application/octet-stream` until a vendor type
  exists. Readers identify a file by its magic bytes, never by its name or MIME type.
- **Names.** The names follow the PSBT-tool habit of a reply file beside its request. The app
  writes `<signer>-<what>-<id8>.frost`, such as `Vault-sign-3f2a9c1e.frost`. The signer writes
  `<signer>-<what>-<id8>-reply.frost`, such as `Vault-sign-3f2a9c1e-reply.frost`. `<id8>` is the
  first 8 hex digits of the request id. Names only help people and file pickers, and the content
  alone identifies the file. Unlike a PSBT, nobody edits the request in place, and the reply is a
  new, small file.
- **The stick.** Only request and reply files go on the stick, and a file picker finds them at the
  stick's top level. Nothing on the stick is secret. A request does carry the wallet's public key
  (`rootkey` and the master appkey), so a lost stick reveals the wallet's addresses, like a lost
  xpub. Both sides offer to delete the files after the reply reaches the app.
- **Writing.** The writer saves each file as `<name>.tmp`, calls fsync and renames the file. A
  write never overwrites an existing file and adds a `(2)` suffix to the name instead. Then the
  signer tells the user "Eject the stick before unplugging."
- **Reading.** The signer opens files through the system's file dialog (`rfd`). It refuses a file
  over 64 KiB and never reads the content of that file.

### Cable

Phase 8a built the cable, and [the laptop signer's README](../../crates/signer-laptop/README.md)
explains how to wire and use the cable.

- **The live protocol.** `signer-core`'s `Session` runs over a `Transport` built on the
  `serialport` crate, with the magic bytes, `AnnounceSigner` and the wait for the ack. It works
  with the app from the protocol branch with no change to the app.
- **Wiring.** Two USB-serial adapters join TX to RX in both directions and ground to ground. The
  power pins stay unconnected. Both adapters use the same logic level, 3.3 V.
- **The product string.** The adapter on the app's side has the product string `FROST Signer`. A
  user can reprogram FTDI chips (with `ftdi_eeprom`) and the CP2102N. Many CH340 variants have a
  fixed string. The app's filter (`is_signer_port` over `DesktopSerial`) accepts any USB serial
  port with that string. The laptop's adapter can use any chip, because the user picks its port.
- **The line.** The line runs at 19200 baud, 8N1, the app's setting (`BAUDRATE`). CDC-ACM ignores
  the rate, but a real UART enforces the rate. 19200 baud is about 1.9 KB/s. At that rate, the
  8 KB nonce top-up takes about 4 s, and a 30-input request takes about 3 s.
- **The reset signal.** A serial adapter stays on the bus when the signer behind it stops. The
  cable sends the reset signal each time it opens or releases a port. The app then drops the old
  session and starts again (decision 20 in [decisions.md](../decisions.md)). The signer records the
  port beside the state directory (decision 21).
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
  flow id, it resets `Flows`. Then it hands each message to `Flows::handle`.
- **`poll`.** It runs `Flows::poll`, for the nonce work and the user's answer, and collects every
  `Send` into one reply. The reply exists only when nothing is pending, after the user answers and
  the signer makes the nonces.
- **Erase.** An erase works like `Session::erase`. It wipes the state, replies `EraseConfirmed`,
  and returns to setup with a new device id.
- **Lower layers.** `Flows`, `SignerUi` and `StateDir` don't change. The window shows the
  envelope errors ("not a request", "damaged", "for a different signer", "needs a newer signer")
  before anything reaches `Flows`.

### Window

`signer-laptop` is an eframe binary that implements `SignerUi`.

- **State.** The state directory lives in the system's local app data. On Linux, the path is
  `$XDG_DATA_HOME/openfrost-signer/state`. On macOS, the path is
  `~/Library/Application Support/org.openfrost.signer/state`, excluded from Time Machine. On
  Windows, the path will be `%LOCALAPPDATA%\OpenFROST\Signer`, which is local, never roaming, and
  never in a OneDrive folder. The `--state <dir>` option runs the signer on another state
  directory.
- **One signer per laptop.** The signer uses one state directory, and `StateDir` locks the
  directory.
- **Announcement.** The signer announces the manufacturer `OpenFROST` and the model `Laptop Signer`.

## Screens

**Phase 8a**

1. **Setup.** At first start, the user chooses a device password and types it twice, under a
   one-line definition of the term.
2. **Unlock.** The user enters the device password at every start. The signer locks after 10
   minutes without input in the window, and when the user clicks **Lock**.
3. **Home.** The home screen shows the signer's name and short id, the app's connection status,
   and the cable's port.
4. **Prompts.** Each prompt shows what the request asks, and nothing happens until the user
   answers on the laptop.

**Phases 8b and 8c**

1. **Pairing.** After setup, "Add this signer to the Frostsnap app" offers the pairing code as a QR
   code, "Save to file…", or the cable.
2. **Home.** The home screen also lists the keys that the signer holds, and offers
   **Scan request**, **Open request file** and "Show pairing code".
3. **Scanning.** The scan screen shows the camera preview and a progress bar. Anything that isn't
   a `frost-envelope` gets a plain answer, such as "This is a PSBT. Open it in the Frostsnap app,
   then scan the request the app shows."
4. **Steps.** Flows with several exchanges show a step, such as "Wallet creation, step 2 of 4".
5. **Reply.** The reply screen says "Scan this with the Frostsnap app" above the animated QR code,
   with "Save to file…" and "Done". A request that needs no reply, such as an address check, says
   "The app needs no reply".

Through `SignerUi`, every prompt shows the details that protocol section 6 requires.

- **Keygen.** The prompt shows the wallet name, the threshold, the number of signers, and the
  check code to compare with the app and every other signer.
- **Signing.** The prompt shows each output's full address in groups of four, with its amount. It
  marks change as change and shows the fee and the fee rate. A banner warns when the network isn't
  mainnet.
- **Address.** The prompt shows the address and its index.
- **Backup.** The signer asks first. Then it shows the share number and 25 words and asks whether
  the user recorded the words.
- **Restore or check.** The user enters the words, with completion from the `frost_backup` word
  list.
- **Erase.** To confirm, the user types the signer's name, or the word `erase` for a signer with no
  name.

Three rules hold for every prompt.

- The signer shows text from the app as inert text. It replaces control characters, bidirectional
  overrides and other hidden characters.
- No button is the default, so Enter signs only after the user moves to **Sign** with Tab.
- Input meant for an earlier screen can't answer a prompt. A prompt's buttons start to work 0.6 s
  after the prompt appears (decision 19 in [decisions.md](../decisions.md)).

In the abandoned Frostsnap app proposal, "Add offline signer" scans the signer's pairing code. The
signer then appears with an "Offline" tag. At each step where a USB signer would act by itself, an
offline signer gets an exchange card. The card first says "Show this to Vault", with the QR code
and "Save file…". Then it says "Scan Vault's reply", with the camera and "Open file…".

## App

The project dropped the upstream app plan below and keeps the plan as a record of the proposed
integration. OpenFROST Wallet will implement phone exchanges, and the project plans no Frostsnap
app changes.

1. **The envelope in `frostsnap_comms`.** The crate gets the envelope's types, its encoding and
   decoding with the limits, and JSON test vectors. `docs/signer-protocol.md` gets a new section,
   "9. Offline exchange". Both sides share this code.
2. **Stored offline signers.** Today a signer's manufacturer and model live only with a live
   connection. An offline signer never connects, so the app must store its id, announcement and
   name. This change needs a new record and a migration.
3. **Pairing.** "Add offline signer" reads a hello from a QR code or a file, and checks the hello
   by the same rules as an `AnnounceSigner`.
4. **One exchange component.** Every flow uses one component. It shows a request as an animated QR
   code with "Save file…", and takes the reply with the camera or "Open file…". It checks
   `in_reply_to` and `from`. It hands the reply's bodies to the coordinator as if they came from
   that signer's port. It keeps outstanding requests with their session, so a reply scanned after
   an app restart still lands. It reuses the app's existing components.
   - `PsbtQrDecoder` becomes a general UR decoder that returns a PSBT or an envelope by UR type,
     with the caps from the security section.
   - `QrEncoder` and `AnimatedQr` take the UR type and fragment size as parameters.
   - `NativeCameraWidget` (Linux and Windows) and `MobileCameraWidget` (macOS and mobile) don't
     change.
   - `FilePicker` opens and saves files, as on the PSBT page.
5. **Each flow's offline step.**
   - Signing picks the offline signer, does one exchange and then says "Vault signed".
   - An address check shows the request, and the user compares the address on the laptop.
   - A backup display takes one exchange, and a backup check takes one more exchange.
   - Wallet creation takes four exchanges per offline signer, with the nonce top-up in the last.
     USB devices continue automatically.
   - A restore of a share into an offline signer takes three exchanges.
   - An erase takes one exchange, and then the app forgets the signer.
   - The app offers a nonce top-up when an offline signer runs low. The top-up in every signature
     reply keeps the signer's nonce supply full day to day.
6. **The unanswered-request rule.** The nonce section below explains the rule.
7. **Nothing new for the cable.** The product-string discovery from protocol v1 already finds the
   cable.

## Security

### Network

The signer doesn't check for a network, and it runs with or without a network connection (decision
1 at the end of this note). Users judge their own threat and take the laptop offline by hand. The
signer's README explains how to take a laptop offline. A user can turn off the radios and unplug
Ethernet, or remove the Wi-Fi card for a stronger gap.

### Inputs

The online computer chooses every pixel that the camera sees and every byte on the stick. The
design assumes that this computer is hostile.

- **Pure-Rust decoders.** The signer decodes in a worker thread with `rqrr`, `ur` and, for MJPEG
  cameras only, a pure-Rust JPEG decoder. A panic in that thread drops the scan, and the signer
  keeps running.
- **Capped UR parts.** `ur-rs` trusts the sequence count that a part declares. For a mixed part, it
  builds a table of that size (`choose_fragments` in `fountain.rs`), so one forged frame that
  claims four billion fragments exhausts memory. The signer parses each part's header first. It
  refuses a part with a declared message length over 64 KiB. It also refuses a part whose sequence
  count isn't exactly the ceiling of the message length divided by the part's fragment length. The
  app's PSBT scanner hands parts straight to the decoder today, so the scanner has the same
  weakness ([frostsnap#705](https://github.com/frostsnap/frostsnap/issues/705)).
- **One type.** Only `ur:frost-envelope` parts reach the decoder. Each scan gives one envelope, and
  the signer checks the envelope before it decodes the body.
- **The camera.** The camera runs only on the scan screen.
- **Attack surface.** A USB stick is the widest surface, because the system parses its file system
  and a malicious stick can pose as a keyboard. QR codes are the narrowest surface. The cable sits
  between the two, as a fixed adapter that never leaves the desk. The docs rank the links in that
  order. Windows users should turn off AutoPlay.

### State

`signer-core`'s `StateDir` seals the state in one state directory, with ChaCha20-Poly1305 under a
key from the device password (Argon2id, 64 MiB). The signer asks for the device password at every
start. It always calls this secret the "device password", never a "passphrase".

The laptop signer adds two defences. It locks itself after 10 minutes without input in its window.
On macOS, it keeps its state directory out of Time Machine with the extended attribute that
`tmutil addexclusion` writes (decision 22 in [decisions.md](../decisions.md)). On Linux, the user
excludes the directory from their backup tool. On Windows, the state will stay out of roaming
profiles and synced folders.

### Nonces

- **On disk first.** As in `signer-core`, the signer writes nonce state to disk before a share
  leaves, over QR codes, files and the cable alike. No reply exists before the nonce state is on
  disk.
- **A lost reply is safe (v1 only).** Under v1, `frostsnap_core` keeps a session's shares in its
  nonce slot. A second scan of the same request returns those saved shares and uses no new nonce.
  That replay works only while the signer still holds that slot's saved record, without slot
  eviction or a later session on that stream. Under v1, that rule held after a crash, after a
  restart and when nobody scanned the reply. Under
  [Signer Protocol v2](../protocol.md#signer-protocol-v2), an exact replay returns saved shares
  only within the live generation after user confirmation. The signer refuses every replay after a
  restart.
- **An abandoned request is the offline hazard (v1 history).** Offline, a user can let the signer
  sign and then never bring the reply to the app. The app's view of that nonce stream then falls
  behind the signer's view. The v1 plan relied on
  [frostsnap#697](https://github.com/frostsnap/frostsnap/pull/697), which closed unmerged.
  [Signer Protocol v2](../protocol.md#signer-protocol-v2) supersedes that plan by having the
  signer own its nonce generations.
- **Reconciliation (v1 only).** Under v1, the app must not plan the next session on a stream
  whose last offline request went unanswered. The app then bundles `OpenNonceStreams` to reconcile
  the stream. Under [Signer Protocol v2](../protocol.md#signer-protocol-v2), `SyncNonceStreams`
  and `GenerationNonces` replace `OpenNonceStreams` and v1 stream reconciliation.
- **Rollback and copies.** Users back up, image and clone laptops more readily than small
  dedicated signers. The design keeps the state directory out of backups. It also tells the user
  plainly, "Never restore this laptop from a backup or image to recover the signer. Restore the
  share from its backup words." Never run a signer in a virtual machine that a user or host
  snapshots or clones. This laptop signer has no separate hardware entropy source for generation
  opening. A snapshotted or cloned virtual machine can repeat its OS randomness and draw the same
  nonces. [Signer Protocol v2](../protocol.md#signer-protocol-v2)
  ([decision 51](../decisions.md#51-the-signer-names-its-nonce-streams-in-generations)) resolves
  the rollback reuse problem once signers and wallets adopt v2, replacing the upstream wait in
  [frostsnap#694](https://github.com/frostsnap/frostsnap/issues/694).
- **Randomization.** The app keeps its duty to randomize every signing session
  ([protocol section 7](../protocol.md#7-randomization)).

### Leaks

Replies hold only what the wire would carry, which is keygen inputs and certificates, nonces,
signature shares, names and acknowledgements. Backup words appear only on screen. Requests left on
a stick reveal the wallet's public key, as the files section explains.

## Tests

Only the hands-on tests need hardware.

**Phase 8a**

- **End to end.** The session, its cable and the prompts run against the app's real
  `UsbSerialManager` over an in-memory serial line. The whole window runs the same way, from the
  device password through the app's connection to an erase.
- **Screens.** `egui_kittest` puts every prompt on screen, then clicks and types into the prompt by
  accessible name. The tests cover arming, focus and Enter, inert text, the word picker, and a name
  for every control.
- **Parts.** Other tests cover the cable's reset signal, word completion, port listing and the
  state directory. They check that the signer counts each answer once and only for its screen.
  They also run the serial link over a pseudo-terminal.

**Phases 8b and 8c**

- **Envelope.** The tests use JSON byte vectors quoted in the spec, and round trips. They check
  refusal of a wrong magic, version or kind, a bad check and a truncated envelope. They also check
  refusal of an envelope over 64 KiB and of an envelope with over 16 messages. They check that a
  reader skips an unknown body inside, as on the wire, and that a file's bytes equal the QR code's
  payload.
- **End to end through envelopes.** `frostsnap_core`'s coordinator, stand-in `FrostSigner`s and
  this signer pass every message through encode, bytes and decode in each of these flows.
  - pairing
  - a 2-of-3 keygen in four exchanges, with the nonce top-up in the last
  - signing, with a check of the aggregated signature
  - an address check
  - a backup display and a backup check
  - a restore with consolidation
  - an erase, with a new id afterwards
- **Binding.** The tests check refusal of a reply to another request, a reply from another id, a
  duplicate reply and a request for a different signer. They check that a new flow id drops a
  keygen in progress, and that an old keygen request after a restart fails cleanly.
- **Nonces.** A lost reply followed by the same request gives identical shares and uses no index
  twice. After an abandoned request, the app plans on that stream only after reconciliation.
  `signer-core`'s two rollback tests run through envelopes too.
- **QR codes.** The tests encode and draw codes, then read the codes back with `rqrr` at both
  fragment sizes. Decoding works with random frames dropped and reordered. The decoder refuses a
  forged part with a huge sequence count before it allocates any memory.
- **Fuzzing.** `cargo fuzz` covers envelope decoding, UR part ingestion, and QR decoding on
  arbitrary images.

The hands-on tests use webcams on Linux and macOS to read the app's codes from a phone and from a
monitor. They also use the FTDI cable on Linux and macOS with the app from the protocol branch.

## Phases

| Phase | Scope | Status |
| --- | --- | --- |
| 8a | It built the laptop window, setup, unlock and serial cable. | It is merged and the laptop is now parked. The project no longer plans the adapter test. |
| 8b | It defines the offline envelope, encoding, vectors and core exchange driver. | It continues as the protocol between OpenFROST Wallet and phone signers. Laptop file support is parked. |
| 8c | It defines the bounded UR codec, QR encoding and decoding, and fuzzing. | The codec moves into `ofw-qr`, the shared crate for the wallet and both phone apps. Laptop camera work is parked. |
| 8d | It proposed offline support in the Frostsnap app upstream. | It is dropped. The project plans no upstream Frostsnap changes. |
| 8e | It proposed a hands-on signer test with a Frostsnap device on signet. | It is dropped. |
| 8f | It proposed Windows support and packaging for the laptop signer. | It is dropped. |

Phase 8b lands before phone integration. The [phone phases](phone-signer.md#phases) replace the
remaining laptop work. Fixes to shared Frostsnap crates go openly into the pinned fork.

## Decisions

These decisions record the original laptop plan. The project dropped the upstream PR and Windows
plans.

1. **No air-gap check.** The design weighed three options. The signer could (a) refuse while any
   radio or link is active, (b) refuse whenever network hardware exists at all, or (c) only warn.
   Option (b) would exclude most laptops, which have soldered-in Wi-Fi, and software can't check
   everything that matters. The project chose none of the three options. Users judge their own
   threat and turn off network access by hand. The signer therefore doesn't detect or refuse
   networks, and the docs explain how to take a laptop offline (decision 15 in
   [decisions.md](../decisions.md)).
2. **Public names.** The names are `ur:frost-envelope`, `.frost` files, and the magic `frost 0xff`.
   Wallet adoption makes these names hard to change. The names are vendor-neutral, like the product
   string `FROST Signer`, and they don't clash with Gordian Envelope's `ur:envelope`.
3. **Plain envelopes in v1.** A request on a lost stick reveals the wallet's public key, like a lost
   xpub. Encryption of requests to the signer's device key would hide the public key. But both
   sides would need a new key agreement, and encryption gains nothing for QR codes. PSBT files have
   the same exposure. Envelopes therefore stay plain in v1, and users delete the files after use.
   The question returns with the PSBT work of the fourth goal.
4. **The first upstream PR.** The first PR covers pairing, signing and address checks. Wallet
   creation goes over the cable, which already works. The other flows come in later PRs. This PR is
   the smallest one that makes the laptop useful day to day, and it is small enough for the
   maintainers to review quickly. Keygen's four-exchange screens deserve a separate PR.
5. **Platforms.** Linux and macOS come first, and Windows comes later. Linux is the usual air-gap
   system, and macOS needs the new camera backend anyway. On Windows, the app can't find the cable
   yet, so Windows would get QR codes and files only. Windows stays marked as untested until
   someone tests it on real hardware.

Phase 8a settled the remaining choices for the window. The window uses the crate layout of a
`signer-laptop` binary in this workspace, glow as the renderer, and its own screen layouts and
wording. The abandoned phases left fragment sizes, frame rate, file dialogs, camera internals and
packaging unresolved. Phone measurements and platform choices now belong to the phone design.
