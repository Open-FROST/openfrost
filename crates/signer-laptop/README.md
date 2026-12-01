# signer-laptop

The OpenFROST laptop signer: [`signer-core`](../signer-core) in a window, on a laptop kept
offline. It holds one share of a Frostsnap wallet and talks to the Frostsnap app over a serial
cable, with the Signer Protocol exactly as a USB signer speaks it. It works with the app as it is
today: the app finds the cable by its USB product string, `FROST Signer`.

QR codes and files (phases 8b and 8c of the design) come later. Windows comes after Linux and
macOS.

## Build and run

```sh
cargo run --release -p signer-laptop
cargo run --release -p signer-laptop -- --state ~/signer-test   # another state directory
```

It keeps its state in the laptop's local app data:

| OS    | State directory                                               |
| ----- | ------------------------------------------------------------- |
| macOS | `~/Library/Application Support/org.openfrost.signer/state`    |
| Linux | `$XDG_DATA_HOME/openfrost-signer/state` (`~/.local/share/…`)  |

The port the signer used last is remembered beside it, in `state.port`.

On Linux, opening a serial port needs the `dialout` group (`uucp` on Arch):
`sudo usermod -aG dialout $USER`, then log in again. The window needs X11 or Wayland with
OpenGL, which every desktop has.

## What you see

1. **Set up** (first start): choose a device password and type it twice. The device password
   unlocks the signer's shares on this laptop. It isn't part of any backup and changes no keys.
   If you forget it, restore the shares from their backup words.
2. **Unlock** at every start, with the device password.
3. **Home**: the signer's name and short id, whether the Frostsnap app is connected, and the
   cable's port. Pick the port once; the signer opens it again at every unlock. **Lock** stops
   the signer and asks for the device password again. It locks by itself after 10 minutes with
   no input on the laptop; requests from the app don't count, so they can't keep it unlocked.
4. **Prompts**, when the app asks for something. Nothing happens until you answer on the laptop:
   - **Check the new wallet:** its name, how many signers must sign, and the check code to
     compare with the app and every other signer.
   - **Sign:** every output's address in groups of four with its amount, change marked as
     change, the fee and fee rate, and a banner when the network isn't mainnet.
   - **Check this address:** the address and its index.
   - **Show the backup?**, then the share number and 25 words, then "I've written it down".
   - **Check your backup / Restore a share:** the share number and 25 words, each completed
     from the word list: type a few letters and pick the word, or press Enter when one fits.
   - **Erase this signer?**: type its name to confirm.

Every prompt that asks something has Cancel. When the app cancels, the prompt goes away. Buttons
work only once a prompt has been up for 0.6 s, so a click or key meant for the screen before can't
answer it. No button is a default: Enter presses one only after you move to it with Tab, and a new
prompt never keeps that focus. Text from the app is shown inert, in a box: characters that could
start a line, hide text, reorder it or draw over other lines (a pile of accents on one letter)
show as `◊`. Locking forgets anything half typed.



## The cable

Two USB-serial adapters, cross-wired: one in the laptop, one in the computer that runs the
Frostsnap app.

```text
laptop adapter          app adapter ("FROST Signer")
     TX  ───────────────  RX
     RX  ───────────────  TX
     GND ───────────────  GND
     VCC        ✗         VCC     (leave the power pins unconnected)
```

- **Both adapters at the same logic level**, 3.3 V. Never connect 5 V to a 3.3 V adapter.
- **The line is 19200 baud, 8N1, no flow control:** the app's setting. A nonce top-up (about
  8 KB) takes about 4 s.
- **The app's adapter must have the product string `FROST Signer`.** The app opens no other
  port.
- **The laptop's adapter can be any adapter.** You pick its port on the home screen.

### Which adapters work

| Chip                                    | Product string                                                    |
| --------------------------------------- | ----------------------------------------------------------------- |
| FTDI FT232R, FT231X; FT232H with EEPROM | Programmable: `ftdi_eeprom` (libftdi) or FTDI's FT_PROG          |
| Silicon Labs CP2102N                    | Programmable: Simplicity Studio's Xpress Configurator, or `cp210xsmt` |
| WCH CH340                               | Fixed. Not on the app's side; fine on the laptop's side           |

With `ftdi_eeprom`, set `product="FROST Signer"` in its config file and flash it. Replug the
adapter, then check the string: `ioreg -p IOUSB -l | grep "USB Product Name"` on macOS, or
`udevadm info -a -n /dev/ttyUSB0 | grep '{product}'` on Linux.

The app needs its udev rule on Linux to open the port (`ATTRS{product}=="FROST Signer"`). The app
on Windows can't see product strings, so the cable works only with the app on Linux or macOS.

## Taking the laptop offline

The signer doesn't check for a network: you decide your own threat model. A laptop with its
Wi-Fi card removed and no Ethernet cable is the real air gap. Short of that:

- **Linux:** `sudo rfkill block all` turns off Wi-Fi, Bluetooth and mobile broadband;
  `nmcli networking off` takes every connection down; unplug any Ethernet cable. Check with
  `ip -brief address`: only `lo` should be up.
- **macOS:** turn off Wi-Fi and Bluetooth in Control Center, unplug any Ethernet adapter, and
  check System Settings › Network shows nothing connected.

## Keep the state out of backups

Never restore this laptop from a backup or a disk image to recover the signer: a signer started
from old state can be led to sign twice with one nonce, which gives its share away. Restore the
share from its backup words instead. On macOS the signer excludes its state directory from Time
Machine. On Linux, exclude `~/.local/share/openfrost-signer` from your backup tool yourself.

## Tests

`cargo test -p signer-laptop` runs, with no hardware:

- the session, its cable and the prompts against the app's real `UsbSerialManager` over an
  in-memory serial line (`end_to_end.rs`), and the whole window, from the device password to the
  app connecting and an erase (`app.rs`);
- every prompt on screen with `egui_kittest`, clicked and typed into by accessible name
  (`screens.rs`, `backup_screens.rs`): arming, focus and Enter, inert text and what it paints,
  the word picker, and a name for every control;
- the parts on their own: the cable's reset signal, answers counted once and only for their
  screen, word completion, port listing, the state directory and the serial link over a
  pseudo-terminal.

## Modules

| Module    | What it does                                                                 |
| --------- | ---------------------------------------------------------------------------- |
| `app`     | The window: the device password, then the running signer; lock and idle lock |
| `engine`  | The session on a thread of its own, and the laptop signer's announcement     |
| `cable`   | The laptop's end of the cable; sends the reset signal on every port change    |
| `prompts` | The screen the session puts up, and the answers the window hands back        |
| `screens` | Drawing: home, the password forms, every prompt, the backup words            |
| `ports`   | Listing serial ports, the link at 19200 8N1, and the port remembered          |
| `state`   | Where the state lives; creating and unlocking it off the window's thread     |
| `words`   | Entering a backup with completion from the word list                         |
| `text`    | App text made inert; addresses in groups; amounts                             |

Internals are in [doc/modules/signer-laptop.md](../../doc/modules/signer-laptop.md).
