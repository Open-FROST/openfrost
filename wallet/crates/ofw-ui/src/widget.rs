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
pub trait Widget: std::any::Any {
    /// `id` returns this widget's stable [`NodeId`]. Each widget in the tree needs an id that no
    /// other widget's id resolves to, so the toolkit can tell them apart. Two widgets whose ids
    /// are on one key break that and lock the window, as [`crate::App::is_locked`] describes. The
    /// id names the widget, not its nodes. The toolkit learns which nodes a widget owns from what
    /// the widget publishes, so an id that names a node another widget published takes nothing
    /// of that node.
    fn id(&self) -> NodeId;

    /// `layout` measures and arranges this widget within `max` logical points.
    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size;

    /// `paint` draws this widget into `cx` in local logical coordinates. A container paints each
    /// child it lists in [`Widget::children`] through [`PaintCx::paint_child`]. The focus ring and
    /// [`PaintCx::is_focused`] follow the build's records only along that path. A child painted
    /// directly paints as its container, so the children it paints in turn find no record and
    /// paint as if they held no focus.
    fn paint(&self, cx: &mut PaintCx);

    /// `event` handles one input event and reports whether routing should stop.
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled;

    /// The root can remember the last live focus for landmark navigation.
    /// Called after a change to the published focus. Keep the tree unchanged.
    fn root_focus_changed(&mut self, _focused: Option<NodeId>) {}

    /// `focusable` reports whether Tab focus traversal can land on this widget.
    fn focusable(&self) -> bool {
        false
    }

    /// `focus_stops` returns the ordered [`NodeId`] tab stops owned by this widget. Keys for a
    /// focused stop go to the widget that declares it.
    ///
    /// A widget returns only identifiers that it, or a widget below it, publishes in
    /// [`Widget::build_a11y`]. A stop on a node any other widget published locks the window, as
    /// [`crate::App::is_locked`] describes. A stop on a node no widget published takes no focus.
    /// The stops take focus only while the widget takes keys: its first published node, the first
    /// of its nodes the seal left, is enabled and accessible, and, under a modal, the widget sits
    /// inside the modal.
    /// When two widgets declare one stop, the one higher in the tree takes its keys.
    fn focus_stops(&self) -> Vec<NodeId> {
        if self.focusable() {
            vec![self.id()]
        } else {
            Vec::new()
        }
    }

    /// `published_ids` lists the node ids this widget publishes besides its own id and focus
    /// stops, such as the items of a composite. It also lists every id of a kept child that
    /// [`Widget::children`] leaves out while hidden, because that child publishes them once it
    /// shows: the child's id, its focus stops and published ids, and those of its own children.
    /// `App` reserves them before each build, so the map never hands one of those numbers to
    /// another node.
    fn published_ids(&self) -> Vec<NodeId> {
        Vec::new()
    }

    /// `build_a11y` emits this widget's own semantic nodes into `builder`, returning `None` for
    /// paint-only parts.
    ///
    /// The toolkit calls it once per build, in the widget's own scope, so the builder records the
    /// widget as the publisher of each node it adds. A container places a child where it wants
    /// the child's nodes through [`A11yBuilder::build_child`]. The toolkit places every child the
    /// container leaves out after this call returns. A container never calls a child's
    /// `build_a11y` itself: the toolkit then builds that child twice, and the duplicate ids lock
    /// the window.
    ///
    /// A widget that publishes a
    /// [`Role::SecureTextField`](crate::access::Role::SecureTextField) node, or a node the seal
    /// removes, is secure for that publish, whatever id it gives the node. A widget that declares
    /// such a node as a focus stop is secure too, because the keys for the stop go to it. So is a
    /// widget placed under such a node. No
    /// `node_mut` call turns a node added as a secure field plain, or drops an `owns` entry a node
    /// had before. Each node needs its own id. A build that gives one id to two nodes locks the
    /// window until a build doesn't, as [`crate::App::is_locked`] describes. A container may catch
    /// a child's panic only around [`A11yBuilder::build_child`], which puts back the builder's
    /// state on unwind.
    fn build_a11y(&self, builder: &mut A11yBuilder) -> Option<NodeId>;

    /// `perform_a11y` runs an accessibility action through the same command path as user input.
    /// The toolkit calls it on the widget that published the node `id` names, and on no other.
    fn perform_a11y(
        &mut self,
        id: NodeId,
        action: A11yAction,
        value: Option<A11yValue>,
    ) -> A11yResult;

    /// `children` returns borrowed child widgets in tree order. The toolkit builds the nodes of
    /// every widget listed here, so a widget hides a child by leaving it out. `build_child`,
    /// `dispatch_child` and `paint_child` find a child by its slot in this list, so a hidden child
    /// handed to them gets nothing.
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

/// `subtree_ids` adds every id the tree under `widget` answers to `out`: each widget's id, focus
/// stops and published ids.
pub(crate) fn subtree_ids(widget: &dyn Widget, out: &mut Vec<NodeId>) {
    out.push(widget.id());
    out.extend(widget.focus_stops());
    out.extend(widget.published_ids());
    for child in widget.children() {
        subtree_ids(child, out);
    }
}

/// `LayoutCx` supplies the active theme, fonts and display scale during [`Widget::layout`].
pub struct LayoutCx<'a> {
    theme: &'a Theme,
    fonts: &'a Fonts,
    scale: f32,
    dialog_content: bool,
    shares_width: bool,
}

impl<'a> LayoutCx<'a> {
    pub(crate) fn new(theme: &'a Theme, fonts: &'a Fonts, scale: f32) -> LayoutCx<'a> {
        LayoutCx {
            theme,
            fonts,
            scale,
            dialog_content: false,
            shares_width: false,
        }
    }

    /// A sheet measures the natural height of its scrollable content. A separate context keeps
    /// that request inside the sheet, even if a child unwinds.
    pub(crate) fn for_dialog_content(&self) -> Self {
        Self {
            dialog_content: true,
            ..*self
        }
    }

    pub(crate) fn is_dialog_content(&self) -> bool {
        self.dialog_content
    }

    pub(crate) fn for_fixed_child(&self, shares_width: bool) -> Self {
        Self {
            shares_width,
            ..*self
        }
    }

    pub(crate) fn shares_width(&self) -> bool {
        self.shares_width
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
