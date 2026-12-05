# signer-pi

## Parked

The Pi signer is parked. Its code stays in the repository and still builds and tests, but no
more work is planned and it is not recommended for real funds. A Pi has no security chip, so a
stolen SD card can be attacked offline. Adding a chip required custom hardware.
The instructions below remain for experiments on signet.

[Phone signers](../../doc/design/phone-signer.md) are the new reference design.

`signer-pi` is the parked OpenFROST signer on a Raspberry Pi Zero 2 W with
[Adafruit's 1.3" Color TFT Bonnet](https://www.adafruit.com/product/4506). The bonnet has a
240×240 screen, a 5-way joystick and two buttons. The Pi plugs into the computer that runs the
Frostsnap app, and serves the app as a USB serial device named `FROST Signer`.

The signer is written and tested on a computer. It hasn't run on the board yet, and
[doc/pi-setup.md](../../doc/pi-setup.md#checks) lists what only the board can confirm.

## Screens

Every screen is drawn into a framebuffer, and a test compares 16 of them with PNGs.

| Idle | Keygen | Signing |
| --- | --- | --- |
| ![The idle screen](tests/screens/idle.png) | ![The keygen check](tests/screens/keygen.png) | ![A transaction to sign](tests/screens/sign-transaction.png) |

The other PNGs are in [tests/screens](tests/screens). The user confirms by holding A for 2 seconds,
or 6 to erase, and refuses with B. A prompt longer than the screen must be scrolled to its end
before a hold counts.

## Building

Build the signer for the Pi with this script, from the repository's root.

```sh
scripts/build-pi.sh
```

It builds in a Docker container and puts the binary at
`target/pi/aarch64-unknown-linux-gnu/release/signer-pi`. [doc/pi-setup.md](../../doc/pi-setup.md)
explains how to set up a Pi and install the binary. The binary runs only on Linux. Built for macOS,
it prints a note that points to `signer-desktop` and exits.

## Tests

The tests run on any Unix computer, with no hardware.

```sh
cargo test -p signer-pi
```

They drive the signer's screen with a fake hand that presses buttons on a timeline, a fake clock
and a fake display. A pseudo-terminal stands in for the USB gadget's serial port, and
`tests/pi_setup.rs` checks the files in [`pi/`](../../pi) against the code. After you change a
screen that has a PNG on purpose, draw its PNG again with this command, and look at the new image
before you add it to a commit.

```sh
UPDATE_SCREENS=1 cargo test -p signer-pi --test screens
```

## Internals

[doc/modules/signer-pi.md](../../doc/modules/signer-pi.md) describes the modules, the screen, the
buttons, backup entry, startup and the serial link.
