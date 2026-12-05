# signer-laptop

## Parked

The laptop signer is parked. Its code stays in the repository and still builds and tests, but
no more work is planned and it is not recommended for real funds. Its GUI library copies secrets
it can't wipe. [Phone signers](../../doc/design/phone-signer.md) replace the laptop as reference signers.

The OpenFROST laptop signer runs [`signer-core`](../signer-core) in a window, on a laptop kept
offline. It holds one share of a Frostsnap wallet and talks to the Frostsnap app over a serial
cable. On the cable it speaks the Signer Protocol exactly like a USB signer. It works with the app
built from the Signer Protocol branch ([frostsnap#696](https://github.com/frostsnap/frostsnap/pull/696))
with no change to the app, because the app finds the cable by its USB product string,
`FROST Signer`. [doc/try-it.md](../../doc/try-it.md) explains how to build that app.

Phase 8b's offline envelope remains the protocol for the wallet and phone signers. Phase 8c's
QR codec moves into a shared crate for the phones. Phases 8d, 8e and 8f are dropped, including
upstream app support, the hands-on Pi and laptop test, and Windows for the laptop signer.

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

On Linux, opening a serial port needs the `dialout` group (`uucp` on Arch). Run
`sudo usermod -aG dialout $USER`, then log in again. The window needs X11 or Wayland with OpenGL,
which every desktop provides.

## Screens

1. **Setup.** At first start, you choose a device password and type it twice. The device
   password unlocks the signer's shares on this laptop. It isn't part of any backup and changes no
   keys. If you forget it, restore the shares from their backup words.
2. **Unlocking.** At every start, you enter the device password.
3. **Home.** It shows the signer's name and short id, whether the Frostsnap app is connected, and
   the cable's port. You pick the port once, and the signer opens it again at every unlock.
   **Lock** stops the signer and asks for the device password again. The signer also locks itself
   after 10 minutes with no input in its window. Requests from the app don't count, so the app
   can't keep it unlocked.
4. **Prompts.** These come up when the app asks for something, and nothing happens until you
   answer on the laptop.
   - **Keygen check.** It shows the wallet's name, how many signers must sign, and the check
     code to compare with the app and every other signer.
   - **Signing.** It shows every output's address in groups of four with its amount, marks change
     as change, and shows the fee and fee rate. A banner warns when the network isn't mainnet.
   - **Address check.** It shows the address and its index.
   - **Backup.** It asks before it shows the backup. Then it shows the share number and 25 words,
     and asks you to confirm you wrote down the words.
   - **Backup entry.** To check a backup or restore a share, you enter the share number and 25
     words. Each word completes from the word list. Type a few letters and pick the word, or
     press Enter when only one word fits.
   - **Erasing.** You type the signer's name to confirm, or the word `erase` if it has no name.

Every prompt that asks something has Cancel, and a cancel from the app takes down the prompt.
Buttons work only once a prompt has been up for 0.6 s, so a click or key meant for the screen before
can't answer the new prompt. No button is a default. Enter presses a button only after you move to
it with Tab, and a new prompt never keeps that focus. Text from the app shows inert, in a box. A
character that could start a line, hide text, reorder it or draw over other lines (a pile of accents
on one letter) shows as `◊`. Locking forgets anything half typed.

## Cable

The cable is two USB-serial adapters, cross-wired. One goes in the laptop, and one goes in the
computer that runs the Frostsnap app.

```text
laptop adapter          app adapter ("FROST Signer")
     TX  ───────────────  RX
     RX  ───────────────  TX
     GND ───────────────  GND
     VCC        ✗         VCC     (leave the power pins unconnected)
```

- **Use the same logic level on both adapters, 3.3 V.** Never connect 5 V to a 3.3 V adapter.
- **Run the line at 19200 baud, 8N1, with no flow control.** That's the app's setting. A nonce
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

With `ftdi_eeprom`, set `product="FROST Signer"` in its config file and flash the adapter. Replug
the adapter, then check the string with `ioreg -p IOUSB -l | grep "USB Product Name"` on macOS, or
`udevadm info -a -n /dev/ttyUSB0 | grep '{product}'` on Linux.

On Linux the app needs its udev rule (`ATTRS{product}=="FROST Signer"`) to open the port. The app
on Windows can't see product strings, so the cable works only with the app on Linux or macOS.

## Offline

The signer doesn't check for a network, because you decide your own threat model. A laptop with its
Wi-Fi card removed and no Ethernet cable is the real air gap. Short of that, turn every radio off
and unplug every network cable.

- **Linux.** `sudo rfkill block all` turns off Wi-Fi, Bluetooth and mobile broadband, and
  `nmcli networking off` takes down every connection. Unplug any Ethernet cable. Then
  `ip -brief address` should show `lo` as the only active interface.
- **macOS.** Turn off Wi-Fi and Bluetooth in Control Center, and unplug any Ethernet adapter. Then
  System Settings › Network should show nothing connected.

## Backups

Never restore this laptop from a backup or a disk image to recover the signer. A signer started
from old state can be led to sign twice with one nonce, which gives away its share. Restore the
share from its backup words instead. On macOS the signer excludes its state directory from Time
Machine. On Linux, exclude the signer's folder from your backup tool by hand. By default it is
`$XDG_DATA_HOME/openfrost-signer`, or `~/.local/share/openfrost-signer` when `XDG_DATA_HOME` isn't
set. If you chose another state directory with `--state`, exclude it and the `.port` file beside
it from your backup tool.

## Tests

`cargo test -p signer-laptop` runs these tests, with no hardware.

- `end_to_end.rs` runs the session, its cable and the prompts against the app's real
  `UsbSerialManager` over an in-memory serial line. `app.rs` runs the whole window the same way,
  from the device password to the app connecting and an erase.
- `screens.rs` and `backup_screens.rs` put every prompt on screen with `egui_kittest`, and click
  and type into it by accessible name. They cover arming, focus and Enter, inert text and what it
  paints, the word picker, and a name for every control.
- The other files test each part in isolation. They cover the cable's reset signal, answers
  counted once and only for their screen, word completion, port listing, the state directory, and
  the serial link over a pseudo-terminal.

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

Internals are in [doc/modules/signer-laptop.md](../../doc/modules/signer-laptop.md).
