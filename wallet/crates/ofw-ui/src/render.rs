//! This module holds the bundled font faces and [`PaintCx`] drawing helpers.

use ofw_font::{layout_line, Font, GlyphCache, REGULAR, SEMIBOLD};
use ofw_raster::{draw_mask, fill_rect, fill_rounded_rect, stroke_rect, Canvas, Color};

use crate::access::{NodeId, NodeIdMap};
use crate::access_builder::Kid;
use crate::access_record::Records;
use crate::geometry::{round_device, Point, Rect};
use crate::theme::{FocusRingStyle, TextStyle, Theme};
use crate::widget::Widget;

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

/// `PaintFocus` tells a paint which node holds focus and which widget its keys go to.
#[derive(Clone, Copy)]
pub(crate) struct PaintFocus<'a> {
    /// This id is the live id of the focused node.
    pub(crate) focused: Option<NodeId>,
    pub(crate) id_map: &'a NodeIdMap,
    /// These are the records of the published build.
    pub(crate) records: &'a Records,
}

/// `Painting` is a widget a paint is inside: its record in the published build, and its children
/// as `children()` lists them, so a child it paints is found by its slot.
struct Painting {
    record: Option<usize>,
    kids: Vec<Kid>,
}

impl Painting {
    fn of(record: Option<usize>, widget: &dyn Widget) -> Painting {
        let kids = widget.children().into_iter().map(Kid::of).collect();
        Painting { record, kids }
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
    focus: PaintFocus<'a>,
    /// This stack holds each widget painted through `paint_child`, the widget painted now last.
    painting: Vec<Painting>,
    focus_ring: Option<(Rect, FocusRingStyle)>,
}

impl<'a> PaintCx<'a> {
    pub(crate) fn new(
        canvas: &'a mut Canvas,
        theme: &'a Theme,
        fonts: &'a Fonts,
        glyphs: &'a mut GlyphCache,
        scale: f32,
        focus: PaintFocus<'a>,
    ) -> PaintCx<'a> {
        PaintCx {
            canvas,
            theme,
            fonts,
            glyphs,
            scale,
            origin: Point::ZERO,
            focus,
            painting: Vec::new(),
            focus_ring: None,
        }
    }

    /// `paint_root` paints `root`, the widget the published build placed first.
    pub(crate) fn paint_root(&mut self, root: &dyn Widget) {
        let record = (self.focus.records.raw(0) == Some(root.id())).then_some(0);
        self.painting.push(Painting::of(record, root));
        root.paint(self);
        let _ = self.painting.pop();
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

    /// `is_focused` reports whether `id` holds keyboard focus, as [`crate::EventCx::is_focused`]
    /// does. Any id of the focused node's key counts, because it resolves to the node's live id.
    /// The focused node's keys must go to the widget painted now, or to a widget below it, so a
    /// widget whose id names another widget's node never paints that node's focus.
    pub fn is_focused(&self, id: NodeId) -> bool {
        self.holds_focus(self.painting.last().and_then(|now| now.record), id)
    }

    /// `holds_focus` reports whether the focused node resolves from `id` and its keys go to the
    /// widget `record` names, or to a widget below it.
    fn holds_focus(&self, record: Option<usize>, id: NodeId) -> bool {
        let PaintFocus {
            focused,
            id_map,
            records,
        } = self.focus;
        let Some(focused) = focused.filter(|&f| f == id_map.resolve_live(id)) else {
            return false;
        };
        let owner = records.owner(focused);
        record
            .zip(owner)
            .is_some_and(|(record, owner)| records.holds(record, owner))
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
        if !width.is_finite() || width <= 0.0 || !self.scale.is_finite() || self.scale <= 0.0 {
            return;
        }
        let device = rect.translate(self.origin).to_device(self.scale);
        let px_width = (f64::from(width) * f64::from(self.scale))
            .round()
            .max(1.0)
            .min(f64::from(f32::MAX)) as f32;
        stroke_rect(self.canvas, device, px_width, color);
    }

    /// `draw_text` renders one line of `text` with its top-left at `at` in local points.
    pub fn draw_text(&mut self, text: &str, at: Point, style: TextStyle, color: Color) {
        let px = self.theme.font_size(style) * self.scale;
        if !self.origin.is_finite() || !at.is_finite() || !px.is_finite() || px <= 0.0 {
            return;
        }
        let font = self.fonts.for_style(style);
        let line = layout_line(font, text, px);
        let scale = f64::from(self.scale);
        let start_x = (f64::from(self.origin.x) + f64::from(at.x)) * scale;
        // Glyphs round like rectangle edges, so text and the clip or box around it agree.
        let baseline = round_device(
            (f64::from(self.origin.y) + f64::from(at.y)) * scale
                + f64::from(font.line_metrics(px).ascent),
        );
        for placed in line.glyphs {
            let drawn = self.glyphs.glyph(font, placed.id, px);
            let gx = round_device(start_x + f64::from(placed.x)) + f64::from(drawn.left);
            let gy = baseline + f64::from(drawn.top);
            if let (Some(x), Some(y)) = (to_i32_exact(gx), to_i32_exact(gy)) {
                draw_mask(self.canvas, &drawn.mask, x, y, color);
            }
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

    /// `paint_child` paints `child` at `rect`. It records `rect` as the focus ring only when the
    /// child's id names the focused node and the child's record is that node's owner. An ancestor
    /// whose id names a descendant's node therefore never takes the ring.
    pub fn paint_child(&mut self, rect: Rect, child: &dyn Widget) {
        let window_rect = rect.translate(self.origin);
        let record = self.child_record(child);
        self.painting.push(Painting::of(record, child));
        self.with_origin(rect.origin(), |cx| child.paint(cx));
        let _ = self.painting.pop();
        if self.owns_focus(record, child.id()) && self.focus_ring.is_none() {
            self.focus_ring = Some((window_rect, FocusRingStyle::Default));
        }
    }

    /// `child_record` names the record of `child`, one of the children of the widget painted now.
    /// It finds the child's slot by its address and its id, as the build placed it, and checks the
    /// raw id the record in that slot holds. A child the build has no record of gets `None`.
    fn child_record(&self, child: &dyn Widget) -> Option<usize> {
        let parent = self.painting.last()?;
        let slot = parent.kids.iter().position(|&kid| kid == Kid::of(child))?;
        let records = self.focus.records;
        let kid = records.at_slot(parent.record?, slot)?;
        (records.raw(kid) == Some(child.id())).then_some(kid)
    }

    /// `owns_focus` reports whether `id` resolves to the focused node and the widget `record`
    /// names owns that node.
    fn owns_focus(&self, record: Option<usize>, id: NodeId) -> bool {
        let PaintFocus {
            focused,
            id_map,
            records,
        } = self.focus;
        let focused = focused.filter(|&f| f == id_map.resolve_live(id));
        record.is_some() && focused.and_then(|f| records.owner(f)) == record
    }

    /// `record_focus_rect` overrides the focus indicator bounds and style for the focused control.
    pub fn record_focus_rect(&mut self, local_rect: Rect, style: FocusRingStyle) {
        self.focus_ring = Some((local_rect.translate(self.origin), style));
    }

    pub(crate) fn focus_ring(&self) -> Option<(Rect, FocusRingStyle)> {
        self.focus_ring
    }
}

fn to_i32_exact(value: f64) -> Option<i32> {
    if !value.is_finite() || value < f64::from(i32::MIN) || value > f64::from(i32::MAX) {
        return None;
    }
    Some(value as i32)
}
