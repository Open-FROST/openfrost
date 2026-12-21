//! This module holds the wallet colour palette, typography sizes, focus indicator metrics and
//! WCAG contrast calculations.

use ofw_raster::Color;

/// This colour is OpenFROST navy ink (`#102F3B`).
pub const INK_HEX: u32 = 0x102F3B;
/// This colour is the side rail background (`#102F3B`).
pub const RAIL_HEX: u32 = 0x102F3B;
/// This colour is the side rail label text (`#CFE4E7`).
pub const RAIL_TEXT_HEX: u32 = 0xCFE4E7;
/// This colour is OpenFROST glacier accent (`#8DD4DA`).
pub const ACCENT_HEX: u32 = 0x8DD4DA;
/// This colour is the primary white surface (`#FFFFFF`).
pub const SURFACE_HEX: u32 = 0xFFFFFF;
/// This colour is the alternating subtle surface (`#F6F8F9`).
pub const SURFACE_ALT_HEX: u32 = 0xF6F8F9;
/// This colour is the subtle hairline divider (`#DDE3E6`).
pub const LINE_HEX: u32 = 0xDDE3E6;
/// This colour is secondary body text (`#3C5560`).
pub const MUTED_TEXT_HEX: u32 = 0x3C5560;
/// This colour is accessible muted green (`#2F6B4F`).
pub const OK_HEX: u32 = 0x2F6B4F;
/// This colour is accessible waiting amber (`#8A5200`).
pub const WAIT_HEX: u32 = 0x8A5200;
/// This colour is accessible error red (`#9A3B2E`).
pub const BAD_HEX: u32 = 0x9A3B2E;

/// This radius rounds control corners in logical points.
pub const CORNER_RADIUS: f32 = 4.0;
/// This width draws the outer focus ring in logical points.
pub const FOCUS_RING_WIDTH: f32 = 2.0;
/// This width draws the separation gap inside the focus ring in logical points.
pub const FOCUS_SEPARATION_WIDTH: f32 = 1.0;
/// This is the smallest allowed interactive target dimension in logical points.
pub const MIN_TARGET_SIZE: f32 = 24.0;
/// This is the default interactive target dimension in logical points.
pub const DEFAULT_TARGET_SIZE: f32 = 32.0;
/// This contrast ratio is the WCAG AA minimum for normal text.
pub const MIN_TEXT_CONTRAST: f64 = 4.5;
/// This contrast ratio is the WCAG AA minimum for graphical parts and focus rings.
pub const MIN_UI_CONTRAST: f64 = 3.0;

const BODY_PT: f32 = 13.0;
const STRONG_PT: f32 = 13.0;
const SMALL_PT: f32 = 11.0;
const BIG_PT: f32 = 18.0;
const MONO_PT: f32 = 13.0;
const MIN_TEXT_SCALE: f32 = 0.5;
const MAX_TEXT_SCALE: f32 = 4.0;

const CHANNEL_MAX: f64 = 255.0;
const SRGB_THRESHOLD: f64 = 0.04045;
const SRGB_LINEAR_DIVISOR: f64 = 12.92;
const SRGB_OFFSET: f64 = 0.055;
const SRGB_SCALE: f64 = 1.055;
const SRGB_GAMMA: f64 = 2.4;
const LUMA_RED: f64 = 0.2126;
const LUMA_GREEN: f64 = 0.7152;
const LUMA_BLUE: f64 = 0.0722;
const CONTRAST_OFFSET: f64 = 0.05;

/// `TextStyle` selects a typography role and point size from [`Theme`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextStyle {
    /// This style draws standard body copy.
    #[default]
    Body,
    /// This style draws semibold body copy for emphasis.
    Strong,
    /// This style draws secondary compact caption text.
    Small,
    /// This style draws large heading text.
    Big,
    /// This style draws addresses, amounts and digests.
    Mono,
}

/// `FocusRingStyle` selects the outer and separation colours for a focus indicator.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FocusRingStyle {
    /// This style draws a navy outer ring with white separation on light surfaces.
    #[default]
    Default,
    /// This style draws a glacier outer ring with navy separation on the dark side rail.
    OnRail,
}

/// Wallet reading sizes run from 100% to 200% in ten percentage point steps.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TextSizeAction {
    /// Increase reading size by one step.
    Bigger,
    /// Decrease reading size by one step.
    Smaller,
    /// Use the default 100% size.
    ActualSize,
    /// Load the scale factor saved by the caller.
    Restore(f32),
}

/// `Theme` holds the wallet palette, text scale and motion preference.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    /// This colour draws primary ink text and focus borders.
    pub ink: Color,
    /// This colour fills the navigation rail background.
    pub rail: Color,
    /// This colour draws labels on the navigation rail.
    pub rail_text: Color,
    /// This colour marks selection fills, progress and rail focus.
    pub accent: Color,
    /// This colour fills the primary content background.
    pub surface: Color,
    /// This colour fills alternating rows and subtle chrome.
    pub surface_alt: Color,
    /// This colour draws hairline dividers.
    pub line: Color,
    /// This colour draws secondary text on light surfaces.
    pub muted_text: Color,
    /// This colour marks confirmed state with accessible contrast on white.
    pub ok: Color,
    /// This colour marks waiting state with accessible contrast on white.
    pub wait: Color,
    /// This colour marks error state with accessible contrast on white.
    pub bad: Color,
    /// This multiplier scales logical font sizes, starting at `1.0`.
    pub text_scale: f32,
    /// This flag removes animation and stepped transitions when true.
    pub reduced_motion: bool,
}

impl Theme {
    /// `light` returns the default light wallet theme.
    pub const fn light() -> Theme {
        Theme {
            ink: Color::hex(INK_HEX),
            rail: Color::hex(RAIL_HEX),
            rail_text: Color::hex(RAIL_TEXT_HEX),
            accent: Color::hex(ACCENT_HEX),
            surface: Color::hex(SURFACE_HEX),
            surface_alt: Color::hex(SURFACE_ALT_HEX),
            line: Color::hex(LINE_HEX),
            muted_text: Color::hex(MUTED_TEXT_HEX),
            ok: Color::hex(OK_HEX),
            wait: Color::hex(WAIT_HEX),
            bad: Color::hex(BAD_HEX),
            text_scale: 1.0,
            reduced_motion: false,
        }
    }

    /// `with_text_scale` returns a copy of the theme with `text_scale` clamped to a safe range.
    pub fn with_text_scale(mut self, scale: f32) -> Theme {
        self.text_scale = if scale.is_finite() && scale > 0.0 {
            scale.clamp(MIN_TEXT_SCALE, MAX_TEXT_SCALE)
        } else {
            1.0
        };
        self
    }

    /// Apply a wallet reading size command without changing the palette or motion preference.
    pub fn with_text_size_action(self, action: TextSizeAction) -> Theme {
        use TextSizeAction::*;
        const BASE: f32 = 10.0;
        const MAX: f32 = BASE * 2.0;
        let current = (self.with_text_scale(self.text_scale).text_scale * BASE).clamp(BASE, MAX);
        let steps = match action {
            Bigger => current.floor() + 1.0,
            Smaller => current.ceil() - 1.0,
            ActualSize => BASE,
            Restore(scale) => (self.with_text_scale(scale).text_scale * BASE).round(),
        };
        self.with_text_scale(steps.clamp(BASE, MAX) / BASE)
    }

    /// `with_reduced_motion` returns a copy of the theme with `reduced_motion` updated.
    pub const fn with_reduced_motion(mut self, reduced: bool) -> Theme {
        self.reduced_motion = reduced;
        self
    }

    /// `font_size` returns the scaled logical point size for `style`.
    pub fn font_size(&self, style: TextStyle) -> f32 {
        let base = match style {
            TextStyle::Body => BODY_PT,
            TextStyle::Strong => STRONG_PT,
            TextStyle::Small => SMALL_PT,
            TextStyle::Big => BIG_PT,
            TextStyle::Mono => MONO_PT,
        };
        let scale = if self.text_scale.is_finite() && self.text_scale > 0.0 {
            self.text_scale.clamp(MIN_TEXT_SCALE, MAX_TEXT_SCALE)
        } else {
            1.0
        };
        base * scale
    }

    /// `is_bold` reports whether `style` uses the semibold face.
    pub const fn is_bold(style: TextStyle) -> bool {
        matches!(style, TextStyle::Strong | TextStyle::Big)
    }

    /// `focus_colors` returns the outer ring colour and inner separation colour.
    pub const fn focus_colors(&self, style: FocusRingStyle) -> (Color, Color) {
        match style {
            FocusRingStyle::Default => (self.ink, self.surface),
            FocusRingStyle::OnRail => (self.accent, self.rail),
        }
    }
}

impl Default for Theme {
    fn default() -> Theme {
        Theme::light()
    }
}

fn linear_channel(channel: u8) -> f64 {
    let srgb = f64::from(channel) / CHANNEL_MAX;
    if srgb <= SRGB_THRESHOLD {
        srgb / SRGB_LINEAR_DIVISOR
    } else {
        ((srgb + SRGB_OFFSET) / SRGB_SCALE).powf(SRGB_GAMMA)
    }
}

/// `relative_luminance` computes WCAG 2.2 relative luminance from an opaque sRGB colour.
pub fn relative_luminance(color: Color) -> f64 {
    LUMA_RED * linear_channel(color.r)
        + LUMA_GREEN * linear_channel(color.g)
        + LUMA_BLUE * linear_channel(color.b)
}

/// `contrast_ratio` computes the WCAG 2.2 contrast ratio between two opaque sRGB colours.
pub fn contrast_ratio(a: Color, b: Color) -> f64 {
    let la = relative_luminance(a);
    let lb = relative_luminance(b);
    let (light, dark) = if la >= lb { (la, lb) } else { (lb, la) };
    (light + CONTRAST_OFFSET) / (dark + CONTRAST_OFFSET)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx(actual: f64, expected: f64, tol: f64) {
        assert!(
            (actual - expected).abs() <= tol,
            "expected {expected:.6} ± {tol}, got {actual:.6}"
        );
    }

    #[test]
    fn documented_luminance_and_contrast_ratios_match() {
        let theme = Theme::light();
        approx(relative_luminance(theme.surface), 1.000000, 1e-5);
        approx(relative_luminance(theme.ink), 0.024590, 1e-5);
        approx(relative_luminance(theme.accent), 0.578116, 1e-5);
        approx(relative_luminance(theme.ok), 0.116842, 1e-5);
        approx(relative_luminance(theme.wait), 0.114379, 1e-5);

        approx(contrast_ratio(theme.ink, theme.surface), 14.08, 0.02);
        approx(contrast_ratio(theme.ink, theme.accent), 8.42, 0.02);
        approx(contrast_ratio(theme.surface, theme.accent), 1.67, 0.02);
        approx(contrast_ratio(theme.ok, theme.surface), 6.29, 0.02);
        approx(contrast_ratio(theme.wait, theme.surface), 6.39, 0.02);
        approx(contrast_ratio(theme.ink, theme.ok), 2.24, 0.02);
        approx(contrast_ratio(theme.ink, theme.wait), 2.20, 0.02);
        approx(contrast_ratio(theme.accent, theme.ok), 3.76, 0.02);
        approx(contrast_ratio(theme.accent, theme.wait), 3.82, 0.02);
        approx(contrast_ratio(theme.ok, theme.wait), 1.01, 0.02);
        assert!(contrast_ratio(theme.rail_text, theme.rail) >= MIN_TEXT_CONTRAST);
        assert!(contrast_ratio(theme.muted_text, theme.surface) >= MIN_TEXT_CONTRAST);
        assert!(contrast_ratio(theme.muted_text, theme.surface_alt) >= MIN_TEXT_CONTRAST);
        assert!(contrast_ratio(theme.bad, theme.surface) >= MIN_TEXT_CONTRAST);
        assert!(contrast_ratio(theme.ink, theme.surface_alt) >= MIN_TEXT_CONTRAST);
    }
}
