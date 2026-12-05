# signer-pi

## Parked

The Pi signer is parked. Its code stays in the repository and still builds and tests, but no
more work is planned and it is not recommended for real funds. A Pi has no security chip, so a
stolen SD card can be attacked offline. Adding a chip required custom hardware.
The instructions below remain for experiments on signet.

[Phone signers](../design/phone-signer.md) are the new reference design.

`signer-pi` is the parked signer on a Raspberry Pi Zero 2 W with Adafruit's 1.3" Color TFT
Bonnet, which has a 240×240 ST7789 screen, a 5-way joystick and two buttons. It serves the
Frostsnap app over a USB CDC-ACM gadget, `/dev/ttyGS0`. [../pi-setup.md](../pi-setup.md) explains
how to set up a Pi.

Everything but `hardware.rs` builds and is tested on any Unix host. The hardware sits behind two
traits. `screen::Display` shows a frame, and `input::Buttons` reports which buttons are pressed.

## Modules

| Module      | Purpose                                                                       |
| ----------- | ----------------------------------------------------------------------------- |
| `ui`        | `PiUi`, the `SignerUi` for the screen and buttons, and the startup screens    |
| `screen`    | Pages and what each prompt says (`content`), drawing, the framebuffer         |
| `entry`     | The joystick pickers for a backup's share number and words, and the device password |
| `input`     | Buttons debounced into presses, with the joystick repeating while held        |
| `startup`   | Unlocking with the device password, setting up a new signer, or erasing a card |
| `serve`     | The session over the link, until an erase or a failure                        |
| `serial`    | `/dev/ttyGS0` in raw mode, as a `Transport`                                    |
| `board`     | The board's serial number, which the state is bound to                        |
| `bonnet`    | The bonnet's pins and the signer's paths, shared with `pi/`                   |
| `hardware`  | Linux only, the ST7789 through `mipidsi` over spidev and the buttons over gpiochip |

## Screen

- The screen is 240×240. Each screen is drawn into a `Frame` in memory, and the display driver
  sends only the band of rows from the first changed row to the last. A screen is redrawn only when
  it changes, and in 30 steps while A is held.
- A screen has a title bar, 8 lines of the 10×20 ISO 8859-1 font (22 columns), and a footer
  that names each button's action. A page longer than 8 lines scrolls with the joystick,
  and marks in the right gutter show that the page has more lines.
- App text is inert. Anything the font can't draw as itself shows as `?`. That covers controls,
  newlines, invisible and bidirectional marks, the no-break space, the soft hyphen and
  characters outside Latin-1. App text is wrapped by character, never at spaces, so nothing is
  lost or merged.
- Addresses, event ids and scripts are shown in groups of four, with four groups to a line, and a
  group is never split.

## Buttons

- **A means yes.** A prompt that acts is confirmed by holding A for 2 seconds, or 6 to erase, as
  on Frostsnap devices. A prompt longer than the screen must be scrolled to its end before the
  hold counts.
- **B means no, or the previous step.**
- **Stale presses are ignored.** A button that was already down, or still settling, when a
  screen appeared is ignored until it is let go, so a press meant for one screen never answers
  the next screen.
- **A hold is watched all the way.** It stops the moment A reads up, and starts again from then if
  A reads down again. Time the buttons went unread for more than 100 ms doesn't count.
- **Presses settle for 20 ms.** The joystick repeats after 400 ms, every 120 ms.

## Backups

The user enters the share number with up and down, then 25 words, then reviews every line. A word is
picked letter by letter from a grid that offers only letters that lead to a word. Once six or fewer
words are left, they are offered whole, so no word takes more than four letters. A word that other
words start with (CAR, CAN, WIN) is offered among the letters. B goes back a letter, then a word,
then to the share number, and then leaves backup entry. In the review, the joystick picks a line to
change, and A uses the words. `frost_backup`'s checksum catches a wrong word, and the review marks
the backup as not valid.

## Startup

1. `board::binding` reads the serial from the device tree, or else from `/proc/cpuinfo`.
2. `startup::unlock_or_create` sets up a new signer with a device password typed twice, or asks
   for the device password of an existing signer. A card from another board, a damaged one, or one
   whose device password is forgotten (B with nothing typed) can be erased after a 6-second hold.
3. `serve` shows the ready screen and runs the session. After an erase the process exits and
   systemd starts it again as a new signer, the way Frostsnap devices restart. If the screen, the
   buttons or the link fail, the signer shows the error until a button is pressed, then starts
   again.

## Link

The link is `/dev/ttyGS0`, opened non-blocking and raw, with no echo and `CLOCAL` set. When the
host goes, the tty hangs up, and the link closes it and opens it again on the next read, without
spinning. A frame that can't reach the host whole is reported as `TimedOut`. That covers no host,
a hang-up, and a host that reads nothing for 2 seconds. The rest of the frame is dropped, and the
session starts over and sends nothing until the app's magic bytes, so no frame is ever written
onto the end of half a frame.

## Tests

`cargo test -p signer-pi` drives `PiUi` with a fake hand that presses buttons on a timeline, a
fake clock and a fake screen. `tests/screens.rs` compares 16 screens with PNGs in
`tests/screens/`, and those PNGs show how the signer's screens look. After changing a screen on
purpose, run `UPDATE_SCREENS=1 cargo test -p signer-pi --test screens` and check the diff.
`tests/serial.rs` and `tests/serve.rs` use a pseudo-terminal for the gadget. `tests/pi_setup.rs`
checks `pi/` against the code, and runs the gadget script's refusals against fake device trees.

Only the board can test `hardware.rs`, the gadget on a real USB port, and what `config.txt` and the
systemd units do on real hardware. [pi-setup.md](../pi-setup.md#checks) lists what already ran in
containers made from Raspberry Pi OS images.
