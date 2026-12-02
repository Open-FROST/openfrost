//! This module draws on a [`Frame`]. It draws the title bar, the body's lines, the footer that
//! names each button's action, and grids of choices.

use super::frame::{Frame, WIDTH};
use super::page::{Page, Tone};
use embedded_graphics::mono_font::iso_8859_1::{FONT_10X20, FONT_7X14, FONT_9X18_BOLD};
use embedded_graphics::mono_font::{MonoFont, MonoTextStyle};
use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{PrimitiveStyle, Rectangle, Triangle};
use embedded_graphics::text::{Alignment, Baseline, Text, TextStyleBuilder};

/// This is the space left of the text, in pixels.
pub const MARGIN: i32 = 5;
const TITLE_HEIGHT: u32 = 28;
/// This is the top of the body's first line, in pixels.
pub const BODY_TOP: i32 = 32;
/// This is the distance from one body line to the next, in pixels.
pub const LINE_PITCH: i32 = 22;
/// This is how many lines of the body are on screen at once.
pub const BODY_LINES: usize = 8;
const FOOTER_TOP: i32 = 212;
const FOOTER_HEIGHT: u32 = 28;
/// This is where the scroll marks go, right of the text.
const GUTTER_LEFT: i32 = 228;
const MARK_SIZE: i32 = 8;

/// This is the body's font, 10 by 20 pixels, from ISO 8859-1.
pub const BODY_FONT: &MonoFont = &FONT_10X20;
const TITLE_FONT: &MonoFont = &FONT_9X18_BOLD;
const FOOTER_FONT: &MonoFont = &FONT_7X14;

/// `rgb` makes a colour from `0xRRGGBB`, the form that the brand colours use.
const fn rgb(hex: u32) -> Rgb565 {
    let (r, g, b) = ((hex >> 16) as u8, (hex >> 8) as u8, hex as u8);
    Rgb565::new(r >> 3, g >> 2, b >> 3)
}

/// This is the screen's background colour.
pub const BACKGROUND: Rgb565 = rgb(0x000000);
const TITLE_BACKGROUND: Rgb565 = rgb(0x102F3B);
const TITLE_TEXT: Rgb565 = rgb(0x8DD4DA);
const FOOTER_BACKGROUND: Rgb565 = rgb(0x1B2328);
/// This is the colour of plain text.
pub const PLAIN: Rgb565 = rgb(0xFFFFFF);
/// This is the colour of what the user checks.
pub const STRONG: Rgb565 = rgb(0xFFD866);
const DIM: Rgb565 = rgb(0x9AA5AB);
/// This is the colour of a warning.
pub const WARN: Rgb565 = rgb(0xFF6B5E);
const GOOD: Rgb565 = rgb(0x5BD68A);
/// This is the colour of the highlight band behind a picked choice.
pub const HIGHLIGHT: Rgb565 = rgb(0x8DD4DA);
/// This is the colour of text on the highlight band.
pub const ON_HIGHLIGHT: Rgb565 = rgb(0x000000);

/// A `Footer` names each button's action, and shows how far a hold has got.
pub struct Footer<'a> {
    /// This is the text that names each button's action.
    pub hint: &'a str,
    /// This is the hold's progress from 0 to 1, while A is held to confirm.
    pub progress: Option<f32>,
}

/// `tone` gives the colour for drawing a line of `tone`.
pub fn tone(tone: Tone) -> Rgb565 {
    match tone {
        Tone::Plain => PLAIN,
        Tone::Strong => STRONG,
        Tone::Dim => DIM,
        Tone::Warn => WARN,
        Tone::Good => GOOD,
    }
}

/// `page` draws a page, scrolled down by `scroll` lines.
pub fn page(frame: &mut Frame, page: &Page, scroll: usize, footer: &Footer) {
    start(frame, &page.title);
    let shown = page.lines.iter().skip(scroll).take(BODY_LINES);
    for (row, line) in shown.enumerate() {
        text(frame, &line.text, body_line(row), self::tone(line.tone));
    }
    scroll_marks(frame, scroll > 0, scroll + BODY_LINES < page.lines.len());
    self::footer(frame, footer);
}

/// `start` clears the screen and draws its title.
pub fn start(frame: &mut Frame, title: &str) {
    let Ok(()) = frame.clear(BACKGROUND);
    fill(
        frame,
        Rectangle::new(Point::zero(), Size::new(WIDTH, TITLE_HEIGHT)),
        TITLE_BACKGROUND,
    );
    let style = MonoTextStyle::new(TITLE_FONT, TITLE_TEXT);
    let fits = (WIDTH as usize - 2 * MARGIN as usize) / TITLE_FONT.character_size.width as usize;
    let title: String = title.chars().take(fits).collect();
    let Ok(_) =
        Text::with_baseline(&title, Point::new(MARGIN, 5), style, Baseline::Top).draw(frame);
}

/// `body_line` returns the top left of the body's `row`th line.
pub fn body_line(row: usize) -> Point {
    Point::new(MARGIN, BODY_TOP + row as i32 * LINE_PITCH)
}

/// `text` draws one line of the body font, with its top left at `at`.
pub fn text(frame: &mut Frame, text: &str, at: Point, color: Rgb565) {
    let style = MonoTextStyle::new(BODY_FONT, color);
    let Ok(_) = Text::with_baseline(text, at, style, Baseline::Top).draw(frame);
}

/// `centred` draws one line of the body font, centred on `at`.
pub fn centred(frame: &mut Frame, text: &str, at: Point, color: Rgb565) {
    let style = MonoTextStyle::new(BODY_FONT, color);
    let centre = TextStyleBuilder::new()
        .alignment(Alignment::Center)
        .baseline(Baseline::Middle)
        .build();
    let Ok(_) = Text::with_text_style(text, at, style, centre).draw(frame);
}

/// `fill` paints `area` in `color`.
pub fn fill(frame: &mut Frame, area: Rectangle, color: Rgb565) {
    let Ok(()) = frame.fill_solid(&area, color);
}

/// `footer` draws the footer at the bottom of the screen, with a bar that fills while A is held.
pub fn footer(frame: &mut Frame, footer: &Footer) {
    let area = Rectangle::new(Point::new(0, FOOTER_TOP), Size::new(WIDTH, FOOTER_HEIGHT));
    fill(frame, area, FOOTER_BACKGROUND);
    if let Some(progress) = footer.progress {
        let done = (WIDTH as f32 * progress.clamp(0.0, 1.0)) as u32;
        fill(
            frame,
            Rectangle::new(area.top_left, Size::new(done, FOOTER_HEIGHT)),
            GOOD,
        );
    }
    let style = MonoTextStyle::new(FOOTER_FONT, PLAIN);
    let at = Point::new(MARGIN, FOOTER_TOP + FOOTER_HEIGHT as i32 / 2);
    let Ok(_) = Text::with_baseline(footer.hint, at, style, Baseline::Middle).draw(frame);
}

/// `scroll_marks` draws marks in the gutter that say whether more text lies above or below the
/// view.
fn scroll_marks(frame: &mut Frame, above: bool, below: bool) {
    let style = PrimitiveStyle::with_fill(STRONG);
    let (left, right, middle) = (
        GUTTER_LEFT,
        GUTTER_LEFT + MARK_SIZE,
        GUTTER_LEFT + MARK_SIZE / 2,
    );
    if above {
        let (top, bottom) = (BODY_TOP, BODY_TOP + MARK_SIZE);
        let up = Triangle::new(
            Point::new(left, bottom),
            Point::new(right, bottom),
            Point::new(middle, top),
        );
        let Ok(()) = up.into_styled(style).draw(frame);
    }
    if below {
        let bottom = BODY_TOP + BODY_LINES as i32 * LINE_PITCH - 4;
        let top = bottom - MARK_SIZE;
        let down = Triangle::new(
            Point::new(left, top),
            Point::new(right, top),
            Point::new(middle, bottom),
        );
        let Ok(()) = down.into_styled(style).draw(frame);
    }
}

/// A `Grid` is a grid of choices laid out from `top`, `columns` wide, starting at row
/// `first_row`. The choice at `cursor` is highlighted.
pub struct Grid<'a> {
    /// These are the choices' labels, in order.
    pub labels: &'a [String],
    /// This is how many choices go in a row.
    pub columns: usize,
    /// This is the place of the highlighted choice in `labels`.
    pub cursor: usize,
    /// This is the top of the grid, in pixels.
    pub top: i32,
    /// This is the size of one cell, in pixels.
    pub cell: Size,
    /// This is the first row shown, for a grid taller than the screen.
    pub first_row: usize,
    /// This is how many rows are shown.
    pub rows: usize,
}

/// `grid` draws `grid`, centred across the screen.
pub fn grid(frame: &mut Frame, grid: &Grid) {
    let width = grid.cell.width as i32 * grid.columns as i32;
    let left = (WIDTH as i32 - width) / 2;
    let skip = grid.first_row * grid.columns;
    let shown = grid
        .labels
        .iter()
        .enumerate()
        .skip(skip)
        .take(grid.rows * grid.columns);
    for (i, label) in shown {
        let (row, column) = ((i - skip) / grid.columns, i % grid.columns);
        let corner = Point::new(
            left + column as i32 * grid.cell.width as i32,
            grid.top + row as i32 * grid.cell.height as i32,
        );
        let cell = Rectangle::new(corner, grid.cell);
        let color = if i == grid.cursor {
            fill(frame, cell, HIGHLIGHT);
            ON_HIGHLIGHT
        } else {
            PLAIN
        };
        centred(frame, label, cell.center(), color);
    }
}
