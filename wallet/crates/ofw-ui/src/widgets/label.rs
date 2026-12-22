//! This module implements [`Label`], a single-line static text widget.

mod page;
use crate::access_escape::paint_label;
use ofw_raster::Color;
pub use page::LabelPage;

use crate::access::{A11yAction, A11yBuilder, A11yNode, A11yResult, A11yValue, NodeId, Role};
use crate::event::{Event, Handled};
use crate::fonts::ellipsize;
use crate::geometry::{non_neg, Point, Rect, Size};
use crate::render::PaintCx;
use crate::theme::TextStyle;
use crate::widget::{EventCx, LayoutCx, Widget};

const MAX_PAINT_CHARS: usize = 4_096;
const MAX_A11Y_CHARS: usize = 65_536;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LabelColor {
    Primary,
    Muted,
    Error,
    Custom(Color),
}

/// `Label` displays one line of sanitized static text and publishes its full text to assistive
/// tools.
pub struct Label {
    id: NodeId,
    raw: String,
    style: TextStyle,
    color: LabelColor,
    decorative: bool,
    whole: bool,
    fits: bool,
    budget: usize,
    size: Size,
}

impl Label {
    /// `new` builds a label holding `text` with the default body style and primary ink colour.
    pub fn new(text: impl Into<String>) -> Label {
        Label {
            id: NodeId::next(),
            raw: text.into(),
            style: TextStyle::Body,
            color: LabelColor::Primary,
            decorative: false,
            whole: false,
            fits: false,
            budget: MAX_A11Y_CHARS,
            size: Size::ZERO,
        }
    }

    /// `with_id` assigns an explicit [`NodeId`] to this label.
    pub fn with_id(mut self, id: NodeId) -> Label {
        self.id = id;
        self
    }

    /// `style` selects the [`TextStyle`] used for measurement and painting.
    pub fn style(mut self, style: TextStyle) -> Label {
        self.style = style;
        self
    }

    /// `muted` sets the label to use the active theme's muted text colour.
    pub fn muted(mut self) -> Label {
        self.color = LabelColor::Muted;
        self
    }

    /// `color` sets an explicit colour override for this label.
    pub fn color(mut self, color: Color) -> Label {
        self.color = LabelColor::Custom(color);
        self
    }

    /// Limit speech to the name budget for a preview with a full label inspector.
    /// The caller must provide the inspector when using this shorter limit.
    pub fn preview(mut self) -> Self {
        self.budget = crate::access_escape::MAX_NAME_CHARS;
        self
    }

    /// Paint a short amount only if the complete line fits and is visible.
    pub fn whole(mut self) -> Self {
        self.whole = true;
        self
    }

    /// `decorative` marks this label as paint-only when true, omitting its accessibility node.
    pub fn decorative(mut self, decorative: bool) -> Label {
        self.decorative = decorative;
        self
    }

    /// `text` returns the raw text currently stored in this label.
    pub fn text(&self) -> &str {
        &self.raw
    }

    /// `set_text` replaces the text stored in this label.
    pub fn set_text(&mut self, text: impl Into<String>) {
        self.raw = text.into();
    }

    /// Switch an inline field hint between muted and error colours.
    pub fn set_hint_error(&mut self, error: bool) {
        self.color = if error {
            LabelColor::Error
        } else {
            LabelColor::Muted
        };
    }

    fn resolve_color(&self, cx: &PaintCx) -> Color {
        match self.color {
            LabelColor::Primary => cx.theme().ink,
            LabelColor::Muted => cx.theme().muted_text,
            LabelColor::Custom(color) => color,
            LabelColor::Error => cx.theme().bad,
        }
    }
}

impl Widget for Label {
    fn id(&self) -> NodeId {
        self.id
    }

    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        let safe = paint_label(&self.raw, MAX_PAINT_CHARS);
        let measured = cx.measure_line(&safe, self.style);
        let w = non_neg(measured.w).min(non_neg(max.w));
        let h = non_neg(measured.h).min(non_neg(max.h));
        self.fits = w >= measured.w
            && h >= measured.h
            && (!self.whole || self.raw.chars().count() <= MAX_PAINT_CHARS);
        self.size = Size::new(w, h);
        self.size
    }

    fn paint(&self, cx: &mut PaintCx) {
        if self.size.is_empty()
            || (self.whole
                && (!self.fits || !cx.shows_whole(Rect::from_origin_size(Point::ZERO, self.size))))
        {
            return;
        }
        let safe = paint_label(&self.raw, MAX_PAINT_CHARS);
        let pt = cx.theme().font_size(self.style);
        let font = cx.fonts().for_style(self.style);
        let shown = ellipsize(font, &safe, pt, self.size.w);
        if shown.is_empty() {
            return;
        }
        let color = self.resolve_color(cx);
        cx.push_clip(Rect::from_origin_size(Point::ZERO, self.size));
        cx.draw_text(&shown, Point::ZERO, self.style, color);
        cx.pop_clip();
    }

    fn event(&mut self, _cx: &mut EventCx, _ev: &Event) -> Handled {
        Handled::No
    }

    fn build_a11y(&self, builder: &mut A11yBuilder) -> Option<NodeId> {
        if self.decorative {
            return None;
        }
        let bounds = builder.bounds(self.size);
        let mut node = A11yNode::new(self.id, Role::Text, String::new(), bounds);
        node.value = Some(A11yValue::Text(crate::access_escape::a11y_name(
            "",
            &self.raw,
            self.budget,
        )));
        Some(builder.add_leaf(node))
    }

    fn perform_a11y(
        &mut self,
        _id: NodeId,
        _action: A11yAction,
        _value: Option<A11yValue>,
    ) -> A11yResult {
        A11yResult::Unsupported
    }

    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }

    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}
