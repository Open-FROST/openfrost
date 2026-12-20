//! This module implements [`TxDiagram`], the transaction flow diagram with automatic linear
//! reflow, vertical scrolling, exact integer satoshi accounting and one page model that paint,
//! pointer pagers and accessibility details share.

mod a11y;
mod a11y_details;
mod a11y_identifiers;
mod layout;
mod measure;
mod model;
mod pages;
mod paint;
mod paint_text;
mod side_box;
mod warning;

use std::cell::RefCell;
use std::collections::BTreeMap;

use self::a11y::{build_diagram_a11y, DiagramTarget, TargetMap};
use self::layout::{compute_layout, DiagramLayout};
pub use self::model::{
    compute_fee, TxFee, TxInput, TxModel, TxOutput, MAX_A11Y_DETAIL_NODES, MAX_VISUAL_FLOW_NODES,
};
use self::paint::paint_diagram;
use crate::access::{A11yAction, A11yBuilder, A11yResult, A11yValue, NodeId};
use crate::access_escape::a11y_label;
use crate::event::{Event, Handled, Key, Mods, MouseButton};
use crate::geometry::{Point, Rect, Size};
use crate::render::PaintCx;
use crate::widget::{EventCx, LayoutCx, Widget};

const DEFAULT_NAME: &str = "Transaction diagram";
const KEY_SCROLL_STEP: f32 = 36.0;

/// `TxDiagram` renders a three-column transaction flow diagram. It switches to a scrollable linear
/// stack when narrow, enlarged or when exact amounts do not fit.
pub struct TxDiagram {
    id: NodeId,
    name: String,
    model: TxModel,
    warning_keys: Vec<String>,
    force_linear: bool,
    layout: DiagramLayout,
    scroll_y: f32,
    visual_page: usize,
    a11y_targets: TargetMap,
}

impl TxDiagram {
    /// `new` creates a transaction diagram over `model`.
    pub fn new(model: TxModel) -> TxDiagram {
        TxDiagram {
            id: NodeId::next(),
            name: DEFAULT_NAME.to_string(),
            warning_keys: a11y_details::warning_keys(&model),
            model,
            force_linear: false,
            layout: DiagramLayout::default(),
            scroll_y: 0.0,
            visual_page: 0,
            a11y_targets: RefCell::new(BTreeMap::new()),
        }
    }

    /// `with_id` assigns an explicit [`NodeId`] to this diagram group.
    pub fn with_id(mut self, id: NodeId) -> TxDiagram {
        self.id = id;
        self
    }

    /// `with_name` sets the sanitized accessible name on the outer diagram group.
    pub fn with_name(mut self, name: impl Into<String>) -> TxDiagram {
        self.name = a11y_label(&name.into(), &self.name);
        self
    }

    /// `force_linear` forces vertical linear layout regardless of viewport width when true.
    pub fn force_linear(mut self, linear: bool) -> TxDiagram {
        self.force_linear = linear;
        self
    }

    /// `is_linear_layout` reports whether the most recent layout used vertical linear reflow.
    pub const fn is_linear_layout(&self) -> bool {
        self.layout.linear
    }

    /// `scroll_offset` returns the current vertical scroll offset in logical points.
    pub const fn scroll_offset(&self) -> f32 {
        self.scroll_y
    }

    /// `set_model` replaces the displayed [`TxModel`] and resets scroll and pagination. It drops
    /// the layout cut for the old model, so nothing paints or publishes that model's pages before
    /// the next layout.
    pub fn set_model(&mut self, model: TxModel) {
        if self.model.warnings != model.warnings {
            self.warning_keys = a11y_details::warning_keys(&model);
        }
        self.model = model;
        self.scroll_y = 0.0;
        self.visual_page = 0;
        self.layout = DiagramLayout::default();
    }

    /// `visual_page` returns the zero-based page index that paint, the pagers and the
    /// accessibility details share.
    pub const fn visual_page(&self) -> usize {
        self.visual_page
    }

    /// `fee` computes the exact integer [`TxFee`] for the current transaction model.
    pub fn fee(&self) -> TxFee {
        compute_fee(&self.model.inputs, &self.model.outputs)
    }

    fn apply_scroll(&mut self, next: f32) -> bool {
        let clamped = next.clamp(0.0, self.layout.max_scroll());
        if clamped.to_bits() == self.scroll_y.to_bits() {
            return false;
        }
        self.scroll_y = clamped;
        true
    }

    fn scroll_section_into_view(&mut self, top: f32, bottom: f32) {
        let h = self.layout.size.h;
        if bottom - top > h {
            if top > self.scroll_y || bottom < self.scroll_y + h {
                let _ = self.apply_scroll(top);
            }
        } else if top < self.scroll_y {
            let _ = self.apply_scroll(top);
        } else if bottom > self.scroll_y + h {
            let _ = self.apply_scroll(bottom - h);
        }
    }

    /// `turn_page` moves `delta` pages, counted again from the other end past either end, and
    /// scrolls to the top. It reports false when the transaction fits on one page.
    fn turn_page(&mut self, delta: isize) -> bool {
        let pages = self.layout.spec.pages;
        if pages <= 1 {
            return false;
        }
        self.visual_page = (self.visual_page as isize + delta).rem_euclid(pages as isize) as usize;
        self.scroll_y = 0.0;
        true
    }

    fn step_visual_page(&mut self, delta: isize, cx: &mut EventCx) -> Handled {
        if !self.turn_page(delta) {
            return Handled::No;
        }
        cx.request_layout(self);
        Handled::Yes
    }

    fn handle_key(&mut self, cx: &mut EventCx, key: Key, mods: Mods) -> Handled {
        if !cx.is_focused(self, self.id) || mods.any() {
            return Handled::No;
        }
        match key {
            Key::Right | Key::Enter | Key::Space => return self.step_visual_page(1, cx),
            Key::Left => return self.step_visual_page(-1, cx),
            _ => {}
        }
        if self.layout.max_scroll() <= 0.0 {
            return Handled::No;
        }
        let page = (self.layout.size.h - 24.0).max(KEY_SCROLL_STEP);
        let target = match key {
            Key::Up => self.scroll_y - KEY_SCROLL_STEP,
            Key::Down => self.scroll_y + KEY_SCROLL_STEP,
            Key::PageUp => self.scroll_y - page,
            Key::PageDown => self.scroll_y + page,
            Key::Home => 0.0,
            Key::End => self.layout.max_scroll(),
            _ => return Handled::No,
        };
        if self.apply_scroll(target) {
            cx.request_layout(self);
        }
        Handled::Yes
    }

    /// `handle_mouse_down` turns the page on a press on a pager the diagram's bounds show.
    fn handle_mouse_down(&mut self, cx: &mut EventCx, at: Point) -> Handled {
        let shown = Rect::from_origin_size(Point::ZERO, self.layout.size).contains(at);
        let hit_pager = shown && self.layout.pager_rects().any(|r| r.contains(at));
        if hit_pager && self.layout.spec.pages > 1 {
            cx.request_focus(self, Some(self.id));
            return self.step_visual_page(1, cx);
        }
        Handled::No
    }
}

impl Widget for TxDiagram {
    fn id(&self) -> NodeId {
        self.id
    }

    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        self.layout = compute_layout(
            &self.model,
            cx,
            max,
            self.force_linear,
            self.scroll_y,
            self.visual_page,
        );
        // An empty layout has no pages, so the page and scroll wait for the space to return.
        if !self.layout.size.is_empty() {
            self.scroll_y = self.layout.scroll_y;
            self.visual_page = self.layout.spec.page;
        }
        self.layout.size
    }

    fn paint(&self, cx: &mut PaintCx) {
        paint_diagram(cx, self.id, &self.model, &self.layout);
    }

    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        if !cx.runs_for(self) {
            return Handled::No;
        }
        match *ev {
            Event::MouseDown {
                at,
                button: MouseButton::Left,
                ..
            } => self.handle_mouse_down(cx, at),
            Event::Scroll { at, dy, .. } if dy.is_finite() => {
                let bounds = Rect::from_origin_size(Point::ZERO, self.layout.size);
                if bounds.contains(at) && self.apply_scroll(self.scroll_y + dy) {
                    cx.request_layout(self);
                    return Handled::Yes;
                }
                Handled::No
            }
            Event::Key {
                key,
                mods,
                down: true,
            } => self.handle_key(cx, key, mods),
            _ => Handled::No,
        }
    }

    fn focusable(&self) -> bool {
        !self.layout.size.is_empty()
    }

    fn build_a11y(&self, builder: &mut A11yBuilder) -> Option<NodeId> {
        build_diagram_a11y(
            self.id,
            &self.name,
            &self.model,
            &self.warning_keys,
            &self.layout,
            &self.a11y_targets,
            builder,
        )
    }

    fn perform_a11y(&mut self, id: NodeId, action: A11yAction, _: Option<A11yValue>) -> A11yResult {
        if id == self.id {
            return match action {
                A11yAction::Focus if self.focusable() => A11yResult::Handled,
                _ => A11yResult::Unsupported,
            };
        }
        let Some(target) = self.a11y_targets.borrow().get(&id).copied() else {
            return A11yResult::Unsupported;
        };
        match (target, action) {
            (DiagramTarget::ScrollSection(top, bot), A11yAction::ScrollTo) => {
                self.scroll_section_into_view(top, bot);
                A11yResult::Handled
            }
            (DiagramTarget::NextPage, A11yAction::Press) if self.layout.spec.pages > 1 => {
                let _ = self.turn_page(1);
                A11yResult::Handled
            }
            _ => A11yResult::Unsupported,
        }
    }

    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }

    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}
