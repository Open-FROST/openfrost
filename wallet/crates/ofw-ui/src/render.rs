//! This module holds the bundled font faces and [`PaintCx`] drawing helpers.

use ofw_font::{layout_line, Font, GlyphCache, REGULAR, SEMIBOLD};
use ofw_raster::{draw_mask, fill_rect, fill_rounded_rect, stroke_rect, Canvas, Color};

use crate::access::NodeId;
use crate::geometry::{Point, Rect};
use crate::theme::{FocusRingStyle, TextStyle, Theme};
use crate::widget::Widget;

/// `Fonts` holds the parsed Regular and SemiBold bundled font faces.
#[derive(Clone, Debug)]
pub struct Fonts {
    regular: Font<'static>,
    semibold: Font<'static>,
}

impl Fonts {
    /// `bundled` parses the bundled Regular and SemiBold IBM Plex Sans faces.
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

/// `PaintCx` translates logical point coordinates into device pixels on a [`Canvas`].
pub struct PaintCx<'a> {
    canvas: &'a mut Canvas,
    theme: &'a Theme,
    fonts: &'a Fonts,
    glyphs: &'a mut GlyphCache,
    scale: f32,
    origin: Point,
    focused: Option<NodeId>,
    focused_raw: Option<NodeId>,
    focus_ring: Option<(Rect, FocusRingStyle)>,
}

impl<'a> PaintCx<'a> {
    pub(crate) fn new(
        canvas: &'a mut Canvas,
        theme: &'a Theme,
        fonts: &'a Fonts,
        glyphs: &'a mut GlyphCache,
        scale: f32,
        focused: Option<NodeId>,
        focused_raw: Option<NodeId>,
    ) -> PaintCx<'a> {
        PaintCx {
            canvas,
            theme,
            fonts,
            glyphs,
            scale,
            origin: Point::ZERO,
            focused,
            focused_raw,
            focus_ring: None,
        }
    }

    /// `theme` returns the active [`Theme`].
    pub fn theme(&self) -> &Theme {
        self.theme
    }

    /// `fonts` returns the bundled font faces.
    pub fn fonts(&self) -> &Fonts {
        self.fonts
    }

    /// `scale` returns the active display scale factor.
    pub fn scale(&self) -> f32 {
        self.scale
    }

    /// `origin` returns the current widget origin in logical points.
    pub fn origin(&self) -> Point {
        self.origin
    }

    /// `is_focused` reports whether `id` holds keyboard focus.
    pub fn is_focused(&self, id: NodeId) -> bool {
        self.focused == Some(id) || self.focused_raw == Some(id)
    }

    /// `fill_rect` fills a rectangle in local logical coordinates.
    pub fn fill_rect(&mut self, rect: Rect, color: Color) {
        let device = rect.translate(self.origin).to_device(self.scale);
        fill_rect(self.canvas, device, color);
    }

    /// `fill_rounded_rect` fills a rounded rectangle in local logical coordinates.
    pub fn fill_rounded_rect(&mut self, rect: Rect, radius: f32, color: Color) {
        let device = rect.translate(self.origin).to_device(self.scale);
        fill_rounded_rect(self.canvas, device, radius * self.scale, color);
    }

    /// `stroke_rect` strokes a border inside `rect` in local logical coordinates.
    pub fn stroke_rect(&mut self, rect: Rect, width: f32, color: Color) {
        let device = rect.translate(self.origin).to_device(self.scale);
        stroke_rect(self.canvas, device, width * self.scale, color);
    }

    /// `draw_text` renders one line of `text` with its top-left at `at` in local points.
    pub fn draw_text(&mut self, text: &str, at: Point, style: TextStyle, color: Color) {
        let px = self.theme.font_size(style) * self.scale;
        if !px.is_finite() || px <= 0.0 {
            return;
        }
        let font = self.fonts.for_style(style);
        let line = layout_line(font, text, px);
        let start_x = (self.origin.x + at.x) * self.scale;
        let baseline = ((self.origin.y + at.y) * self.scale + font.line_metrics(px).ascent).round();
        for placed in line.glyphs {
            let drawn = self.glyphs.glyph(font, placed.id, px);
            let x = (start_x + placed.x).round() as i32 + drawn.left;
            let y = baseline as i32 + drawn.top;
            draw_mask(self.canvas, &drawn.mask, x, y, color);
        }
    }

    /// `push_clip` clips drawing to `rect` in local logical coordinates.
    pub fn push_clip(&mut self, rect: Rect) {
        let device = rect.translate(self.origin).to_device(self.scale);
        self.canvas.push_clip(device);
    }

    /// `pop_clip` restores the previous clip rectangle.
    pub fn pop_clip(&mut self) {
        self.canvas.pop_clip();
    }

    /// `with_origin` shifts the drawing origin by `offset` while running `f`.
    pub fn with_origin(&mut self, offset: Point, f: impl FnOnce(&mut PaintCx<'_>)) {
        let saved = self.origin;
        self.origin = self.origin.offset(offset.x, offset.y);
        f(self);
        self.origin = saved;
    }

    /// `paint_child` paints `child` at `rect` and records its focus ring bounds when focused.
    pub fn paint_child(&mut self, rect: Rect, child: &dyn Widget) {
        let window_rect = rect.translate(self.origin);
        self.with_origin(rect.origin(), |cx| child.paint(cx));
        if self.is_focused(child.id()) && self.focus_ring.is_none() {
            self.focus_ring = Some((window_rect, FocusRingStyle::Default));
        }
    }

    /// `record_focus_rect` overrides the focus indicator bounds and style for the focused control.
    pub fn record_focus_rect(&mut self, local_rect: Rect, style: FocusRingStyle) {
        self.focus_ring = Some((local_rect.translate(self.origin), style));
    }

    pub(crate) fn focus_ring(&self) -> Option<(Rect, FocusRingStyle)> {
        self.focus_ring
    }
}
