//! This module holds the bundled Inter font faces used by layout and painting.

use ofw_font::{Font, REGULAR, SEMIBOLD};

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
