# Roadmap

The work is split into phases, which keep the numbers they had when the work was planned. Phase 2
builds the reference signer in three steps, 2a to 2c. Phase 8 builds the offline laptop signer in
six steps, 8a to 8f, as [design/laptop-signer.md](design/laptop-signer.md#phases) describes. Other
phase numbers belong to work outside this repository. The wallet's phases, 0 to 7, form a series
of their own, listed under [Wallet](#wallet).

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

- **2b on the board.** Run the checks in [pi-setup.md](pi-setup.md#checks), for the screen's
  orientation, offset and colours, which button is A, and the gadget on the Mac. The setup and
  both units already ran under systemd in containers made from Raspberry Pi OS Lite (64-bit),
  Debian 13 and 12, so the board checks cover the hardware and the signer's full start.
- **2c.** Try the signer hands-on with the Frostsnap app, in a 2-of-3 wallet with Frostsnap
  devices, signing on signet.
- **8a hands-on.** Try the laptop signer's cable with real adapters and the Frostsnap app, on Linux
  and macOS.
- **8b and 8c.** Phases 8b and 8c are in progress. They add the offline envelope and files, then QR
  codes both ways ([design/laptop-signer.md](design/laptop-signer.md#phases)).
- **Remote signing over Nostr.** Test a 2-of-3 wallet with one OpenFROST signer and two
  Frostsnap devices on separate machines, signing on signet, with the coordinators speaking the
  [Nostr Coordination Protocol](protocol/nostr-coordination.md).

## Wallet

OpenFROST Wallet is the reference desktop wallet, and
[design/wallet.md](design/wallet.md#phases) describes its phases.
[design/wallet-accessibility.md](design/wallet-accessibility.md) sets out the accessibility design
and tree schema.

The font parser's GPOS subtable budget counts only retained lookups and preserves the pairs
already read when the budget is reached.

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
- **3, signers.** Phase 3 connects Frostsnap devices and OpenFROST signers over USB, with keygen and
  restoring from devices.
- **4, send.** Phase 4 builds, signs and broadcasts transactions, with coin control, PSBTs, labels,
  RBF and CPFP.
- **5, remote.** Phase 5 reaches the laptop signer by files and QR codes, and remote signers over
  Nostr.
- **6, Linux.** Phase 6 brings the wallet to Linux, including the Raspberry Pi 4 and 5.
- **7, sign-off.** Phase 7 signs off accessibility with VoiceOver and Orca, and adds dark mode,
  search and CSV export. Windows support follows phase 7.

## Limitations

- **Restored or copied state can reuse a nonce.** `frostsnap_core`'s nonce streams are named by
  the app, which keeps every stream it has cached. A signer started from an older or copied state
  directory answers the app's nonce top-up with nonces it has already used, and the app then signs
  with those nonces. The signer can't move to fresh streams alone, because emptied slots leave the
  app with stale public nonces and signing breaks. The fix needs
  [frostsnap#694](https://github.com/frostsnap/frostsnap/issues/694), and the two ignored tests in
  `crates/signer-core/tests/nonce_safety.rs` pin the problem. Until then, never restore or copy a
  state directory.
- The desktop signer can't be used with the real app (see
  [modules/signer-desktop.md](modules/signer-desktop.md)).
- The USB product id is pid.codes' test id, `0x0001`. The project must register its own before
  any release.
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
- The signers run on Unix only, because the state directory fsyncs directories and the desktop
  signer uses a pseudo-terminal.
- The laptop signer is built and tested on macOS and Linux. Windows comes later.
- The laptop signer doesn't check for a network (decision 15). The user takes the laptop offline,
  and the signer's README explains the steps.
- On Linux the laptop signer can't keep its state out of backups automatically. Its README asks the
  user to exclude the state directory.

## Debt

- The workspace depends on frostsnap crates by a pinned git revision of a fork.
