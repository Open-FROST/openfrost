# pi

## Parked

The Pi signer is parked. Its code stays in the repository and still builds and tests, but no
more work is planned and it is not recommended for real funds. A Pi has no security chip, so a
stolen SD card can be attacked offline. Adding a chip required custom hardware.
The instructions below remain for experiments on signet.

[Phone signers](../doc/design/phone-signer.md) are the new reference design.

These files turn a fresh Raspberry Pi OS Lite (64-bit) into an OpenFROST signer.
[doc/pi-setup.md](../doc/pi-setup.md) explains how to copy them to the Pi with the `signer-pi`
binary and run the setup.

| File | Purpose |
| --- | --- |
| [`setup.sh`](setup.sh) | The setup script, run once on the Pi as root |
| [`config.txt`](config.txt) | The lines the setup adds to the Pi's `config.txt` |
| [`usb-gadget.sh`](usb-gadget.sh) | The script that makes the Pi a USB serial device at boot |
| [`openfrost-usb-gadget.service`](openfrost-usb-gadget.service) | The systemd unit that runs the gadget script |
| [`openfrost-signer.service`](openfrost-signer.service) | The systemd unit that runs the signer |

## setup.sh

`sudo ./setup.sh` installs the signer at `/usr/local/bin/signer-pi`, the gadget script at
`/usr/local/sbin/openfrost-usb-gadget`, and both units in `/etc/systemd/system`. It makes the
`openfrost` system user, with login disabled. It appends `config.txt` to the Pi's own `config.txt`
once, and keeps the old file as `config.txt.before-openfrost`. It masks the login prompt on the
gadget's serial port, turns off Bluetooth's serial service, and enables both units. The script
refuses to run unless it runs as root, on 64-bit ARM Linux, with the binary beside it or at the
path given as its first argument. Running it again installs the files again and leaves `config.txt`
alone. A restart starts the signer.

## config.txt

These lines turn on SPI for the screen, make the USB port a device port only, turn off Wi-Fi and
Bluetooth, pull up the button pins, and switch on the screen's backlight. The USB port can't
become a host port, whatever cable or adapter is connected. Wi-Fi and Bluetooth are off by
default, and deleting the two `disable-` lines re-enables Wi-Fi and Bluetooth.

## usb-gadget.sh

The gadget script makes one CDC-ACM serial port through configfs, which the Pi sees as
`/dev/ttyGS0`. The USB device's product string is `FROST Signer` and its manufacturer is
`OpenFROST`, so the Frostsnap app finds the device. Its serial number is the board's serial number.
Its vendor id is pid.codes' and its product id is pid.codes' test id, `1209:0001`. The project must
register a product id of its own before any release. The script refuses to start unless `config.txt`
makes the USB port a device port only.

## Units

`openfrost-usb-gadget.service` runs the gadget script once at boot, before the signer starts.
`openfrost-signer.service` runs the signer as the `openfrost` user, and starts it again whenever
it ends, for example after an erase. The unit keeps the signer's state in
`/var/lib/openfrost`, readable by that user alone. It lets the signer lock its memory, turns core
dumps off, and sandboxes the process with no network sockets.

## Tests

`crates/signer-pi/tests/pi_setup.rs` checks these files against the code. It checks the USB
identity the app looks for, the bonnet's pins, the signer's paths, and that both shell scripts
parse. It also runs the gadget script against fake device trees, where the script refuses to
start and gives its reason. The rest needs a board, apart from the one-off container runs that
[doc/pi-setup.md](../doc/pi-setup.md#checks) describes.
