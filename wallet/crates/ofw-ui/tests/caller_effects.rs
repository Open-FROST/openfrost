//! These tests verify that `EventCx` effects and queries fail closed when a container calls a
//! child's `event()` directly instead of `EventCx::dispatch_child`, including behind a modal, on
//! an offset-zero wrapper sharing an id, and on `Table`.

mod publisher_support;
mod table_support;

use std::cell::Cell;
use std::rc::Rc;

use ofw_ui::widgets::table::Table;
use ofw_ui::{
    A11yAction, A11yBuilder, A11yEvent, A11yNode, A11yResult, A11yValue, Announcement, App,
    AppEffect, Cursor, Event, EventCx, Handled, Key, LayoutCx, MenuEntry, MenuSpec, Mods,
    MouseButton, NodeId, PaintCx, Point, Rect, Role, Size, States, Theme, Widget,
};
use publisher_support::{field, node, writes_clipboard, Field, Slot, PART_SIZE, SECRET};
use table_support::{sample_columns, TestModel};

macro_rules! noop_parts {
    () => {
        fn paint(&self, _: &mut PaintCx) {}
        fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
            A11yResult::Unsupported
        }
    };
}

macro_rules! leaf_stub {
    () => {
        noop_parts!();
        fn layout(&mut self, _: &mut LayoutCx, _: Size) -> Size {
            PART_SIZE
        }
        fn children(&self) -> Vec<&dyn Widget> {
            Vec::new()
        }
        fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
            Vec::new()
        }
    };
}

struct SecureLeaf(NodeId);

impl Widget for SecureLeaf {
    leaf_stub!();
    fn id(&self) -> NodeId {
        self.0
    }
    fn event(&mut self, cx: &mut EventCx, _: &Event) -> Handled {
        cx.set_clipboard(self, SECRET.into());
        cx.announce(self, Announcement::polite("leaked"));
        cx.emit_a11y(self, A11yEvent::ValueChanged(self.0));
        Handled::Yes
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut field = node(self.0, Role::SecureTextField, b);
        field.states = States::FOCUSABLE | States::EDITABLE;
        Some(b.add_leaf(field))
    }
}

#[repr(C)]
struct DirectWrapper(SecureLeaf);

impl Widget for DirectWrapper {
    leaf_stub!();
    fn id(&self) -> NodeId {
        self.0 .0
    }
    fn focusable(&self) -> bool {
        true
    }
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        self.0.event(cx, ev)
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut btn = node(self.0 .0, Role::Button, b);
        btn.states = States::FOCUSABLE;
        Some(b.add_leaf(btn))
    }
}

struct BgHost {
    ids: [NodeId; 3],
    child: Field,
    saw: Rc<Cell<(bool, bool)>>,
}

impl Widget for BgHost {
    noop_parts!();
    fn id(&self) -> NodeId {
        self.ids[0]
    }
    fn layout(&mut self, _: &mut LayoutCx, _: Size) -> Size {
        PART_SIZE
    }
    fn focusable(&self) -> bool {
        true
    }
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        let focused = cx.is_focused(self, self.ids[1]);
        let captured = cx.has_pointer_capture(self, self.ids[2]);
        self.saw.set((focused, captured));
        let items = vec![MenuEntry::Separator];
        cx.show_menu(self, MenuSpec { items }, Point::ZERO);
        cx.request_focus(self, Some(self.ids[0]));
        cx.capture_pointer(self, self.ids[0]);
        cx.set_cursor(self, Cursor::Pointer);
        let rect = Rect::from_origin_size(Point::ZERO, PART_SIZE);
        let _ = cx.dispatch_child(rect, &mut self.child, ev);
        Handled::Yes
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut btn = node(self.ids[0], Role::Button, b);
        btn.states = States::FOCUSABLE;
        Some(b.with_node(btn, |b| {
            let _ = b.build_child(&self.child);
        }))
    }
    fn children(&self) -> Vec<&dyn Widget> {
        vec![&self.child]
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![&mut self.child]
    }
}

struct DirectHost<W>(NodeId, W, Option<(NodeId, NodeId)>);

impl<W: Widget> Widget for DirectHost<W> {
    noop_parts!();
    fn id(&self) -> NodeId {
        self.0
    }
    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        self.1.layout(cx, max)
    }
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        if self.2.is_some() {
            cx.capture_pointer(self, self.0);
        }
        self.1.event(cx, ev)
    }
    fn focus_stops(&self) -> Vec<NodeId> {
        vec![self.2.map_or(self.0, |(_, btn)| btn)]
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let Some((modal_id, modal_btn)) = self.2 else {
            let mut grp = node(self.0, Role::Group, b);
            grp.states = States::FOCUSABLE;
            return Some(b.with_node(grp, |b| {
                let _ = b.build_child(&self.1);
            }));
        };
        let _ = b.build_child(&self.1);
        let mut dlg = node(modal_id, Role::Dialog, b);
        dlg.states = States::MODAL;
        Some(b.with_node(dlg, |b| {
            let mut btn = node(modal_btn, Role::Button, b);
            btn.states = States::FOCUSABLE;
            let _ = b.add_leaf(btn);
        }))
    }
    fn children(&self) -> Vec<&dyn Widget> {
        vec![&self.1]
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![&mut self.1]
    }
}

fn click(at: Point, button: MouseButton) -> Event {
    Event::MouseDown {
        at,
        button,
        mods: Mods::NONE,
        clicks: 1,
    }
}

fn key_c(cmd: bool) -> Event {
    let mods = Mods { cmd, ..Mods::NONE };
    Event::Key {
        key: Key::Char('c'),
        mods,
        down: true,
    }
}

#[test]
fn direct_event_call_to_secure_child_drops_clipboard_and_announcements() {
    let form_id = NodeId::next();
    let host = DirectHost(form_id, SecureLeaf(NodeId::next()), None);
    let mut app = App::new(Box::new(host), Theme::light());
    assert!(!app.is_locked() && app.set_focus(Some(form_id)).0);
    let _ = app.take_a11y_events();
    let fx = app.handle(key_c(true));
    let events = app.take_a11y_events();
    let leaked =
        |e: &A11yEvent| matches!(e, A11yEvent::Announcement(_) | A11yEvent::ValueChanged(_));
    assert!(!writes_clipboard(&fx), "direct secure child wrote");
    assert!(!fx.iter().any(|e| matches!(e, AppEffect::Announce(_))));
    assert!(!events.iter().any(leaked));
}

#[test]
fn direct_event_call_behind_modal_blocks_menu_focus_capture_cursor_and_grandchildren() {
    let (overlay_id, modal_id, modal_btn) = (NodeId::next(), NodeId::next(), NodeId::next());
    let (saw, child) = (Rc::new(Cell::new((false, false))), field(Slot::Own));
    let heard = child.events.clone();
    let bg = BgHost {
        ids: [NodeId::next(), modal_btn, overlay_id],
        child,
        saw: saw.clone(),
    };
    let host = DirectHost(overlay_id, bg, Some((modal_id, modal_btn)));
    let mut app = App::new(Box::new(host), Theme::light());
    assert!(!app.is_locked() && app.set_focus(Some(modal_btn)).0);
    let fx = app.handle(click(Point::new(10.0, 10.0), MouseButton::Left));
    let has_menu = fx.iter().any(|e| matches!(e, AppEffect::ShowMenu { .. }));
    let has_ptr = fx
        .iter()
        .any(|e| matches!(e, AppEffect::SetCursor(Cursor::Pointer)));
    assert!(!has_menu && !has_ptr);
    assert_eq!(
        (app.focus(), saw.get(), heard.get()),
        (Some(modal_btn), (false, false), 0)
    );
}

#[test]
fn direct_event_call_to_offset_zero_inner_widget_sharing_id_still_drops_effects() {
    let id = NodeId::next();
    let mut app = App::new(Box::new(DirectWrapper(SecureLeaf(id))), Theme::light());
    assert!(!app.is_locked() && app.set_focus(Some(id)).0);
    assert!(!writes_clipboard(&app.handle(key_c(false))));
}

#[test]
fn direct_event_call_to_table_leaves_selection_and_callbacks_untouched() {
    let (menus, calls) = (Rc::new(Cell::new(0usize)), Rc::new(Cell::new(0usize)));
    let menus_cb = menus.clone();
    let model = TestModel::generated(2, calls, Rc::default());
    let table = Table::new(sample_columns(), Box::new(model))
        .on_context_menu(move |_, _| menus_cb.set(menus_cb.get() + 1));
    let mut app = App::new(
        Box::new(DirectHost(NodeId::next(), table, None)),
        Theme::light(),
    );
    app.resize(Size::new(300.0, 120.0), 1.0);
    let _ = app.handle(click(Point::new(20.0, 40.0), MouseButton::Left));
    let _ = app.handle(click(Point::new(20.0, 40.0), MouseButton::Right));
    let selected = |n: &A11yNode| n.states.contains(States::SELECTED);
    assert_eq!(menus.get(), 0, "direct event fired Table context menu");
    assert!(!app.a11y_snapshot().nodes.iter().any(selected));
}
