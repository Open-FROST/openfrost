//! The bonnet on a Raspberry Pi: Adafruit's 1.3" Color TFT Bonnet (product 4506). The ST7789
//! screen is on SPI0 with chip select CE0; the buttons are on GPIO lines, read through the GPIO
//! character device. Pins from Adafruit's pinout and its Python example for this bonnet.
//!
//! The buttons pull their pins low when pressed. `config.txt` turns on the pull-ups at boot,
//! and the backlight (GPIO 26), so nothing here needs to.

use crate::input::{Button, Buttons, Pressed};
use crate::screen::frame::{Frame, HEIGHT, WIDTH};
use crate::screen::Display;
use linux_embedded_hal::gpio_cdev::{Chip, LineRequestFlags, MultiLineHandle};
use linux_embedded_hal::spidev::{SpiModeFlags, SpidevOptions};
use linux_embedded_hal::{CdevPin, Delay, SpidevDevice};
use mipidsi::interface::SpiInterface;
use mipidsi::models::ST7789;
use mipidsi::options::{ColorInversion, Orientation, Rotation};
use mipidsi::{Builder, NoResetPin};
use std::io;

const GPIO_CHIP: &str = "/dev/gpiochip0";
/// SPI0, chip select CE0.
const SPI_DEVICE: &str = "/dev/spidev0.0";
/// Adafruit's speed for this screen.
const SPI_HZ: u32 = 24_000_000;
/// The screen's data/command line.
const DC_PIN: u32 = 25;
/// spidev's largest transfer by default: pixels go in chunks this size.
const SPI_CHUNK: usize = 4096;
/// Which GPIO (BCM numbering) each button is on.
const BUTTON_PINS: [(Button, u32); 7] = [
    (Button::A, 5),
    (Button::B, 6),
    (Button::Up, 17),
    (Button::Down, 22),
    (Button::Left, 27),
    (Button::Right, 23),
    (Button::Press, 4),
];
/// How the signer is named as the user of its GPIO lines, in `gpioinfo`.
const CONSUMER: &str = "openfrost-signer";

type St7789 = mipidsi::Display<SpiInterface<'static, SpidevDevice, CdevPin>, ST7789, NoResetPin>;

/// The bonnet's 240x240 screen. Mounted on the Pi, it is upside down to the ST7789's own
/// orientation; the 240x240 panel sits at one end of the controller's 240x320 memory, which
/// the driver offsets for.
pub struct Screen {
    display: St7789,
    /// The frame on the screen now, so only rows that change are sent.
    shown: Option<Frame>,
}

impl Screen {
    pub fn open() -> io::Result<Self> {
        let mut spi = SpidevDevice::open(SPI_DEVICE).map_err(|e| about(SPI_DEVICE, e))?;
        let options = SpidevOptions::new()
            .bits_per_word(8)
            .max_speed_hz(SPI_HZ)
            .mode(SpiModeFlags::SPI_MODE_0)
            .build();
        spi.configure(&options).map_err(|e| about(SPI_DEVICE, e))?;
        let mut chip = Chip::new(GPIO_CHIP).map_err(|e| about(GPIO_CHIP, e))?;
        let dc = chip.get_line(DC_PIN).map_err(other)?;
        let dc = dc
            .request(LineRequestFlags::OUTPUT, 0, CONSUMER)
            .map_err(other)?;
        let dc = CdevPin::new(dc).map_err(other)?;
        // The interface borrows its buffer for as long as the screen lives: the whole run.
        let buffer = Box::leak(vec![0; SPI_CHUNK].into_boxed_slice());
        let display = Builder::new(ST7789, SpiInterface::new(spi, dc, buffer))
            .display_size(WIDTH as u16, HEIGHT as u16)
            .orientation(Orientation::new().rotate(Rotation::Deg180))
            .invert_colors(ColorInversion::Inverted)
            .init(&mut Delay)
            .map_err(|e| other(format!("the screen didn't start: {e:?}")))?;
        Ok(Screen {
            display,
            shown: None,
        })
    }
}

impl Display for Screen {
    fn show(&mut self, frame: &Frame) -> io::Result<()> {
        let rows = match &self.shown {
            Some(shown) => frame.changed_rows(shown),
            None => Some(0..=HEIGHT - 1),
        };
        let Some(rows) = rows else {
            return Ok(());
        };
        let (top, bottom) = (*rows.start() as u16, *rows.end() as u16);
        let pixels = frame.rows(rows).iter().copied();
        self.display
            .set_pixels(0, top, WIDTH as u16 - 1, bottom, pixels)
            .map_err(|e| other(format!("couldn't draw on the screen: {e:?}")))?;
        self.shown = Some(frame.clone());
        Ok(())
    }
}

/// The bonnet's two buttons and joystick.
pub struct Bonnet {
    lines: MultiLineHandle,
}

impl Bonnet {
    pub fn open() -> io::Result<Self> {
        let mut chip = Chip::new(GPIO_CHIP).map_err(|e| about(GPIO_CHIP, e))?;
        let pins: Vec<u32> = BUTTON_PINS.iter().map(|(_, pin)| *pin).collect();
        let lines = chip.get_lines(&pins).map_err(other)?;
        let lines = lines
            .request(LineRequestFlags::INPUT, &[0; BUTTON_PINS.len()], CONSUMER)
            .map_err(other)?;
        Ok(Bonnet { lines })
    }
}

impl Buttons for Bonnet {
    fn read(&mut self) -> io::Result<Pressed> {
        let levels = self.lines.get_values().map_err(other)?;
        let pressed = BUTTON_PINS.iter().zip(levels);
        Ok(
            pressed.fold(Pressed::NONE, |pressed, ((button, _), level)| {
                pressed.with(*button, level == 0)
            }),
        )
    }
}

fn other(e: impl ToString) -> io::Error {
    io::Error::other(e.to_string())
}

/// An error that says which device it came from.
fn about(device: &str, e: impl std::fmt::Display) -> io::Error {
    io::Error::other(format!("{device}: {e}"))
}
