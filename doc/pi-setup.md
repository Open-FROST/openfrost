# Pi

## Parked

The Pi signer is parked. Its code stays in the repository and still builds and tests, but no
more work is planned and it is not recommended for real funds. A Pi has no security chip, so a
stolen SD card can be attacked offline. Adding a chip required custom hardware.
The instructions below remain for experiments on signet.

[Phone signers](design/phone-signer.md) are the new reference design.

This guide turns a Raspberry Pi Zero 2 W with Adafruit's 1.3" TFT Bonnet into an OpenFROST signer
that you plug into your Mac. It takes about half an hour, and most of that is waiting.

## Parts

- A Raspberry Pi Zero 2 W, or a 2 WH, which has its header already soldered.
- Adafruit's 1.3" Color TFT Bonnet (product 4506).
- A microSD card of at least 8 GB, and a card reader for the Mac.
- A micro-USB cable that carries data, not only power. Most Macs have only USB-C ports, so you
  need a USB-C to micro-USB data cable, or a USB-C adapter. Many cheap cables carry power alone,
  and through a power-only cable the Mac never sees the signer.
- On the Mac, [Raspberry Pi Imager](https://www.raspberrypi.com/software/) 2.0 or later, Docker
  (Docker Desktop or colima, with about 3 GB free) and this repository.

## 1. Bonnet

With the Pi unpowered, press the bonnet onto the Pi's 40-pin header, lined up with the edges of
the board. The screen sits over the Pi.

## 2. Card

Put the SD card in the Mac and open Raspberry Pi Imager. Imager asks its questions one screen at a
time, and **Next** moves on to the next screen.

1. **Device.** Choose **Raspberry Pi Zero 2 W**.
2. **OS.** Choose **Raspberry Pi OS (other)**, then **Raspberry Pi OS Lite (64-bit)**.
3. **Storage.** Choose your SD card.
4. **Hostname.** Type `openfrost`.
5. **Localisation.** Choose your capital city, which also sets the Wi-Fi country that the Pi's
   Wi-Fi needs. Check the time zone and keyboard layout that Imager suggests.
6. **User.** Choose a username and a password. The Copy and Install steps below use them to reach
   the Pi by SSH.
7. **Wi-Fi.** Choose the **Secure network** tab, and type your network's name and password. The Pi
   uses Wi-Fi only during the setup, because the setup switches off the radios.
8. **Remote access.** Turn on **Enable SSH**, and choose **Use password authentication**.
9. **Raspberry Pi Connect.** Don't turn on **Enable Raspberry Pi Connect**.
10. **Writing.** Check the summary and choose **Write**, then **I understand, erase and write**.
    macOS may ask for your password so Imager can write the card. Writing and verifying take a
    few minutes. When Imager says **Write complete!**, choose **Eject** if Imager hasn't ejected
    the card already, and remove the card.

If Imager shows **Interfaces & Features** for your Pi, don't turn on **Enable USB Gadget Mode**.
The signer makes its own USB device, and Imager's gadget would take the USB port first.

**Raspberry Pi OS Lite (64-bit)** is Debian 13. The signer also runs on
**Raspberry Pi OS (Legacy, 64-bit) Lite**, which is Debian 12, from the same menu.

## 3. Build

Build the signer on the Mac, in this repository.

```sh
scripts/build-pi.sh
```

It builds in a Docker container and puts the binary at
`target/pi/aarch64-unknown-linux-gnu/release/signer-pi`. The first build takes a few minutes. With
colima, keep this repository in your home folder. Colima's containers see your home folder by
default, and most other folders stay out of their reach.

## 4. Power

Put the SD card in the Pi. The Pi has three ports along one long edge. Counting from the SD card's
end, they are mini HDMI, **USB** and **PWR IN**, and the bonnet can hide their printed labels.
Plug the data cable into the Pi's **USB** port and the other end into the Mac. The Mac powers the
Pi through **USB**, and the signer reaches the app through the same cable later. **PWR IN** is for
a power supply, which the signer doesn't need.

The first start takes a few minutes while the Pi applies Imager's settings. The bonnet's screen
shows nothing until the signer is installed. The Pi is ready once it answers this command on the
Mac.

```sh
ping openfrost.local
```

Press Ctrl-C once replies arrive. If none arrive within five minutes, check the Wi-Fi name and
password, and write the card again.

## 5. Copy

Copy the signer to the Pi from this repository on the Mac, with your own username.

```sh
scp -r pi you@openfrost.local:openfrost
scp target/pi/aarch64-unknown-linux-gnu/release/signer-pi you@openfrost.local:openfrost/
```

The first time, scp asks whether you trust the Pi's key. Type `yes`, then the password you chose in
Imager.

## 6. Install

Run the setup on the Pi.

```sh
ssh you@openfrost.local
sudo ~/openfrost/setup.sh
```

The setup installs the signer and its USB serial port, and adds the signer's settings to
`config.txt`. It keeps the old file as `config.txt.before-openfrost`. From the next start, Wi-Fi
and Bluetooth are off by default, so no share can leave by radio. You decide whether to turn them
back on by deleting the two `disable-` lines in `config.txt`.

If this is your first board, keep Wi-Fi on until the [checks](#checks) pass, so you can still read
the signer's logs over SSH. Run this command on the Pi now.

```sh
sudo sed -i 's/^dtoverlay=disable-wifi/#dtoverlay=disable-wifi/' /boot/firmware/config.txt
```

Then restart the Pi.

```sh
sudo reboot
```

Unless you kept Wi-Fi on, SSH no longer reaches the Pi after the restart, and that is expected.

## 7. Password

About a minute after the restart, the screen says **New signer**.

| Control              | Action                                                                             |
| -------------------- | ---------------------------------------------------------------------------------- |
| **A** (button)       | It means yes. To confirm, hold it until the bar fills, for 2 seconds or 6 to erase. |
| **B** (button)       | It means no, or returns to the previous step.                                      |
| Joystick, pushed     | It moves the highlight, or scrolls a long screen.                                  |
| Joystick, pressed in | It picks the highlighted letter or word.                                           |

1. Press A to continue.
2. **New device password** shows a grid of letters, digits and symbols. Push the joystick to move
   the highlight, and press the joystick in to type the highlighted character. B deletes the last
   character. Press A when the password is complete.
3. **Type it again** asks for the same password.

The screen says **Setup** for a moment, then shows **OpenFROST** at the top and a green
**Ready.** From now on the signer asks for its **Device password** every time it starts, and
shows **Unlocking** while it opens its state. The device password unlocks this signer's shares on
this card. It isn't part of any backup and changes no keys. If you forget it, restore the shares
from their backup words.

## 8. Mac

The Pi has been plugged into the Mac through its **USB** port since step 4. These commands check
that the Mac sees the signer.

```sh
ls /dev/cu.usbmodem*
ioreg -p IOUSB -l | grep -A3 '"FROST Signer"'
```

A new `cu.usbmodem` port appears, and the USB device is named **FROST Signer**, made by
**OpenFROST**. When no port matches, zsh prints **no matches found**. System Information shows the
same device. Hold Option, open the Apple menu, choose **System Information**, and select **USB**
under **Hardware**. **FROST Signer** lists the manufacturer **OpenFROST**, vendor ID `0x1209`,
product ID `0x0001` and the board's serial number. If the Mac shows nothing new, try another
cable, because many micro-USB cables carry power alone.

The Frostsnap app built from the Signer Protocol branch, as [try-it.md](try-it.md#app) explains,
finds the signer by that name. The screen keeps showing **Ready.** until the app asks for
something, and [try-it.md](try-it.md#steps) walks through a first wallet. If the app is too old,
the signer shows **Update** after 5 seconds, with the line "This Frostsnap app doesn't support
other signers yet. Update the app."

## Copies

Never copy this SD card, or put it in another Pi. A signer started from a copy can be led to sign
twice with one nonce, which gives away its share. The card is bound to its board, so in another
Pi it shows **Wrong board**. To move a share, restore it from its backup words onto a new signer.

## Troubleshooting

- **The screen stays blank after the restart.** The signer didn't start. It waits for the USB
  gadget, so a gadget that fails keeps the screen blank too. Turn Wi-Fi back on as below and read
  both logs.
- **The Mac doesn't see the signer.** Check that the cable carries data and sits in **USB**, not
  **PWR IN**. If the signer still doesn't appear, read the gadget's log as below.
- **ssh refuses with a warning about a changed host key.** A newly written card gives the Pi a new
  key. Run `ssh-keygen -R openfrost.local` on the Mac and connect again.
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

The signer was built and tested without the board. Its setup also ran under systemd in containers
made from the Raspberry Pi OS Lite (64-bit) images, Debian 13 and the Legacy Debian 12. In each
one the signer started as its own user, inside its sandbox, and stopped at the missing screen. The
Zero 2 W's device tree, merged with the lines in `pi/config.txt`, sets one USB mode, `peripheral`.
Only the board can confirm the screen, the buttons, the USB port and the memory lock.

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

When every check passes, switch Wi-Fi off again on the Pi.

```sh
ssh you@openfrost.local
sudo sed -i 's/^#dtoverlay=disable-wifi/dtoverlay=disable-wifi/' /boot/firmware/config.txt
grep disable-wifi /boot/firmware/config.txt
```

The `grep` prints `dtoverlay=disable-wifi` with no `#` in front. If it prints nothing, add that line
back at the end of `/boot/firmware/config.txt`. Then restart the Pi with `sudo reboot`.
