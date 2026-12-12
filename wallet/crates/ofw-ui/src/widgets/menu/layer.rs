//! This module implements [`MenuLayer`], a popup menu overlay host that handles outside clicks,
//! deepest-first `Escape`, `Tab` dismissal and opener-gated command delivery.

use super::{Menu, MenuCommandOut};
use crate::access::{A11yAction, A11yBuilder, A11yResult, A11yValue, NodeId};
use crate::app::App;
use crate::event::{AppEffect, Event, Handled, Key, MenuSpec, MouseButton};
use crate::flex_axis::event_point;
use crate::geometry::{non_neg, Point, Rect, Size};
use crate::render::PaintCx;
use crate::widget::{EventCx, LayoutCx, Widget};

/// `MenuLayer` hosts a drawn popup [`Menu`] above `background`, restoring focus to `opener` on
/// dismissal and routing commands through [`App::deliver_to_opener`].
pub struct MenuLayer {
    id: NodeId,
    background: Box<dyn Widget>,
    menu: Menu,
    open: bool,
    opener: Option<NodeId>,
    laid_out: bool,
    pending_cmd: Option<MenuCommandOut>,
    pending_focus: Option<Option<NodeId>>,
    size: Size,
}

impl MenuLayer {
    /// `new` creates a closed popup menu layer wrapping `background`.
    pub fn new(background: impl Widget + 'static) -> MenuLayer {
        let mut menu = Menu::new("Menu", MenuSpec::default());
        menu.set_hidden(true);
        MenuLayer {
            id: NodeId::next(),
            background: Box::new(background),
            menu,
            open: false,
            opener: None,
            laid_out: false,
            pending_cmd: None,
            pending_focus: None,
            size: Size::ZERO,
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
        self.menu.set_name(name);
        self.menu.set_spec(spec);
        self.menu.set_anchor(anchor);
        self.menu.set_opener(opener);
        self.menu.clear_pending();
        self.menu.set_hidden(false);
        self.opener = opener;
        self.open = true;
        self.pending_cmd = None;
        let target = self.menu.id();
        if self.laid_out {
            self.pending_focus = Some(Some(target));
        }
        target
    }

    /// `close` dismisses the popup menu and returns the remembered `opener`, if any.
    pub fn close(&mut self) -> Option<NodeId> {
        if !self.open {
            return None;
        }
        self.open = false;
        self.menu.set_hidden(true);
        let opener = self.opener.take();
        if self.laid_out {
            self.pending_focus = Some(opener);
        }
        opener
    }

    /// `is_open` reports whether the popup menu is currently displayed.
    pub const fn is_open(&self) -> bool {
        self.open
    }

    /// `take_command` drains the last menu command chosen from the popup, if any.
    pub fn take_command(&mut self) -> Option<MenuCommandOut> {
        self.sync_menu_close();
        self.pending_cmd.take()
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

    fn sync_menu_close(&mut self) {
        if let Some(cmd) = self.menu.take_command() {
            self.pending_cmd = Some(cmd);
        }
        if self.menu.take_close_requested() && self.open {
            self.open = false;
            self.menu.set_hidden(true);
            self.pending_focus = Some(self.opener.take());
        }
    }

    fn dismiss_in_event(&mut self, cx: &mut EventCx) {
        self.open = false;
        self.menu.set_hidden(true);
        let opener = self.opener.take();
        cx.request_focus(self, opener);
        cx.request_layout(self);
    }

    fn handle_open_pointer(&mut self, cx: &mut EventCx, ev: &Event, at: Point) -> Handled {
        let bounds = Rect::from_origin_size(Point::ZERO, self.size);
        if self.menu.contains_point(at) {
            let handled = cx.dispatch_child(bounds, &mut self.menu, ev);
            if let Some(cmd) = self.menu.take_command() {
                self.pending_cmd = Some(cmd);
            }
            if self.menu.take_close_requested() {
                self.dismiss_in_event(cx);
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
            self.dismiss_in_event(cx);
        }
        Handled::Yes
    }
}

impl Widget for MenuLayer {
    fn id(&self) -> NodeId {
        self.id
    }

    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        self.laid_out = true;
        self.sync_menu_close();
        let clamped = Size::new(non_neg(max.w), non_neg(max.h));
        let bg_sz = self.background.layout(cx, clamped);
        let menu_sz = self.menu.layout(cx, clamped);
        self.size = if clamped.h >= 8_192.0 {
            Size::new(
                bg_sz.w.max(menu_sz.w).min(clamped.w),
                bg_sz.h.max(menu_sz.h),
            )
        } else {
            clamped
        };
        self.size
    }

    fn paint(&self, cx: &mut PaintCx) {
        let bounds = Rect::from_origin_size(Point::ZERO, self.size);
        cx.paint_child(bounds, self.background.as_ref());
        if self.open {
            cx.paint_child(bounds, &self.menu);
        }
    }

    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        if !cx.runs_for(self) {
            return Handled::No;
        }
        self.sync_menu_close();
        if self.open {
            if let Some(at) = event_point(ev) {
                return self.handle_open_pointer(cx, ev, at);
            }
            if matches!(
                ev,
                Event::Key {
                    key: Key::Escape | Key::Tab,
                    down: true,
                    ..
                }
            ) {
                self.dismiss_in_event(cx);
                return Handled::Yes;
            }
            return Handled::No;
        }
        let bounds = Rect::from_origin_size(Point::ZERO, self.size);
        if event_point(ev).is_some() {
            return cx.dispatch_child(bounds, self.background.as_mut(), ev);
        }
        Handled::No
    }

    fn build_a11y(&self, builder: &mut A11yBuilder) -> Option<NodeId> {
        let _ = builder.build_child(self.background.as_ref());
        let _ = builder.build_child(&self.menu);
        None
    }

    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }

    fn children(&self) -> Vec<&dyn Widget> {
        vec![self.background.as_ref(), &self.menu]
    }

    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![self.background.as_mut(), &mut self.menu]
    }

    fn take_focus_request(&mut self) -> Option<Option<NodeId>> {
        self.sync_menu_close();
        self.pending_focus.take()
    }
}
