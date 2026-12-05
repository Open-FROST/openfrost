# Roadmap

The direction changed on 2026-12-05. OpenFROST is building the wallet and reference phone
signers for Android and iPhone on one shared Rust core. Historical phase numbers stay in place.
Phone phases and wallet phases are separate series. The merged work below remains history.

## Merged

- **2a, the core signer.** `signer-core` speaks Signer Protocol v1, with the handshake and every
  v1 flow. It keeps an encrypted state directory and a device PRF. It is tested end to end against
  `frostsnap_coordinator`'s `UsbSerialManager` and `frostsnap_core`'s coordinator. `signer-desktop`
  runs it as a development signer over a pseudo-terminal.
- **2b on the host, the Pi signer.** `signer-pi` has the screen and buttons (hold A to confirm, and
  read to the end first), the joystick pickers for backups and the device password, unlocking and
  setup, the USB gadget's serial link, and state bound to the board's serial. It is tested on the
  host against a fake hand, clock and screen, and 16 of its screens are compared with PNGs. `pi/`
  holds the configfs gadget (CDC-ACM, `1209:0001`, `OpenFROST`, `FROST Signer`), the systemd units,
  the `config.txt` lines (USB device-only, SPI, and Wi-Fi and Bluetooth off by default) and
  `setup.sh`.
- **8a, the laptop signer.** `signer-laptop` runs the signer in an egui window, over a serial
  cable at the app's 19200 8N1. It has setup and unlock with the device password, every prompt
  confirmed on the laptop, inert app text, a port picker that remembers its port, and a lock
  button and an idle lock. It is tested against the app's `UsbSerialManager` over an in-memory
  line, and screen by screen with `egui_kittest`.
- **The Nostr coordination spec.** [protocol/nostr-coordination.md](protocol/nostr-coordination.md)
  is Draft 0.1 of the open spec for coordinators that share a wallet over Nostr
  ([decision 24](decisions.md#24-openfrost-hosts-the-open-nostr-coordination-spec)). It stays
  wire-compatible with Frostsnap's implementation, and
  [protocol/vectors/](protocol/vectors/README.md) holds its wire vectors.

## Next

1. **Wallet phase 1, the toolkit.** Finish the wallet's own toolkit, `ofw-ui`, with accessibility,
   headless PNG tests and the side-rail demo. The rasterizer and fonts have merged.
2. **Phone signers.** Build Android first, then iPhone, on one Rust core. Android uses StrongBox
   or TrustZone with honest Strong and Standard assurance, and iPhone uses the Secure Enclave.
   Review Secrets in memory before code. Phase 8b's offline envelope lands before phone
   integration, and phase 8c's QR codec moves into `signer-qr` for both apps.
3. **PSBT-style signing.** Give every offline signer one signing round trip by animated QR
   using UR `crypto-psbt`, or by `.psbt` files, like Coldcard with Sparrow. Nonces are
   pre-committed in nonce streams, so signing needs no separate nonce exchange. FROST data
   travels in OpenFROST PSBT fields modelled on BIP 373's MuSig2 fields. These use proprietary
   type `0xFC` with the `openfrost` prefix until a FROST PSBT standard exists. Publish the open
   spec at `doc/protocol/frost-psbt.md`, with vectors. The spec is planned, not yet published.
   Pairing, keygen, backups, restore and nonce top-ups stay in the offline envelope.
4. **The GrapheneOS phone setup program.** Install GrapheneOS and the signer app on supported
   Pixels, guide the required manual steps and never create a share on the computer.
5. **OpenFROST Signer OS.** Bring the laptop signer back as a small reproducible Linux image
   that turns a PC laptop into a dedicated signer from a USB stick. The
   [Signer OS plan](#signer-os) defines the boot, storage and signing requirements.
6. **A mobile wallet.** Build a mobile wallet later, starting with Android on the user's everyday
   phone. The wallet holds no share and reaches separate signers by QR, by opt-in NFC from Android signers, or
   by USB-C to Frostsnap devices on Android.

[The phone design](design/phone-signer.md#phases) gives the scope and checks for each phone phase,
and its [signing exchange](design/phone-signer.md#signing-exchange) defines the PSBT plan.
Fixes to `frostsnap_core` and `frost_backup`, including secret wiping, go openly into the fork
OpenFROST already pins. No upstream Frostsnap changes are planned. Signer Protocol v1 and the
Nostr spec stay unchanged.

## Signer OS

OpenFROST Signer OS is the laptop signer's planned return. It uses the shared Rust signer core
and the wallet's own toolkit, `ofw-ui`, in a dedicated Linux image.

- The kernel is built without any network drivers, including Wi-Fi, Bluetooth, Ethernet and
  USB networking.
- The image boots straight into the signer, full-screen on DRM/KMS with no window system.
- The share is sealed with the laptop's TPM 2.0, bound to the measured boot of the exact image
  through PCRs and to a PIN with TPM lockout. Without a TPM, the signer shows Standard assurance.
- The sealed state lives on the USB stick. The internal disk stays untouched unless the user
  chooses to install there.
- Signing uses the same PSBT exchange by webcam QR or by files.
- A writer app verifies the signed image before writing the image to the USB stick.
- Apple Silicon Macs aren't supported because Linux can't reach their Secure Enclave.
- Secure Boot may need turning off, or the user may need to enroll the OpenFROST key.
  Measured-boot sealing protects the share either way on a laptop with a TPM.

This image is planned work. The retained egui app is not Signer OS. Its
[design](design/laptop-signer.md) remains a record of the earlier implementation.

## Wallet

OpenFROST Wallet is the reference desktop wallet, and
[design/wallet.md](design/wallet.md#phases) describes its phases.
[design/wallet-accessibility.md](design/wallet-accessibility.md) sets out the accessibility design
and tree schema.

- **0, the foundation.** The wallet's design and locked workspace in
  `wallet/`, with `wallet/allowed-crates.txt` and `ofw-lockcheck`, merged in
  [#17](https://github.com/Open-FROST/openfrost/pull/17). Strict hex and base64 (`ofw-codec`)
  merged in [#19](https://github.com/Open-FROST/openfrost/pull/19), and JSON with depth and size
  limits (`ofw-json`) merged in [#20](https://github.com/Open-FROST/openfrost/pull/20). The
  WebSocket client and OS randomness merged in
  [#23](https://github.com/Open-FROST/openfrost/pull/23), the HTTP/1.1 client in
  [#24](https://github.com/Open-FROST/openfrost/pull/24), and the fuzz targets in
  [#26](https://github.com/Open-FROST/openfrost/pull/26).
- **1, the toolkit.** Phase 1 is in progress. The rasterizer merged in
  [#25](https://github.com/Open-FROST/openfrost/pull/25) and fonts in
  [#27](https://github.com/Open-FROST/openfrost/pull/27). The remaining work builds the
  GUI toolkit on macOS, with the accessibility tree and macOS bridge, headless PNG tests and a demo
  of the side-rail window on fake data.
- **2, watch-only.** Phase 2 shows real signet data from Bitcoin Core or Electrum, with the wallet's
  storage key in the keychain.
- **3, signers.** Phase 3 connects Frostsnap devices over USB and phone signers by QR, with keygen,
  the Signers view and restoring from devices.
- **4, send.** Phase 4 builds, signs and broadcasts transactions, with coin control, PSBTs, labels,
  RBF and CPFP.
- **5, remote.** Phase 5 completes animated QR and wallet-side files for offline signer exchanges
  if phase 3 leaves any of that work unfinished. Signing uses PSBTs, while setup and recovery use
  the offline envelope. Phones initially exchange only QR codes. It adds remote wallets over Nostr.
- **6, Linux.** Phase 6 brings the wallet to Linux without a Pi build.
- **7, sign-off.** Phase 7 signs off accessibility with VoiceOver and Orca, and adds dark mode,
  search and CSV export. Windows support follows phase 7.

## Limitations

- **Restored or copied state can reuse a nonce.** `frostsnap_core`'s nonce streams are named by
  the app, which keeps every stream it has cached. A signer started from an older or copied state
  directory answers the app's nonce top-up with nonces it has already used, and the app then signs
  with those nonces. The signer can't move to fresh streams alone, because emptied slots leave the
  app with stale public nonces and signing breaks. The fix belongs in the pinned fork, as tracked by
  [frostsnap#694](https://github.com/frostsnap/frostsnap/issues/694), and the two ignored tests in
  `crates/signer-core/tests/nonce_safety.rs` pin the problem. Until then, never restore or copy a
  state directory.
- The desktop signer can't be used with the real app (see
  [modules/signer-desktop.md](modules/signer-desktop.md)).

## Parked

The Pi signer and the egui laptop app remain parked. Their code stays in the repository and
still builds and tests, but neither is recommended for real funds. No more work is planned on
the Pi or the egui app. The laptop signer returns as [OpenFROST Signer OS](#signer-os).

A Pi has no security chip, so a stolen SD card can be attacked offline. Adding a chip required
custom hardware. The laptop's GUI library copies secrets it can't wipe. Phones already have
security chips, screens and cameras, and many people already own a phone.

The board work in 2b, the hands-on work in 2c and the laptop adapter test are no longer planned.
Phase 8d, upstream Frostsnap app support, is dropped. Phase 8e, the hands-on Pi and laptop test,
and phase 8f, Windows for the laptop signer, are dropped too. Phase 8b's envelope and phase 8c's
shared QR codec continue for the phones and Signer OS. [The laptop design](design/laptop-signer.md#phases)
records the old scope and the new disposition.

### Limitations

- The USB product id is pid.codes' test id, `0x0001`. Any future Pi release would need its own registered id.
- Unplugging the Pi without a shutdown can, rarely, damage its SD card's file system, as on any
  Raspberry Pi. The signer fsyncs its own state, but the system around it writes too. A read-only
  root file system would remove the risk.
- The Pi's state is bound to the board's serial, which isn't secret because it is also the USB
  serial number. The binding stops a card moved or copied by mistake, not an attacker who
  controls another board's kernel.
- `signer-pi` has been built for `aarch64-unknown-linux-gnu` and its tests pass on 64-bit ARM
  Linux, but it hasn't run on a board yet.
- A backup's words are wiped from the page that showed them and from the entry that took them,
  but not from every temporary string or the framebuffer's copy. On the Pi, memory is locked, so
  none of it reaches the SD card.
- The laptop signer doesn't lock its memory, so the system may swap the device password, keys or a
  backup's words to disk. macOS encrypts its swap. On Linux, an encrypted swap or full-disk
  encryption keeps them off the disk in plain text.
- If the app stops reading in the middle of a session and then carries on, for 2 seconds on the Pi
  or 10 seconds on the laptop's cable, the signer has started over and waits for the app's magic
  bytes, while the app waits for a reply. The connection stalls until the app reconnects (unplug and
  plug in, or restart the app). The fix is a timeout in the app. Until then the signer never splices
  a frame onto a half-written frame.
- The state directory format went to version 2 (the board check), so development state made in
  phase 2a must be made again.
- The retained signer executables run on Unix only. The state directory fsyncs directories, and
  the development signer uses a pseudo-terminal. Phone platform support remains planned work.
- The laptop signer is built and tested on macOS and Linux. Windows support is dropped.
- The laptop signer doesn't check for a network (decision 15). The user takes the laptop offline,
  and the signer's README explains the steps.
- On Linux the laptop signer can't keep its state out of backups automatically. Its README asks the
  user to exclude the state directory.

## Fork

The workspace keeps its pinned Frostsnap fork. Fixes remain public and reviewed, including
changes to secret handling. The direction change does not claim those fixes have already landed.
