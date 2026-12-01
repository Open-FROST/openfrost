# signer-pi

The reference signer on a Raspberry Pi Zero 2 W with Adafruit's 1.3" Color TFT Bonnet (240×240
ST7789 screen, 5-way joystick, two buttons). It serves the Frostsnap app over a USB CDC-ACM
gadget, `/dev/ttyGS0`. Setting up a Pi: [../pi-setup.md](../pi-setup.md).

Everything but `hardware.rs` builds and is tested on any Unix host. The hardware sits behind two
traits: `screen::Display` (show a frame) and `input::Buttons` (what is down now).

## Modules

| Module      | What it does                                                                  |
| ----------- | ----------------------------------------------------------------------------- |
| `ui`        | `PiUi`, the `SignerUi` for the screen and buttons, and the startup screens    |
| `screen`    | Pages and what each prompt says (`content`), drawing, the framebuffer         |
| `entry`     | The joystick pickers: a backup's share number and words, the device password  |
| `input`     | Buttons debounced into presses, the joystick repeating while held             |
| `startup`   | Unlock with the device password, set up a new signer, or erase a card         |
| `serve`     | The session over the link, until an erase or a failure                        |
| `serial`    | `/dev/ttyGS0` in raw mode, as a `Transport`                                    |
| `board`     | The board's serial number, which the state is bound to                        |
| `bonnet`    | The bonnet's pins and the signer's paths, shared with `pi/`                   |
| `hardware`  | Linux only: the ST7789 through `mipidsi` over spidev, the buttons over gpiochip |

## The screen

- 240×240, drawn into a `Frame` in memory and sent whole; the display driver sends only the
  rows that changed. A screen is redrawn only when it changes, and while A is held, in 30 steps
  of the hold.
- Title bar, 8 lines of the 10×20 ISO 8859-1 font (22 columns), and a footer that says what the
  buttons do. A page longer than 8 lines scrolls with the joystick; marks in the right gutter
  say there is more.
- **App text is inert.** Anything the font can't draw as itself (controls, newlines, invisible
  and bidirectional marks, no-break space, soft hyphen, characters outside Latin-1) shows as
  `?`. App text is wrapped by character, never at spaces, so nothing is lost or merged.
- Addresses, event ids and scripts are shown in groups of four, four groups to a line; a group
  is never split.

## The buttons

- **A** is yes. A prompt that acts is confirmed by holding A for 2 seconds (6 to erase), as on
  Frostsnap devices. A prompt longer than the screen must be scrolled to its end before the hold
  counts.
- **B** is no, or back.
- A button that was already down when a screen appeared is ignored until it is let go: a press
  meant for one screen never answers the next.
- Presses settle for 20 ms. The joystick repeats after 400 ms, every 120 ms.

## Entering a backup

The share number (up and down), then 25 words, then a review of every line. A word is picked
letter by letter from a grid that offers only letters that lead to a word; once six or fewer
words are left they are offered whole, so no word takes more than four letters. A word that
other words start with (CAR, CAN, WIN) is offered among the letters. B goes back a letter, then
a word, then to the share number, then out. In the review, the joystick picks a line to change,
and A uses the words; `frost_backup`'s checksum catches a wrong word, and the review says so.

## Starting

1. `board::binding` reads the serial from the device tree (or `/proc/cpuinfo`).
2. `startup::unlock_or_create`: a new signer is set up with a device password typed twice; an
   existing one asks for it. A card from another board, a damaged one, or one whose password is
   forgotten (B with nothing typed) can be erased after a 6-second hold.
3. `serve` shows the ready screen and runs the session. After an erase the process exits and systemd starts it again, as a
   new signer, as Frostsnap devices restart. If the screen or buttons fail, or the link fails,
   the error is shown until a button is pressed, and the signer starts again.

## The serial link

`/dev/ttyGS0`, opened non-blocking and raw (no echo, `CLOCAL`). When the host goes, the tty hangs
up; the link closes it and opens it again on the next read, without spinning. A frame that can't
reach the host whole (no host, a hang-up, or a host that reads nothing for 2 seconds) is
reported as `TimedOut`: the rest of it is dropped, and the session starts over and sends nothing
until the app's magic bytes, so no frame is ever written onto the end of half a frame.

## Tests

`cargo test -p signer-pi` drives `PiUi` with a fake hand (buttons pressed on a timeline), a fake
clock and a fake screen. `tests/screens.rs` compares every screen with a PNG in
`tests/screens/`: look at those to see the signer. After changing a screen on purpose, run
`UPDATE_SCREENS=1 cargo test -p signer-pi --test screens` and check the diff. `tests/serial.rs`
and `tests/serve.rs` use a pseudo-terminal for the gadget. `tests/pi_setup.rs` checks `pi/`
against the code.

Only the board can test `hardware.rs`, the gadget script, `config.txt` and the systemd units.
