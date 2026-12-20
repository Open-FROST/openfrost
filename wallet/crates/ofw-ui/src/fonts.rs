//! This module holds the bundled Inter font faces used by layout and painting.

use ofw_font::{layout_line, Font, REGULAR, SEMIBOLD};

use crate::theme::TextStyle;
use crate::theme::Theme;

/// `Fonts` holds the parsed Regular and SemiBold bundled font faces.
#[derive(Clone, Debug)]
pub struct Fonts {
    regular: Font<'static>,
    semibold: Font<'static>,
}

impl Fonts {
    /// `bundled` parses the bundled Regular and SemiBold Inter faces.
    pub fn bundled() -> Fonts {
        let regular = Font::parse(REGULAR).expect("bundled regular font parses");
        let semibold = Font::parse(SEMIBOLD).expect("bundled semibold font parses");
        Fonts { regular, semibold }
    }

    /// `regular` returns the Regular font face.
    pub fn regular(&self) -> &Font<'static> {
        &self.regular
    }

    /// `semibold` returns the SemiBold font face.
    pub fn semibold(&self) -> &Font<'static> {
        &self.semibold
    }

    /// `for_style` selects the font face matching `style`.
    pub fn for_style(&self, style: TextStyle) -> &Font<'static> {
        if Theme::is_bold(style) {
            &self.semibold
        } else {
            &self.regular
        }
    }
}

/// Glyph advances in logical points, with a zero-width cell for each combining mark.
pub(crate) fn measure_cells(font: &Font, safe: &str, pt: f32) -> (Vec<(f32, f32)>, f32) {
    let line = layout_line(font, safe, pt);
    let mut cells = vec![(0.0_f32, 0.0_f32); line.glyphs.len()];
    let mut next_x = line.width.max(0.0);
    for (i, glyph) in line.glyphs.iter().enumerate().rev() {
        if font.advance(glyph.id) == 0.0 {
            cells[i] = (next_x, 0.0);
        } else {
            let x = glyph.x.max(0.0);
            cells[i] = (x, (next_x - x).max(0.0));
            next_x = x;
        }
    }
    (cells, line.width.max(0.0))
}
