# Pi

This guide turns a Raspberry Pi Zero 2 W with Adafruit's 1.3" TFT Bonnet into an OpenFROST signer
that you plug into your Mac. It takes about half an hour, and most of that is waiting.

## Parts

- A Raspberry Pi Zero 2 W, or a 2 WH, which has its header already soldered.
- Adafruit's 1.3" Color TFT Bonnet (product 4506).
- A microSD card of at least 8 GB.
- A micro-USB cable that carries data, not only power.
- On the Mac, [Raspberry Pi Imager](https://www.raspberrypi.com/software/), Docker (Docker
  Desktop or colima, with about 3 GB free) and this repository.

## 1. Bonnet

With the Pi unpowered, press the bonnet onto the Pi's 40-pin header, lined up with the edges of
the board. The screen sits over the Pi.

## 2. Card

Flash the SD card in Raspberry Pi Imager.

1. Choose the device **Raspberry Pi Zero 2 W**.
2. Choose the operating system **Raspberry Pi OS (other)**, then **Raspberry Pi OS Lite
   (64-bit)**.
3. Choose your SD card as the storage.
4. When Imager offers to edit the settings, set the hostname `openfrost`, a username and a password,
   and your Wi-Fi. The Wi-Fi is for setup only, because the setup turns off the Wi-Fi. On the
   Services tab, turn on SSH.
5. Write the card.

## 3. Build

Build the signer on the Mac, in this repository.

```sh
scripts/build-pi.sh
```

It builds in a Docker container and puts the binary at
`target/pi/aarch64-unknown-linux-gnu/release/signer-pi`. The first build takes a few minutes.

## 4. Power

Put the SD card in the Pi. Power it from a USB power supply in the port marked **PWR IN**, or
plug the Pi's **USB** port into the Mac. The first boot takes a minute or two. The bonnet's screen
stays dark until the signer is installed.

## 5. Copy

Copy the signer to the Pi from this repository on the Mac, with your own username.

```sh
scp -r pi you@openfrost.local:openfrost
scp target/pi/aarch64-unknown-linux-gnu/release/signer-pi you@openfrost.local:openfrost/
```

## 6. Install

Run the setup on the Pi, then restart the Pi.

```sh
ssh you@openfrost.local
sudo ~/openfrost/setup.sh
sudo reboot
```

The setup installs the signer and its USB serial port, and adds the signer's settings to
`config.txt`. It keeps the old file as `config.txt.before-openfrost`. After the restart Wi-Fi is
off, so SSH no longer reaches the Pi, and that is expected.

Wi-Fi and Bluetooth are off by default, so a share has no radio to leave by, and you decide
whether to turn them back on by deleting the two `disable-` lines in `config.txt`.

## 7. Password

The screen says **New signer**.

| Control              | Action                                                                             |
| -------------------- | ---------------------------------------------------------------------------------- |
| **A** (button)       | It means yes. To confirm, hold it until the bar fills, for 2 seconds or 6 to erase. |
| **B** (button)       | It means no, or returns to the previous step.                                      |
| Joystick, pushed     | It moves the highlight, or scrolls a long screen.                                  |
| Joystick, pressed in | It picks the highlighted letter or word.                                           |

1. Press A to continue.
2. Choose a device password. Move to a character and press the joystick in to type the character. B
   deletes the last character. Press A when the password is complete.
3. Type the password again.

The screen says **Ready**. From now on the signer asks for its device password every time it
starts. The device password unlocks this signer's shares on this card. It isn't part of any
backup and changes no keys. If you forget it, restore the shares from their backup words.

## 8. Mac

Plug the micro-USB cable into the Pi's **USB** port, which is the one nearer the middle of the
board, not PWR IN. Plug the other end into the Mac. The Pi takes its power from the Mac through
the cable.

These commands check that the Mac sees the signer.

```sh
ls /dev/cu.usbmodem*
ioreg -p IOUSB -l | grep -A3 '"FROST Signer"'
```

A new `cu.usbmodem` port appears, and the USB device is named **FROST Signer**, made by
**OpenFROST**. The Frostsnap app (built from the Signer Protocol branch) finds the signer by that
name. If the app is too old, the signer shows that after 5 seconds.

## Copies

Never copy this SD card, or put it in another Pi. A signer started from a copy can be led to sign
twice with one nonce, which gives away its share. The card is bound to its board, so in another
Pi it shows **Wrong board**. To move a share, restore it from its backup words onto a new signer.

## Troubleshooting

- **The signer stops with an error.** It shows the error. Press A or B to start it again.
- **The device password is forgotten.** At the password screen, press B with nothing typed. The
  signer offers to erase its state. Hold A for 6 seconds, then restore the shares from their backup
  words.
- **You want to read the logs, or update the signer.** Turn Wi-Fi back on for a while. Put the SD
  card in the Mac, open the `bootfs` volume, and put a `#` in front of `dtoverlay=disable-wifi` in
  `config.txt`. Start the Pi and read the logs with these commands.

  ```sh
  ssh you@openfrost.local
  journalctl -b -u openfrost-signer -u openfrost-usb-gadget
  ```

  To update, copy the new binary over as in step 5, run
  `sudo install -m 0755 ~/openfrost/signer-pi /usr/local/bin/signer-pi` and restart the Pi. Take
  the `#` out again when you are finished.

## Checks

The code was built and tested without the board. Only the board can confirm these things.

1. **The screen.** The picture is upright, with the title at the top and the joystick on the left.
   It isn't shifted, and the colours are right, with a dark teal title bar and a green "Ready." If
   it is upside down or shifted by 80 pixels, change `Orientation::new()` in `Screen::open` in
   `crates/signer-pi/src/hardware.rs` to `Orientation::new().rotate(Rotation::Deg180)`, and add
   `Rotation` to the `mipidsi::options` import at the top of that file. If the colours are
   inverted, remove the `invert_colors` line from `Screen::open`.
2. **The buttons.** A confirms and B refuses. If they are swapped, swap their pins in
   `crates/signer-pi/src/bonnet.rs`. Check that the joystick directions match the screen.
3. **The USB port.** `ioreg` on the Mac shows FROST Signer from OpenFROST, with the board's serial
   number. If the Mac doesn't show the signer, `journalctl -b -u openfrost-usb-gadget` (with
   Wi-Fi on) gives the reason.
4. **The start.** The signer asks for a device password and doesn't show "Stopped". If it reports
   that it couldn't lock its memory, the unit's `LimitMEMLOCK=infinity` didn't apply.
