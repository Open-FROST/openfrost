//! These tests verify `ofw-mac`'s second clipboard guard across focus moves and nested context
//! menu run loops.

use ofw_mac::effects::{
    is_secure_focus, route_context_menu_command, run_effect_batch, track_right_down, EffectBatch,
    EffectHost,
};
use ofw_mac::menu::{menu_action_event, MacMenuItem, MenuAction};
use ofw_ui::{
    A11yAction, A11yBuilder, A11yNode, A11yResult, A11yValue, App, AppEffect, Column, Cursor,
    Event, EventCx, Handled, Key, LayoutCx, MenuEntry, MenuSpec, Mods, NodeId, PaintCx, Point,
    Role, Size, States, Theme, Widget,
};

struct GuardHost {
    app: App,
    right_down: Option<Point>,
    opener: Option<NodeId>,
    clipboard: Option<String>,
    pick_first: bool,
}

impl GuardHost {
    fn new(app: App, pick_first: bool) -> GuardHost {
        GuardHost {
            app,
            right_down: None,
            opener: None,
            clipboard: None,
            pick_first,
        }
    }

    fn send(&mut self, ev: Event) {
        track_right_down(&mut self.right_down, &ev);
        let before = self.app.a11y_snapshot();
        let effects = self.app.handle(ev);
        let after = self.app.a11y_snapshot();
        run_effect_batch(self, EffectBatch::from_snapshots(&before, &after, effects));
    }
}

impl EffectHost for GuardHost {
    fn is_secure_focus(&self) -> bool {
        is_secure_focus(&self.app.a11y_snapshot())
    }
    fn set_cursor(&mut self, _cursor: Cursor) {}
    fn write_clipboard(&mut self, text: &str) {
        self.clipboard = Some(text.to_string());
    }
    fn popup_context_menu(&mut self, items: &[MacMenuItem], _at: Point) -> bool {
        if std::mem::take(&mut self.pick_first) {
            if let Some(MacMenuItem::Action { action, .. }) = items.first() {
                match *action {
                    MenuAction::Context(id) => route_context_menu_command(self, id),
                    other => {
                        if let Some(ev) = menu_action_event(other, None) {
                            self.send(ev);
                        }
                    }
                }
            }
        }
        true
    }
    fn replace_menu_opener(&mut self, opener: Option<NodeId>) -> Option<NodeId> {
        std::mem::replace(&mut self.opener, opener)
    }
    fn menu_opener(&self) -> Option<NodeId> {
        self.opener
    }
    fn deliver_to_opener_mut(&mut self, id: NodeId, ev: &mut Event) {
        let before = self.app.a11y_snapshot();
        let (_, effects) = self.app.deliver_to_opener_mut(id, ev);
        let after = self.app.a11y_snapshot();
        run_effect_batch(self, EffectBatch::from_snapshots(&before, &after, effects));
    }
    fn take_right_down_point(&mut self) -> Option<Point> {
        self.right_down.take()
    }
    fn dispatch_event(&mut self, ev: Event) {
        self.send(ev);
    }
    fn request_redraw(&mut self) {}
}

struct FocusMover {
    id: NodeId,
    role: Role,
    move_to: Option<NodeId>,
}

impl Widget for FocusMover {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        Size::new(100.0, 32.0)
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        match *ev {
            Event::Key {
                key: Key::Char('c'),
                down: true,
                ..
            } => {
                cx.set_clipboard(self, "hunter2".into());
                if let Some(next) = self.move_to {
                    cx.request_focus(self, Some(next));
                }
                Handled::Yes
            }
            Event::MenuCommand(1) => {
                if let Some(next) = self.move_to {
                    cx.request_focus(self, Some(next));
                }
                Handled::Yes
            }
            _ => Handled::No,
        }
    }
    fn focusable(&self) -> bool {
        true
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut node = A11yNode::new(
            self.id,
            self.role,
            "Mover",
            b.bounds(Size::new(100.0, 32.0)),
        );
        node.states = States::FOCUSABLE;
        Some(b.add_leaf(node))
    }
    fn perform_a11y(&mut self, _id: NodeId, _a: A11yAction, _v: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}

fn two_field_app(sec_moves_to_plain: bool) -> (App, NodeId, NodeId) {
    let (sec_id, plain_id) = (NodeId::next(), NodeId::next());
    let sec = FocusMover {
        id: sec_id,
        role: Role::SecureTextField,
        move_to: sec_moves_to_plain.then_some(plain_id),
    };
    let plain = FocusMover {
        id: plain_id,
        role: Role::TextField,
        move_to: (!sec_moves_to_plain).then_some(sec_id),
    };
    let app = App::new(
        Box::new(Column::new().push(sec).push(plain)),
        Theme::light(),
    );
    (app, sec_id, plain_id)
}

#[test]
fn secure_field_copy_and_focus_move_writes_nothing_through_host_or_second_guard() {
    let (mut app, sec_id, plain_id) = two_field_app(true);
    assert!(app.set_focus(Some(sec_id)).0);
    let sec_snap = app.a11y_snapshot();

    let mut host = GuardHost::new(app, false);
    let key_c = Event::Key {
        key: Key::Char('c'),
        mods: Mods {
            cmd: true,
            ..Mods::NONE
        },
        down: true,
    };
    host.send(key_c);
    assert_eq!(host.app.focus(), Some(plain_id));
    assert_eq!(host.clipboard, None);

    // Exercise ofw-mac's second check directly when focus is already on the plain field.
    let plain_snap = host.app.a11y_snapshot();
    let batch = EffectBatch::from_snapshots(
        &sec_snap,
        &plain_snap,
        vec![AppEffect::Clipboard("hunter2".into())],
    );
    run_effect_batch(&mut host, batch);
    assert_eq!(host.clipboard, None);
}

fn switch_menu() -> MenuSpec {
    MenuSpec {
        items: vec![MenuEntry::Item {
            id: 1,
            title: "Switch".into(),
            key: None,
            enabled: true,
        }],
    }
}

#[test]
fn show_menu_then_clipboard_blocks_when_menu_moves_focus_from_secure_to_plain() {
    let (mut app, sec_id, plain_id) = two_field_app(true);
    assert!(app.set_focus(Some(sec_id)).0);
    let sec_snap = app.a11y_snapshot();
    let mut host = GuardHost::new(app, true);
    let fx = vec![
        AppEffect::ShowMenu {
            opener: Some(sec_id),
            spec: switch_menu(),
            at: Point::new(10.0, 10.0),
        },
        AppEffect::Clipboard("hunter2".into()),
    ];
    run_effect_batch(
        &mut host,
        EffectBatch::from_snapshots(&sec_snap, &sec_snap, fx),
    );
    assert_eq!(host.app.focus(), Some(plain_id));
    assert_eq!(host.clipboard, None);
}

#[test]
fn show_menu_then_clipboard_keeps_plain_security_when_menu_moves_focus_to_secure() {
    let (mut app, sec_id, plain_id) = two_field_app(false);
    assert!(app.set_focus(Some(plain_id)).0);
    let plain_snap = app.a11y_snapshot();
    let mut host = GuardHost::new(app, true);
    let fx = vec![
        AppEffect::ShowMenu {
            opener: Some(plain_id),
            spec: switch_menu(),
            at: Point::new(10.0, 10.0),
        },
        AppEffect::Clipboard("public".into()),
    ];
    run_effect_batch(
        &mut host,
        EffectBatch::from_snapshots(&plain_snap, &plain_snap, fx),
    );
    assert_eq!(host.app.focus(), Some(sec_id));
    assert_eq!(host.clipboard.as_deref(), Some("public"));
}
