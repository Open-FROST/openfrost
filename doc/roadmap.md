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

- **8b, the envelope.** Finish the offline envelope as the protocol between OpenFROST Wallet
  and the phone signers. It lands before phone integration. Signer Protocol v1 stays unchanged.
- **Phone 1, Android foundation.** Build the Rust bridge and Android shell, with StrongBox or
  TrustZone protection, honest Strong and Standard assurance, and secret entry and display.
  Review the Secrets in memory design before code.
- **Phone 2, QR.** Move phase 8c's QR codec and its limits into `signer-qr`, shared by both
  phone apps, and test animated QR exchange against the coordinator.
- **Phone 3, Android flows.** Complete keygen, signing, backup and restore, accessibility,
  reproducible builds and release checks.
- **Phone 4, iOS.** Build the iPhone app on `signer-core` and `signer-qr`, with Secure Enclave
  protection and VoiceOver support.
- **Phone 5, setup.** Build the setup program that installs GrapheneOS and the signer app on
  supported Pixels. It guides the required manual steps and never creates a share on the computer.

[The phone design](design/phone-signer.md#phases) gives the scope and checks for each phase.
Fixes to `frostsnap_core` and `frost_backup`, including secret wiping, go openly into the fork
OpenFROST already pins. No upstream Frostsnap changes are planned. The Nostr spec stays unchanged.

## Wallet

OpenFROST Wallet is the reference desktop wallet, and
[design/wallet.md](design/wallet.md#phases) describes its phases.
[design/wallet-accessibility.md](design/wallet-accessibility.md) sets out the accessibility design
and tree schema.

- **0, the foundation.** Phase 0 is in progress. The wallet's design and locked workspace in
  `wallet/`, with `wallet/allowed-crates.txt` and `ofw-lockcheck`, merged in
  [#17](https://github.com/Open-FROST/openfrost/pull/17). Strict hex and base64 (`ofw-codec`)
  merged in [#19](https://github.com/Open-FROST/openfrost/pull/19), and JSON with depth and size
  limits (`ofw-json`) merged in [#20](https://github.com/Open-FROST/openfrost/pull/20). The
  HTTP/1.1 client, OS randomness and WebSocket client, and the wallet fuzz targets are in review.
- **1, the toolkit.** Phase 1 is in progress, starting with the rasterizer and fonts. It builds the
  GUI toolkit on macOS, with the accessibility tree and macOS bridge, headless PNG tests and a demo
  of the side-rail window on fake data.
- **2, watch-only.** Phase 2 shows real signet data from Bitcoin Core or Electrum, with the wallet's
  storage key in the keychain.
- **3, signers.** Phase 3 connects Frostsnap devices over USB and phone signers by QR, with keygen,
  the Signers view and restoring from devices.
- **4, send.** Phase 4 builds, signs and broadcasts transactions, with coin control, PSBTs, labels,
  RBF and CPFP.
- **5, remote.** Phase 5 completes animated QR and wallet-side files for phone signer exchanges if
  phase 3 leaves any of that work unfinished. Phones still exchange only QR codes. It adds remote
  wallets over Nostr.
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

The Pi and laptop signers are parked. Their code stays in the repository and still builds and
tests, but no more work is planned and neither is recommended for real funds.

A Pi has no security chip, so a stolen SD card can be attacked offline. Adding a chip required
custom hardware. The laptop's GUI library copies secrets it can't wipe. Phones already have
security chips, screens and cameras, and many people already own a phone.

The board work in 2b, the hands-on work in 2c and the laptop adapter test are no longer planned.
Phase 8d, upstream Frostsnap app support, is dropped. Phase 8e, the hands-on Pi and laptop test,
and phase 8f, Windows for the laptop signer, are dropped too. Phase 8b's envelope and phase 8c's
shared QR codec continue for the phones. [The laptop design](design/laptop-signer.md#phases)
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
