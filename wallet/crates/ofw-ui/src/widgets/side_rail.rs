//! This module implements [`SideRail`], the keyboard-accessible navigation rail landmark.

mod input;
mod paint;

use std::cell::RefCell;
use std::collections::BTreeMap;

use crate::access::{
    A11yAction, A11yBuilder, A11yEvent, A11yNode, A11yResult, A11yValue, NodeId, Role, States,
};
use crate::event::{AppEffect, Event, Handled};
use crate::geometry::{non_neg, Size};
use crate::render::PaintCx;
use crate::theme::{TextStyle, Theme, DEFAULT_TARGET_SIZE};
use crate::widget::{EventCx, LayoutCx, Widget};

const DEFAULT_RAIL_NAME: &str = "Wallet sections";
pub(super) const FALLBACK_ITEM_LABEL: &str = "Section";
const SEPARATOR: &str = ", ";
const BADGED_LIMIT: usize = crate::access_escape::MAX_NAME_CHARS - SEPARATOR.len();
const BASE_RAIL_WIDTH: f32 = 184.0;
const MAX_SHARED_FRACTION: f32 = 0.5;
pub(super) const RAIL_PAD_X: f32 = 8.0;
pub(super) const RAIL_PAD_Y: f32 = 12.0;
pub(super) const ITEM_GAP: f32 = 4.0;
const ITEM_PAD_Y: f32 = 8.0;

pub(super) type SelectHandler = Box<dyn FnMut(&SideRail, usize, &mut EventCx)>;

/// `RailItem` describes one section entry inside a [`SideRail`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RailItem {
    /// This persistent identifier names the item's accessibility button node.
    pub id: NodeId,
    /// Paint and speech sanitize this source label separately.
    pub label: String,
    /// This flag controls whether the section accepts keyboard or pointer activation.
    pub enabled: bool,
}

impl RailItem {
    /// `new` builds an enabled rail item with the given label.
    pub fn new(label: impl Into<String>) -> RailItem {
        RailItem {
            id: NodeId::next(),
            label: label.into(),
            enabled: true,
        }
    }

    /// `with_id` assigns an explicit [`NodeId`] to this rail item.
    pub fn with_id(mut self, id: NodeId) -> RailItem {
        self.id = id;
        self
    }

    /// `enabled` sets whether this rail item accepts activation.
    pub fn enabled(mut self, enabled: bool) -> RailItem {
        self.enabled = enabled;
        self
    }
}

/// `SideRail` renders the dark navy section rail with single-stop Tab focus and `active_descendant`
/// tracking.
pub struct SideRail {
    max_width: f32,
    pub(super) id: NodeId,
    pub(super) name: crate::A11yText,
    pub(super) items: Vec<RailItem>,
    badges: BTreeMap<usize, crate::A11yText>,
    pub(super) current: usize,
    pub(super) active: usize,
    pub(super) size: Size,
    pub(super) item_height: f32,
    pub(super) scroll_y: f32,
    pub(super) last_theme: Theme,
    pub(super) a11y_items: RefCell<BTreeMap<NodeId, usize>>,
    pub(super) on_select: Option<SelectHandler>,
    pub(super) pending_effects: Vec<AppEffect>,
    pub(super) pending_a11y: Vec<A11yEvent>,
    pub(super) pending_focus: Option<Option<NodeId>>,
}

impl SideRail {
    /// `new` creates a navigation rail over `items`.
    pub fn new(items: Vec<RailItem>) -> SideRail {
        let first_enabled = items.iter().position(|item| item.enabled).unwrap_or(0);
        SideRail {
            id: NodeId::next(),
            max_width: f32::MAX,
            name: DEFAULT_RAIL_NAME.into(),
            items,
            badges: BTreeMap::new(),
            current: first_enabled,
            active: first_enabled,
            size: Size::ZERO,
            item_height: DEFAULT_TARGET_SIZE,
            scroll_y: 0.0,
            last_theme: Theme::light(),
            a11y_items: RefCell::new(BTreeMap::new()),
            on_select: None,
            pending_effects: Vec::new(),
            pending_a11y: Vec::new(),
            pending_focus: None,
        }
    }

    /// Cap the scaled rail width to leave room for the main content.
    pub fn max_width(mut self, points: f32) -> Self {
        self.max_width = non_neg(points);
        self
    }

    /// `with_id` assigns an explicit [`NodeId`] to this navigation rail.
    pub fn with_id(mut self, id: NodeId) -> SideRail {
        self.id = id;
        self
    }

    /// `with_name` sets the sanitized accessible landmark name.
    pub fn with_name(mut self, name: impl Into<String>) -> SideRail {
        self.name = crate::access_escape::a11y_label(&name.into(), DEFAULT_RAIL_NAME);
        self
    }

    /// Mark one item with an alert badge. Its button name includes the reason.
    /// A blank reason or an out-of-range index leaves the rail unchanged.
    pub fn with_badge(mut self, index: usize, reason: &str) -> Self {
        self.set_badge(index, Some(reason));
        self
    }

    /// Replace or remove a badge while keeping the rail's active item.
    pub fn set_badge(&mut self, index: usize, reason: Option<&str>) {
        self.badges.remove(&index);
        let Some((item, reason)) = self.items.get(index).zip(reason) else {
            return;
        };
        let label = crate::access_escape::a11y_label(&item.label, FALLBACK_ITEM_LABEL);
        let reserve = label.chars().count().min(BADGED_LIMIT / 2);
        let text = crate::access_escape::a11y_name("", reason, BADGED_LIMIT - reserve);
        if !text.trim().is_empty() {
            self.badges.insert(index, text);
        }
    }

    /// `current` sets the initially active destination index.
    pub fn current(mut self, index: usize) -> SideRail {
        self.set_current(index);
        self
    }

    /// `set_current` updates the active destination index when that item is enabled, falling back
    /// to the first enabled item when the current destination is disabled.
    pub fn set_current(&mut self, index: usize) {
        if self.items.is_empty() {
            self.current = 0;
            self.active = 0;
            return;
        }
        let clamped = index.min(self.items.len() - 1);
        if self.items[clamped].enabled {
            self.current = clamped;
            self.active = clamped;
        } else if !self.items[self.current].enabled {
            let first = self.items.iter().position(|item| item.enabled).unwrap_or(0);
            self.current = first;
            self.active = first;
        }
        self.ensure_active_visible();
    }

    /// `current_index` returns the index of the current destination.
    pub const fn current_index(&self) -> usize {
        self.current
    }

    /// `active_index` returns the index of the keyboard-highlighted item.
    pub const fn active_index(&self) -> usize {
        self.active
    }

    /// `on_select` registers the callback invoked when a user activates an enabled rail item.
    pub fn on_select(
        mut self,
        handler: impl FnMut(&SideRail, usize, &mut EventCx) + 'static,
    ) -> SideRail {
        self.on_select = Some(Box::new(handler));
        self
    }

    pub(super) fn has_enabled(&self) -> bool {
        self.items.iter().any(|item| item.enabled)
    }
}

impl Widget for SideRail {
    fn id(&self) -> NodeId {
        self.id
    }

    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        self.last_theme = *cx.theme();
        // Leave room for the page beside the rail as its labels grow.
        let available = non_neg(max.w);
        let limit = if cx.shares_width() {
            available * MAX_SHARED_FRACTION
        } else {
            available
        };
        let w = (BASE_RAIL_WIDTH * cx.theme().text_scale)
            .min(self.max_width)
            .min(limit);
        let max_h = non_neg(max.h);
        let keep_visible = self.size.h <= 0.0 || self.active_visible();
        self.item_height = (non_neg(cx.line_height(TextStyle::Strong)) + ITEM_PAD_Y * 2.0)
            .ceil()
            .max(DEFAULT_TARGET_SIZE);
        let h = if cx.is_dialog_content() {
            let count = self.items.len().max(1) as f32;
            let gaps = self.items.len().saturating_sub(1) as f32 * ITEM_GAP;
            (RAIL_PAD_Y * 2.0 + count * self.item_height + gaps).min(max_h)
        } else {
            max_h
        };
        self.finish_layout(Size::new(w, h), keep_visible);
        self.size
    }

    fn paint(&self, cx: &mut PaintCx) {
        self.paint_rail(cx);
    }

    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        self.handle_event(cx, ev)
    }

    fn focusable(&self) -> bool {
        self.has_enabled() && !self.size.is_empty()
    }

    fn build_a11y(&self, builder: &mut A11yBuilder) -> Option<NodeId> {
        self.a11y_items.borrow_mut().clear();
        let mut root = A11yNode::new(
            self.id,
            Role::Navigation,
            &self.name,
            builder.bounds(self.size),
        );
        if self.focusable() {
            root.states.insert(States::FOCUSABLE);
        }
        let mut active_live = None;
        let rail_id = builder.with_node(root, |b| active_live = self.build_items_a11y(b));
        if let Some(node) = builder.node_mut(rail_id) {
            node.relations.active_descendant = active_live;
        }
        Some(rail_id)
    }

    fn perform_a11y(
        &mut self,
        id: NodeId,
        action: A11yAction,
        _value: Option<A11yValue>,
    ) -> A11yResult {
        self.perform_rail_a11y(id, action)
    }

    fn published_ids(&self) -> Vec<NodeId> {
        self.items.iter().map(|item| item.id).collect()
    }

    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }

    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }

    fn take_effects(&mut self) -> Vec<AppEffect> {
        std::mem::take(&mut self.pending_effects)
    }

    fn take_a11y_events(&mut self) -> Vec<A11yEvent> {
        std::mem::take(&mut self.pending_a11y)
    }

    fn take_focus_request(&mut self) -> Option<Option<NodeId>> {
        self.pending_focus.take()
    }
}
