# Roadmap

## Done (2a)

- `signer-core`: Signer Protocol v1 (handshake, every v1 flow), encrypted state directory, device
  PRF. Tested end to end against `frostsnap_coordinator`'s `UsbSerialManager` and
  `frostsnap_core`'s coordinator.
- `signer-desktop`: development signer over a pseudo-terminal.

## Done (2b on the host)

- `signer-pi` has the screen and buttons (hold A to confirm, read to the end first), the joystick
  pickers for backups and the device password, unlocking and setup, the USB gadget's serial
  link, and state bound to the board's serial. It is tested on the host against a fake hand,
  clock and screen, with every screen compared to a PNG.
- `pi/` holds the configfs gadget (CDC-ACM, `1209:0001`, `OpenFROST`, `FROST Signer`), the
  systemd units, the `config.txt` lines (USB device-only, SPI, Wi-Fi and Bluetooth off by
  default) and `setup.sh`.

## Next

- **2b on the board.** Run the checks in [pi-setup.md](pi-setup.md#checks), for the screen's
  orientation, offset and colours, which button is A, and the gadget on the Mac.
- **2c.** Try it hands-on with the Frostsnap app, in a 2-of-3 wallet with Frostsnap devices, signing on signet.

## Known limitations

- **Restored or copied state can reuse a nonce.** `frostsnap_core`'s nonce streams are named by
  the app, which keeps every stream it has cached. A signer started from an older or copied state
  directory answers the app's nonce top-up with nonces it has already used, and the app signs
  with them next. The signer can't move to fresh streams alone: emptied slots leave the app with
  stale public nonces and signing breaks. Needs
  [frostsnap#694](https://github.com/frostsnap/frostsnap/issues/694), and the ignored tests in
  `crates/signer-core/tests/nonce_safety.rs` pin it. Until then, never restore or copy a state
  directory.
- The desktop signer can't be used with the real app yet (see modules/signer-desktop.md).
- The USB product id is pid.codes' test id, `0x0001`. Register our own before any release.
- The Pi's state is bound to the board's serial, which isn't secret because it is also the USB
  serial number. The binding stops a card moved or copied by mistake, not an attacker who
  controls another board's kernel.
- `signer-pi` has been built for `aarch64-unknown-linux-gnu` and its tests pass on 64-bit ARM
  Linux, but it hasn't run on a board yet.
- A backup's words are wiped from the page that showed them and from the entry that took them,
  but not from every temporary string or the framebuffer's copy. Memory is locked, so none of it
  reaches the SD card.
- If the app stops reading for 2 seconds in the middle of a session and then carries on, the
  signer has started over and waits for the app's magic bytes, while the app waits for a reply.
  The connection stalls until the app reconnects (unplug and plug in, or restart the app). The
  fix is a timeout in the app. Until then the signer never splices a frame onto half of one.
- The state directory format went to version 2 (the board check), so development state made by
  2a must be made again.
- Unix only (fsync of directories, pseudo-terminals).

## Tech debt

- The workspace depends on frostsnap crates by a pinned git revision of a fork.
