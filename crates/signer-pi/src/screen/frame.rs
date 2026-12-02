//! A frame is a whole screen in memory. Screens are drawn here, then sent to the display in one
//! go. Only the band of rows from the first that changed since the last frame to the last that
//! changed is sent.

use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::Rectangle;
use std::convert::Infallible;
use std::ops::RangeInclusive;

/// This is the width of the bonnet's screen, which is 240 by 240 pixels.
pub const WIDTH: u32 = 240;
/// This is the height of the bonnet's screen.
pub const HEIGHT: u32 = 240;

/// A `Frame` holds every pixel of one screen.
#[derive(Clone, PartialEq, Eq)]
pub struct Frame {
    pixels: Vec<Rgb565>,
}

impl Default for Frame {
    fn default() -> Self {
        Frame {
            pixels: vec![Rgb565::BLACK; (WIDTH * HEIGHT) as usize],
        }
    }
}

impl Frame {
    /// `pixel` gives the colour at `x`, `y`.
    pub fn pixel(&self, x: u32, y: u32) -> Rgb565 {
        self.pixels[(y * WIDTH + x) as usize]
    }

    /// `rows` returns the pixels of rows `rows`, left to right and top to bottom.
    pub fn rows(&self, rows: RangeInclusive<u32>) -> &[Rgb565] {
        let start = (*rows.start() * WIDTH) as usize;
        let end = ((*rows.end() + 1) * WIDTH) as usize;
        &self.pixels[start..end]
    }

    /// `changed_rows` gives the first and last rows that differ from `before`, if any differ.
    pub fn changed_rows(&self, before: &Frame) -> Option<RangeInclusive<u32>> {
        let row_differs = |y: &u32| self.rows(*y..=*y) != before.rows(*y..=*y);
        let first = (0..HEIGHT).find(row_differs)?;
        let last = (0..HEIGHT).rev().find(row_differs)?;
        Some(first..=last)
    }
}

/// The debug form leaves out the pixels, because a failed test comparing frames would print every
/// pixel.
impl std::fmt::Debug for Frame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Frame({WIDTH}x{HEIGHT})")
    }
}

impl OriginDimensions for Frame {
    fn size(&self) -> Size {
        Size::new(WIDTH, HEIGHT)
    }
}

impl DrawTarget for Frame {
    type Color = Rgb565;
    type Error = Infallible;

    fn draw_iter<I>(&mut self, pixels: I) -> Result<(), Self::Error>
    where
        I: IntoIterator<Item = Pixel<Self::Color>>,
    {
        for Pixel(point, color) in pixels {
            if let (Ok(x @ 0..WIDTH), Ok(y @ 0..HEIGHT)) =
                (u32::try_from(point.x), u32::try_from(point.y))
            {
                self.pixels[(y * WIDTH + x) as usize] = color;
            }
        }
        Ok(())
    }

    fn fill_solid(&mut self, area: &Rectangle, color: Self::Color) -> Result<(), Self::Error> {
        let area = area.intersection(&self.bounding_box());
        let Some(bottom_right) = area.bottom_right() else {
            return Ok(());
        };
        for y in area.top_left.y..=bottom_right.y {
            let row = (y as u32 * WIDTH) as usize;
            let (left, right) = (area.top_left.x as usize, bottom_right.x as usize);
            self.pixels[row + left..=row + right].fill(color);
        }
        Ok(())
    }
}
