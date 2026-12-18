//! This module implements [`Menu`] and re-exports [`MenuCommandOut`] and [`MenuLayer`].

mod a11y;
mod a11y_nodes;
mod actions;
mod layer;
mod layer_state;
mod nav;
mod paint;
mod paint_entry;

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

use ofw_font::display_safe;

use self::actions::{entry_at, first_selectable_at, is_selectable_at, spec_at};
pub use self::layer::MenuLayer;
use self::paint::PanelLayout;
use crate::access::{A11yAction, A11yBuilder, A11yEvent, A11yResult, A11yValue, NodeId};
use crate::event::{AppEffect, Event, Handled, MenuEntry, MenuSpec};
use crate::geometry::{Point, Size};
use crate::render::PaintCx;
use crate::theme::{Theme, MIN_TARGET_SIZE};
use crate::widget::{EventCx, LayoutCx, Widget};

const DEFAULT_MENU_NAME: &str = "Menu";
const MAX_NAME_CHARS: usize = 160;

type CommandHandler = Box<dyn FnMut(&Menu, MenuCommandOut, &mut EventCx)>;

/// `MenuCommandOut` pairs a chosen menu command identifier with its optional opener widget id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MenuCommandOut {
    /// This optional identifier names the widget that opened the menu.
    pub opener: Option<NodeId>,
    /// This identifier names the chosen command from [`MenuEntry`].
    pub command_id: u32,
}

/// `Menu` renders a keyboard-accessible drawn menu supporting items, check items, radio items,
/// separators and nested submenus.
pub struct Menu {
    id: NodeId,
    name: String,
    spec: MenuSpec,
    active_path: Vec<usize>,
    opener: Option<NodeId>,
    anchor: Point,
    hidden: Cell<bool>,
    modal_popup: Cell<bool>,
    size: Size,
    last_layout_max: Size,
    last_item_h: f32,
    item_height: f32,
    panels: Vec<PanelLayout>,
    scroll_ys: Vec<f32>,
    scroll_to_active: bool,
    last_command: Option<MenuCommandOut>,
    close_requested: bool,
    a11y_targets: RefCell<BTreeMap<NodeId, Vec<usize>>>,
    last_theme: Theme,
    on_command: Option<CommandHandler>,
    pending_effects: Vec<AppEffect>,
    pending_a11y: Vec<A11yEvent>,
    pending_focus: Option<Option<NodeId>>,
}

impl Menu {
    /// `new` constructs a drawn menu named `name` over `spec`.
    pub fn new(name: impl Into<String>, spec: MenuSpec) -> Menu {
        let active_path = first_selectable_at(&spec, 0).map_or_else(Vec::new, |i| vec![i]);
        Menu {
            id: NodeId::next(),
            name: sanitize_menu_name(&name.into()),
            spec,
            active_path,
            opener: None,
            anchor: Point::ZERO,
            hidden: Cell::new(false),
            modal_popup: Cell::new(false),
            size: Size::ZERO,
            last_layout_max: Size::ZERO,
            last_item_h: 0.0,
            item_height: MIN_TARGET_SIZE,
            panels: Vec::new(),
            scroll_ys: Vec::new(),
            scroll_to_active: true,
            last_command: None,
            close_requested: false,
            a11y_targets: RefCell::new(BTreeMap::new()),
            last_theme: Theme::light(),
            on_command: None,
            pending_effects: Vec::new(),
            pending_a11y: Vec::new(),
            pending_focus: None,
        }
    }

    /// `with_id` assigns an explicit [`NodeId`] to this menu container.
    pub fn with_id(mut self, id: NodeId) -> Menu {
        self.id = id;
        self
    }

    /// `with_opener` records the optional opening widget [`NodeId`] attached to emitted commands.
    pub fn with_opener(mut self, opener: Option<NodeId>) -> Menu {
        self.opener = opener;
        self
    }

    /// `set_spec` replaces the menu entries and resets active selection to the first enabled item.
    pub fn set_spec(&mut self, spec: MenuSpec) {
        self.active_path = first_selectable_at(&spec, 0).map_or_else(Vec::new, |i| vec![i]);
        self.spec = spec;
        self.scroll_ys.clear();
        self.scroll_to_active = true;
    }

    /// `on_command` registers the handler invoked when an enabled item activates.
    pub fn on_command(
        mut self,
        handler: impl FnMut(&Menu, MenuCommandOut, &mut EventCx) + 'static,
    ) -> Menu {
        self.on_command = Some(Box::new(handler));
        self
    }

    /// `has_open_submenu` reports whether at least one nested submenu is currently expanded.
    pub fn has_open_submenu(&self) -> bool {
        self.active_path.len() > 1
    }

    fn prepare_popup(&mut self, name: String, spec: MenuSpec) {
        self.modal_popup.set(true);
        self.name = sanitize_menu_name(&name);
        self.set_spec(spec);
        (self.last_command, self.close_requested) = (None, false);
        self.hidden.set(false);
    }

    /// `adopt_popup` gives the menu the opener and anchor its layer holds, so a menu that replaced
    /// an open popup routes commands to the same opener at the same place.
    fn adopt_popup(&mut self, opener: Option<NodeId>, anchor: Point) {
        self.opener = opener;
        self.anchor = Point::new(
            if anchor.x.is_finite() { anchor.x } else { 0.0 },
            if anchor.y.is_finite() { anchor.y } else { 0.0 },
        );
    }

    pub(super) fn enforce_popup(&self, open: bool) {
        self.modal_popup.set(true);
        self.hidden.set(!open);
    }

    fn set_hidden(&self, hidden: bool) {
        self.hidden.set(hidden);
    }

    fn set_modal_popup(&self, modal_popup: bool) {
        self.modal_popup.set(modal_popup);
    }

    fn set_pending_focus(&mut self, focus: Option<Option<NodeId>>) {
        self.pending_focus = focus;
    }

    fn take_command(&mut self) -> Option<MenuCommandOut> {
        self.last_command.take()
    }

    fn take_close_requested(&mut self) -> bool {
        std::mem::take(&mut self.close_requested)
    }

    fn focusable_menu(&self) -> bool {
        !self.hidden.get()
            && (self.modal_popup.get() || first_selectable_at(&self.spec, 0).is_some())
    }

    fn current_level(&self) -> Option<(&[MenuEntry], usize, usize)> {
        let (&cur, prefix) = self.active_path.split_last()?;
        let spec = spec_at(&self.spec, prefix)?;
        Some((&spec.items, cur, prefix.len()))
    }

    fn ensure_valid_active(&mut self) {
        let depth = self.active_path.len().saturating_sub(1);
        let valid =
            entry_at(&self.spec, &self.active_path).is_some_and(|e| is_selectable_at(e, depth));
        if !valid {
            self.active_path =
                first_selectable_at(&self.spec, 0).map_or_else(Vec::new, |i| vec![i]);
        }
    }
}

impl Widget for Menu {
    fn id(&self) -> NodeId {
        self.id
    }

    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        self.layout_menu(cx, max)
    }

    fn paint(&self, cx: &mut PaintCx) {
        if !self.hidden.get() {
            self.paint_menu(cx);
        }
    }

    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        if self.hidden.get() {
            return Handled::No;
        }
        self.handle_event(cx, ev)
    }

    fn focusable(&self) -> bool {
        self.focusable_menu()
    }

    fn build_a11y(&self, builder: &mut A11yBuilder) -> Option<NodeId> {
        if self.hidden.get() {
            return None;
        }
        self.build_menu_a11y(builder)
    }

    fn perform_a11y(
        &mut self,
        id: NodeId,
        action: A11yAction,
        _value: Option<A11yValue>,
    ) -> A11yResult {
        if self.hidden.get() {
            return A11yResult::Unsupported;
        }
        self.perform_menu_a11y(id, action)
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

fn sanitize_menu_name(raw: &str) -> String {
    let safe = display_safe(raw, MAX_NAME_CHARS);
    if safe.trim().is_empty() {
        DEFAULT_MENU_NAME.to_string()
    } else {
        safe
    }
}
