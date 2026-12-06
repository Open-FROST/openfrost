//! This module defines the [`Widget`] trait together with [`LayoutCx`] and [`EventCx`].

use ofw_font::layout_line;

use crate::access::{A11yAction, A11yBuilder, A11yEvent, A11yResult, A11yValue, NodeId};
use crate::event::{AppEffect, Event, Handled};
pub use crate::event_cx::EventCx;
pub(crate) use crate::event_cx::EventOutcome;
use crate::geometry::Size;
pub(crate) use crate::pointer_capture::PointerCapture;
use crate::render::{Fonts, PaintCx};
use crate::theme::{TextStyle, Theme};

/// `Widget` is the retained-mode building block for layout, painting, input and accessibility.
pub trait Widget {
    /// `id` returns this widget's stable [`NodeId`].
    fn id(&self) -> NodeId;

    /// `layout` measures and arranges this widget within `max` logical points.
    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size;

    /// `paint` draws this widget into `cx` in local logical coordinates.
    fn paint(&self, cx: &mut PaintCx);

    /// `event` handles one input event and reports whether routing should stop.
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled;

    /// `focusable` reports whether Tab focus traversal can land on this widget.
    fn focusable(&self) -> bool {
        false
    }

    /// `focus_stops` returns the ordered [`NodeId`] tab stops owned by this widget.
    ///
    /// A widget must return only identifiers that it publishes itself in [`Widget::build_a11y`].
    /// A widget that returns stops also publishes its own node under [`Widget::id`], and every
    /// stop sits inside that node. Menu openers, dispatch origins and modal reach all key off the
    /// widget's own node. The stops therefore take focus only while that node is published,
    /// neither disabled nor inaccessible, and, under a modal, inside the modal.
    fn focus_stops(&self) -> Vec<NodeId> {
        if self.focusable() {
            vec![self.id()]
        } else {
            Vec::new()
        }
    }

    /// `build_a11y` emits semantic nodes into `builder`, returning `None` for paint-only parts.
    ///
    /// A widget publishes a [`Role::SecureTextField`](crate::access::Role::SecureTextField) node
    /// under its own id or one of its focus stops. Every node below the field or owned by it
    /// follows the same rule. `App` can't tell which widget published a node under any other id.
    /// A secure or sealed node that no widget claims makes `App` treat the root widget as secure.
    /// While that node is published, every clipboard write drops and no widget without a node
    /// takes keys.
    fn build_a11y(&self, builder: &mut A11yBuilder) -> Option<NodeId>;

    /// `perform_a11y` runs an accessibility action through the same command path as user input.
    fn perform_a11y(
        &mut self,
        id: NodeId,
        action: A11yAction,
        value: Option<A11yValue>,
    ) -> A11yResult;

    /// `children` returns borrowed child widgets in tree order.
    fn children(&self) -> Vec<&dyn Widget>;

    /// `children_mut` returns mutable child widgets in tree order.
    fn children_mut(&mut self) -> Vec<&mut dyn Widget>;

    /// `take_effects` drains optional [`AppEffect`] values queued outside [`Widget::event`].
    fn take_effects(&mut self) -> Vec<AppEffect> {
        Vec::new()
    }

    /// `take_a11y_events` drains optional explicit [`A11yEvent`] values queued by the widget.
    fn take_a11y_events(&mut self) -> Vec<A11yEvent> {
        Vec::new()
    }

    /// `take_focus_request` drains an optional focus change queued outside [`Widget::event`].
    fn take_focus_request(&mut self) -> Option<Option<NodeId>> {
        None
    }
}

/// `LayoutCx` supplies the active theme, fonts and display scale during [`Widget::layout`].
pub struct LayoutCx<'a> {
    theme: &'a Theme,
    fonts: &'a Fonts,
    scale: f32,
}

impl<'a> LayoutCx<'a> {
    pub(crate) fn new(theme: &'a Theme, fonts: &'a Fonts, scale: f32) -> LayoutCx<'a> {
        LayoutCx {
            theme,
            fonts,
            scale,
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

    /// `scale` returns the display scale factor.
    pub fn scale(&self) -> f32 {
        self.scale
    }

    /// `line_height` returns the logical line height for `style`.
    pub fn line_height(&self, style: TextStyle) -> f32 {
        let px = self.theme.font_size(style);
        self.fonts.for_style(style).line_metrics(px).height()
    }

    /// `measure_line` measures one line of `text` in logical points.
    pub fn measure_line(&self, text: &str, style: TextStyle) -> Size {
        let px = self.theme.font_size(style);
        let font = self.fonts.for_style(style);
        let line = layout_line(font, text, px);
        Size::new(line.width, font.line_metrics(px).height())
    }
}
