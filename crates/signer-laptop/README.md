# signer-laptop

## Parked

The project parked the laptop signer. Its code stays in the repository and still builds and
tests. The project plans no more work on the laptop signer and doesn't recommend it for real
funds. Its GUI library copies secrets that the signer can't wipe.
[Phone signers](../../doc/design/phone-signer.md) replace the laptop as reference signers.

The OpenFROST laptop signer runs [`signer-core`](../signer-core) in a window, on a laptop kept
offline. It holds one share of a wallet, and on a serial cable it speaks the Signer Protocol
exactly like a USB signer. Frostsnap hasn't merged the Signer Protocol
([frostsnap#696](https://github.com/frostsnap/frostsnap/pull/696)), so the Frostsnap app doesn't
open the laptop signer. The app built from the protocol branch has the code, with no other change,
and finds the cable by its USB product string, `FROST Signer`. The laptop signer's Rust tests pass
against that app's serial code, but nobody has run the two together yet.
[doc/try-it.md](../../doc/try-it.md) explains how to build that app.

Phase 8b's offline envelope remains the protocol for the wallet and phone signers. Phase 8c's
QR codec moves into a shared crate for the phones. The project dropped phases 8d, 8e and 8f. The
dropped work includes upstream app support, the hands-on signer test, and Windows for the laptop
signer.

## Running

```sh
cargo run --release -p signer-laptop
cargo run --release -p signer-laptop -- --state ~/signer-test   # another state directory
```

The signer keeps its state in the laptop's local app data.

| OS    | Directory                                                     |
| ----- | ------------------------------------------------------------- |
| macOS | `~/Library/Application Support/org.openfrost.signer/state`    |
| Linux | `$XDG_DATA_HOME/openfrost-signer/state` (`~/.local/share/…`)  |

The signer remembers the port it used last in `state.port`, beside the state directory.

On Linux, the user needs the `dialout` group (`uucp` on Arch) to open a serial port. Run
`sudo usermod -aG dialout $USER`. Then log in again. The window needs X11 or Wayland with OpenGL,
which every desktop provides.

## Screens

1. **Setup.** At first start, you choose a device password and type it twice. The device
   password unlocks the signer's shares on this laptop. It isn't part of any backup and changes no
   keys. Restore the shares from their backup words if you forget the device password.
2. **Unlocking.** At every start, you enter the device password.
3. **Home.** It shows three things.
   - The signer's name and short id
   - Whether the signer has a connection to the Frostsnap app
   - The cable's port

   You pick the port once, and the signer opens the port again at every unlock. **Lock** stops the
   signer and asks for the device password again. The signer also locks itself after 10 minutes
   with no input in its window. Requests from the app don't count, so the app can't keep the
   signer unlocked.
4. **Prompts.** Prompts appear when the app asks for something. Nothing happens until you answer
   on the laptop.
   - **Keygen check.** It shows the wallet's name, how many signers must sign, and the check
     code to compare with the app and every other signer.
   - **Signing.** It shows every output's address in groups of four with its amount, marks change
     as change, and shows the fee and fee rate. A banner warns when the network isn't mainnet.
   - **Address check.** It shows the address and its index.
   - **Backup.** It asks before it shows the backup. Then it shows the share number and 25 words,
     and asks you to confirm that you wrote down the words.
   - **Backup entry.** To check a backup or restore a share, you enter the share number and 25
     words. Each word completes from the word list. Type a few letters and pick the word. You can
     press Enter instead when only one word fits.
   - **Erasing.** You type the signer's name to confirm, or the word `erase` if it has no name.

Every prompt that asks something has Cancel, and a cancel from the app removes the prompt. A
prompt's buttons work only after the prompt shows for 0.6 s. A click or key meant for the screen
before therefore can't answer the new prompt. No button is a default. Enter presses a button only
after you move to it with Tab, and a new prompt never keeps that focus.

Text from the app shows inert, in a box. Some characters could start a line, hide text, reorder
text or draw over other lines (a pile of accents on one letter). Each such character shows as
`◊`. A lock forgets any half-typed input.

## Cable

The cable is two USB-serial adapters, cross-wired. One goes in the laptop, and the other goes in
the computer that runs the Frostsnap app.

```text
laptop adapter          app adapter ("FROST Signer")
     TX  ───────────────  RX
     RX  ───────────────  TX
     GND ───────────────  GND
     VCC        ✗         VCC     (leave the power pins unconnected)
```

- **Use the same logic level on both adapters, 3.3 V.** Never connect 5 V to a 3.3 V adapter.
- **Run the line at 19200 baud, 8N1, with no flow control.** The app uses this setting. A nonce
  top-up (about 8 KB) takes about 4 s.
- **Give the app's adapter the product string `FROST Signer`.** Apart from Frostsnap's own USB
  ids, the app opens no other port.
- **Use any adapter on the laptop's side.** You pick its port on the home screen.

### Adapters

Only some adapters can carry the product string.

| Chip                                    | Product string                                                         |
| --------------------------------------- | ---------------------------------------------------------------------- |
| FTDI FT232R, FT231X, FT232H with EEPROM | You can set it with `ftdi_eeprom` (libftdi) or FTDI's FT_PROG.          |
| Silicon Labs CP2102N                    | You can set it with Simplicity Studio's Xpress Configurator or `cp210xsmt`. |
| WCH CH340                               | Many variants have a fixed string, which can't serve the app's side. Any variant works on the laptop's side. |

Set the string with `ftdi_eeprom` in four steps.

1. Set `product="FROST Signer"` in the `ftdi_eeprom` config file.
2. Flash the adapter.
3. Replug the adapter.
4. Check the string with `ioreg -p IOUSB -l | grep "USB Product Name"` on macOS, or
   `udevadm info -a -n /dev/ttyUSB0 | grep '{product}'` on Linux.

On Linux the app needs its udev rule (`ATTRS{product}=="FROST Signer"`) to open the port. The app
on Windows can't see product strings, so the cable works only with the app on Linux or macOS.

## Offline

The signer doesn't check for a network, because you decide your own threat model. A laptop with
its Wi-Fi card removed and no Ethernet cable is the real air gap. Without that setup, turn off
every radio. Unplug every network cable.

- **Linux.** `sudo rfkill block all` turns off Wi-Fi, Bluetooth and mobile broadband, and
  `nmcli networking off` stops every connection. Unplug any Ethernet cable. Then
  `ip -brief address` should show `lo` as the only active interface.
- **macOS.** Turn off Wi-Fi and Bluetooth in Control Center. Unplug any Ethernet adapter. Then
  System Settings › Network should show nothing connected.

## Backups

Never restore this laptop from a backup or a disk image to recover the signer. An attacker can
make a signer that started from old state sign twice with one nonce. Two signatures with one nonce
give away the share. Restore the share from its backup words instead.

On macOS the signer excludes its state directory from Time Machine. On Linux, exclude the
signer's folder from your backup tool by hand. The default folder is
`$XDG_DATA_HOME/openfrost-signer`, or `~/.local/share/openfrost-signer` without `XDG_DATA_HOME`.
For a state directory chosen with `--state`, exclude that directory and the `.port` file beside
it from your backup tool.

## Tests

`cargo test -p signer-laptop` runs these tests without hardware.

- `end_to_end.rs` runs the session, its cable and the prompts against the app's real
  `UsbSerialManager` over an in-memory serial line. `app.rs` runs the whole window the same way,
  from the device password to the app's connection and an erase.
- `screens.rs` and `backup_screens.rs` put every prompt on screen with `egui_kittest`, and click
  and type into it by accessible name. They cover five areas.
  - Arming
  - Focus and Enter
  - Inert text and what it paints
  - The word picker
  - A name for every control
- The other files test each part in isolation. They cover six areas.
  - The cable's reset signal
  - Answers counted once and only for their screen
  - Word completion
  - Port listing
  - The state directory
  - The serial link over a pseudo-terminal

## Modules

| Module    | Purpose                                                                         |
| --------- | ------------------------------------------------------------------------------- |
| `app`     | The window, with the device password, the running signer, and lock and idle lock |
| `engine`  | The session on a thread of its own, and the laptop signer's announcement        |
| `cable`   | The laptop's end of the cable, which sends the reset signal on every port change |
| `prompts` | The screen the session puts up, and the answers the window hands back           |
| `screens` | Drawing home, the password forms, every prompt and the backup words             |
| `ports`   | Listing serial ports, the link at 19200 8N1, and the remembered port            |
| `state`   | Where the state lives, and creating and unlocking it off the window's thread    |
| `words`   | Entering a backup with completion from the word list                            |
| `text`    | App text made inert, addresses in groups, and amounts                           |

[doc/modules/signer-laptop.md](../../doc/modules/signer-laptop.md) describes the internals.
