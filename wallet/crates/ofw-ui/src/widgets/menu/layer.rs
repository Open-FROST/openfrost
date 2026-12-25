//! This module implements [`MenuLayer`], a popup menu overlay host that handles outside clicks,
//! deepest-first `Escape`, `Tab` dismissal and opener-gated command delivery.

mod widget;

use super::layer_state::LayerState;
use super::{Menu, MenuCommandOut};
use crate::access::{A11yAction, A11yBuilder, A11yResult, A11yValue, NodeId, NodeIdMap};
use crate::app::App;
use crate::event::{AppEffect, Event, Handled, MenuSpec, MouseButton};
use crate::flex_axis::event_point;
use crate::geometry::{non_neg, Point, Rect, Size};
use crate::render::PaintCx;
use crate::widget::{EventCx, LayoutCx, Widget};

const MIN_DIALOG_MENU_HEIGHT: f32 = 240.0;

/// `MenuLayer` hosts a modal popup [`Menu`] above `background`, restoring focus to the opening
/// focus stop on dismissal and routing commands through [`App::deliver_to_opener`].
pub struct MenuLayer {
    id: NodeId,
    background: Box<dyn Widget>,
    menu: Menu,
    st: LayerState,
}

impl MenuLayer {
    /// `new` creates a closed popup menu layer wrapping `background`.
    pub fn new(background: impl Widget + 'static) -> MenuLayer {
        let menu = Menu::new("Menu", MenuSpec::default());
        menu.set_hidden(true);
        menu.set_modal_popup(true);
        MenuLayer {
            id: NodeId::next(),
            background: Box::new(background),
            menu,
            st: LayerState::default(),
        }
    }

    /// `with_id` assigns an explicit [`NodeId`] to this menu layer.
    pub fn with_id(mut self, id: NodeId) -> MenuLayer {
        self.id = id;
        self
    }

    /// `menu_id` assigns an explicit [`NodeId`] to the hosted [`Menu`].
    pub fn menu_id(mut self, id: NodeId) -> MenuLayer {
        self.menu = self.menu.with_id(id);
        self
    }

    /// `open_at` opens the popup menu at `anchor` for `opener` and returns the menu's focus target.
    pub fn open_at(
        &mut self,
        name: impl Into<String>,
        spec: MenuSpec,
        anchor: Point,
        opener: Option<NodeId>,
    ) -> NodeId {
        self.open_inner(name.into(), spec, anchor, opener, opener, false)
    }

    /// `open_at_with_focus` opens the popup menu at `anchor` for command widget `opener` while
    /// restoring keyboard focus to `restore_focus` when dismissed.
    pub fn open_at_with_focus(
        &mut self,
        name: impl Into<String>,
        spec: MenuSpec,
        anchor: Point,
        opener: Option<NodeId>,
        restore_focus: Option<NodeId>,
    ) -> NodeId {
        self.open_inner(name.into(), spec, anchor, opener, restore_focus, true)
    }

    fn open_inner(
        &mut self,
        name: String,
        spec: MenuSpec,
        anchor: Point,
        opener: Option<NodeId>,
        restore_focus: Option<NodeId>,
        explicit_restore: bool,
    ) -> NodeId {
        self.menu.prepare_popup(name, spec);
        self.st
            .mark_open(opener, anchor, restore_focus, explicit_restore);
        self.menu.id()
    }

    /// `close` dismisses the popup menu and returns the remembered focus restoration target.
    pub fn close(&mut self) -> Option<NodeId> {
        if !self.st.open {
            return None;
        }
        let restore = self.close_state();
        self.st.closed_stop = Some(restore);
        restore
    }

    /// `is_open` reports whether the popup menu is currently displayed.
    pub const fn is_open(&self) -> bool {
        self.st.open
    }

    /// `take_command` drains the last menu command chosen from the popup, if any.
    pub fn take_command(&mut self) -> Option<MenuCommandOut> {
        self.sync_menu_close();
        self.st.pending_cmd.take()
    }

    /// `deliver_pending` routes `cmd` to its opener through [`App::deliver_to_opener`], failing
    /// closed with zero effects when `opener` is missing, disabled, sealed or behind a modal.
    pub fn deliver_pending(app: &mut App, cmd: MenuCommandOut) -> (Handled, Vec<AppEffect>) {
        match cmd.opener {
            Some(opener) => app.deliver_to_opener(opener, Event::MenuCommand(cmd.command_id)),
            None => (Handled::No, Vec::new()),
        }
    }

    /// `menu` returns a shared reference to the hosted [`Menu`].
    pub fn menu(&self) -> &Menu {
        &self.menu
    }

    /// `menu_mut` returns a mutable reference to the hosted [`Menu`].
    pub fn menu_mut(&mut self) -> &mut Menu {
        &mut self.menu
    }

    /// `background` returns a shared reference to the wrapped background widget.
    pub fn background(&self) -> &dyn Widget {
        self.background.as_ref()
    }

    /// `background_mut` returns a mutable reference to the wrapped background widget.
    pub fn background_mut(&mut self) -> &mut dyn Widget {
        self.background.as_mut()
    }

    /// A root dismissal must settle before any reopening during layout.
    pub(crate) fn sync_restore(&mut self, focus: Option<(NodeId, NodeId)>, ids: &NodeIdMap) {
        self.sync_menu_close();
        self.adopt_menu();
        self.st.sync_restore(focus, ids);
    }

    pub(crate) fn needs_initial_focus(&self) -> bool {
        self.st.needs_initial_focus
    }

    pub(crate) fn finish_turn(&mut self, consumed: bool) {
        self.st.closed_stop = None;
        if consumed {
            self.st.needs_initial_focus = false;
        }
    }

    pub(crate) fn overlay(
        &mut self,
    ) -> (
        NodeId,
        &mut crate::app_overlay::OverlayState,
        Option<crate::app_focus::RestoreTarget>,
    ) {
        let target = self.st.target();
        (self.menu.id(), &mut self.st.overlay, target)
    }

    fn close_state(&mut self) -> Option<NodeId> {
        self.menu.set_hidden(true);
        self.st.mark_closed()
    }

    /// `adopt_menu` reapplies the layer's open state to the hosted menu: the popup flags always,
    /// and while open the opener, the anchor and the focus a new menu takes.
    fn adopt_menu(&mut self) {
        self.menu.enforce_popup(self.st.open);
        if self.st.open {
            self.menu.adopt_popup(self.st.opener, self.st.anchor);
            self.st.track_menu(self.menu.id());
        }
    }

    fn sync_menu_close(&mut self) {
        if let Some(cmd) = self.menu.take_command() {
            self.st.pending_cmd = Some(cmd);
        }
        if self.menu.take_close_requested() && self.st.open {
            let restore = self.close_state();
            self.st.closed_stop = Some(restore);
        }
    }

    fn handle_open_pointer(&mut self, cx: &mut EventCx, ev: &Event, at: Point) -> Handled {
        let bounds = Rect::from_origin_size(Point::ZERO, self.st.size);
        if self.menu.contains_point(at) {
            let handled = cx.dispatch_child(bounds, &mut self.menu, ev);
            if let Some(cmd) = self.menu.take_command() {
                self.st.pending_cmd = Some(cmd);
            }
            if self.menu.take_close_requested() {
                self.st.closed_stop = Some(self.close_state());
                cx.request_layout(self);
            }
            return handled;
        }
        if matches!(
            ev,
            Event::MouseDown {
                button: MouseButton::Left | MouseButton::Right,
                ..
            }
        ) {
            self.st.closed_stop = Some(self.close_state());
            cx.request_layout(self);
        }
        Handled::Yes
    }
}
