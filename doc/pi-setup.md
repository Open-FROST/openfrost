# Set up the Raspberry Pi signer

This turns a Raspberry Pi Zero 2 W with Adafruit's 1.3" TFT Bonnet into an OpenFROST signer that
you plug into your Mac. It takes about half an hour, most of it waiting.

## What you need

- A Raspberry Pi Zero 2 W (or 2 WH, with its header already on).
- Adafruit's 1.3" Color TFT Bonnet (product 4506).
- A microSD card, 8 GB or more.
- A micro-USB cable that carries data, not only power.
- On the Mac: [Raspberry Pi Imager](https://www.raspberrypi.com/software/), Docker (Docker Desktop
  or colima, with about 3 GB free), and this repository.

## 1. Put the bonnet on

With the Pi unpowered, press the bonnet onto the Pi's 40-pin header, lined up with the edges of
the board. The screen sits over the Pi.

## 2. Flash the SD card

In Raspberry Pi Imager:

1. Device: **Raspberry Pi Zero 2 W**.
2. Operating system: **Raspberry Pi OS (other)**, then **Raspberry Pi OS Lite (64-bit)**.
3. Storage: your SD card.
4. When it asks, edit the settings:
   - hostname `openfrost`;
   - a username and password;
   - your Wi-Fi. It is used for setup only: the setup turns Wi-Fi off;
   - on the Services tab, turn on SSH.
5. Write the card.

## 3. Build the signer on the Mac

In this repository:

```sh
scripts/build-pi.sh
```

It builds in a Docker container and puts the binary at
`target/pi/aarch64-unknown-linux-gnu/release/signer-pi`. The first build takes a few minutes.

## 4. Start the Pi

Put the SD card in the Pi. Power it: plug a USB power supply into the port marked **PWR IN**, or
plug the Pi's **USB** port into the Mac. The first boot takes a minute or two. The bonnet's
screen stays dark until the signer is installed.

## 5. Copy the signer to the Pi

From this repository on the Mac (use your username):

```sh
scp -r pi you@openfrost.local:openfrost
scp target/pi/aarch64-unknown-linux-gnu/release/signer-pi you@openfrost.local:openfrost/
```

## 6. Run the setup

```sh
ssh you@openfrost.local
sudo ~/openfrost/setup.sh
sudo reboot
```

The setup installs the signer and its USB serial port, and adds the signer's settings to
`config.txt` (it keeps the old file as `config.txt.before-openfrost`). After the reboot Wi-Fi is
off, so SSH no longer reaches the Pi. That is expected.

Wi-Fi and Bluetooth are off by default, so a share has no radio to leave by; that is your call to change (delete the two `disable-` lines in `config.txt`).

## 7. First start

The screen says **New signer**. The controls:

| Control              | Does                                                                |
| -------------------- | ------------------------------------------------------------------- |
| **A** (button)       | Yes. To confirm, hold it until the bar fills: 2 seconds, 6 to erase |
| **B** (button)       | No, or back                                                         |
| Joystick, pushed     | Move, or scroll a long screen                                       |
| Joystick, pressed in | Pick the highlighted letter or word                                 |

1. Press A to go on.
2. Choose a device password. Move to a character and press the joystick in to type it. B
   deletes the last one. Press A when you are done.
3. Type it again.

The screen says **Ready**. From now on the signer asks for its device password every time it
starts. The device password unlocks this signer's shares on this card. It isn't part of any
backup and changes no keys. If you forget it, restore the shares from their backup words.

## 8. Plug it into the Mac

Plug the micro-USB cable into the Pi's **USB** port (the one nearer the middle of the board, not
PWR IN) and into the Mac. The Pi takes its power from the Mac through it.

To check the Mac sees the signer:

```sh
ls /dev/cu.usbmodem*
ioreg -p IOUSB -l | grep -A3 '"FROST Signer"'
```

A new `cu.usbmodem` port appears, and the USB device is named **FROST Signer**, made by
**OpenFROST**. The Frostsnap app (built from the Signer Protocol branch) finds it by that name.
If the app is too old, the signer says so after 5 seconds.

## Never copy the card

Never copy this SD card, or put it in another Pi: a signer started from a copy can be led to sign
twice with one nonce, which gives its share away. The card is bound to its board, so in another
Pi it says **Another board's card**. To move a share, restore it from its backup words onto a
new signer.

## If something goes wrong

- **The signer stops with an error.** It shows the error. Press A or B and it starts again.
- **Forgot the device password.** At the password screen, press B with nothing typed. The
  signer offers to erase itself: hold A for 6 seconds. Then restore the shares from their backup
  words.
- **To read the logs, or update the signer,** turn Wi-Fi back on for a while: put the SD card in
  the Mac, open the `bootfs` volume, and put a `#` in front of `dtoverlay=disable-wifi` in
  `config.txt`. Start the Pi, then:

  ```sh
  ssh you@openfrost.local
  journalctl -b -u openfrost-signer -u openfrost-usb-gadget
  ```

  To update, copy the new binary over as in step 5, then
  `sudo install -m 0755 ~/openfrost/signer-pi /usr/local/bin/signer-pi` and reboot. Take the `#`
  out again when you are done.

## First checks on new hardware

The code was built and tested without the board. These are the things only the board can
confirm:

1. **The screen.** The picture is upright (title at the top, joystick on the left), not
   shifted, and the colours are right (the title bar is dark teal, "Ready." is green). If it is
   upside down or shifted by 80 pixels, try `Rotation::Deg180` in `Screen::open` in
   `crates/signer-pi/src/hardware.rs`; if the colours are inverted, drop `invert_colors`.
2. **The buttons.** A confirms and B says no. If they are swapped, swap their pins in
   `crates/signer-pi/src/bonnet.rs`. Check that the joystick directions match the screen.
3. **The USB port.** `ioreg` on the Mac shows FROST Signer from OpenFROST, with the board's serial
   number. If not: `journalctl -b -u openfrost-usb-gadget` (with Wi-Fi on) says why.
4. **The signer starts.** It asks for a device password, not "Stopped". If it says it couldn't
   lock its memory, the unit's `LimitMEMLOCK=infinity` didn't apply.
