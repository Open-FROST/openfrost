//! This module says where things are on the Pi, the bonnet's pins and the signer's files. The
//! hardware module and the setup files in `pi/` both follow these, and a test checks that they
//! agree.

use crate::input::Button;

/// Adafruit's 1.3" Color TFT Bonnet (product 4506): which GPIO (BCM numbering) each button is
/// on, from Adafruit's pinout and its Python example for the bonnet. Each pulls its pin low
/// when pressed.
pub const BUTTON_PINS: [(Button, u32); 7] = [
    (Button::A, 5),
    (Button::B, 6),
    (Button::Up, 17),
    (Button::Down, 22),
    (Button::Left, 27),
    (Button::Right, 23),
    (Button::Press, 4),
];
/// The screen's data/command line. The screen itself is on SPI0, chip select CE0.
pub const DC_PIN: u32 = 25;
/// This is the screen's backlight pin, which `config.txt` switches on at boot.
pub const BACKLIGHT_PIN: u32 = 26;

/// This is where the signer keeps its state, under systemd's `StateDirectory=openfrost`.
pub const STATE_DIR: &str = "/var/lib/openfrost/signer";
/// The USB gadget's serial port, made by `openfrost-usb-gadget.service`.
pub const SERIAL_PORT: &str = "/dev/ttyGS0";
