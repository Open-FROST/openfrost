use std::cell::Cell;
use std::rc::Rc;

use ofw_ui::{
    A11yAction, A11yBuilder, A11yKey, A11yResult, A11yValue, Announcement, App, AppEffect, Button,
    Column, Event, EventCx, FocusRingStyle, Handled, Key, LayoutCx, Mods, MouseButton, NodeId,
    NodeIdMap, PaintCx, Point, Rect, Role, Size, States, Theme, Widget, DEFAULT_TARGET_SIZE,
};

const NAVY: u32 = 0xFF10_2F3B;
const WHITE: u32 = 0xFFFF_FFFF;
const GLACIER: u32 = 0xFF8D_D4DA;

fn key_down(key: Key, mods: Mods) -> Event {
    Event::Key {
        key,
        mods,
        down: true,
    }
}

fn mouse_down(x: f32, y: f32) -> Event {
    Event::MouseDown {
        at: Point::new(x, y),
        button: MouseButton::Left,
        mods: Mods::NONE,
        clicks: 1,
    }
}

fn mouse_move(x: f32, y: f32) -> Event {
    Event::MouseMove {
        at: Point::new(x, y),
        mods: Mods::NONE,
    }
}

fn mouse_up(x: f32, y: f32) -> Event {
    Event::MouseUp {
        at: Point::new(x, y),
        button: MouseButton::Left,
        mods: Mods::NONE,
    }
}

#[test]
fn button_normal_and_pressed_states_meet_visual_and_a11y_rules() {
    let mut ids = NodeIdMap::new();
    let id = ids.id_for_key(A11yKey::widget("send"));
    let btn = Button::new("Send").with_id(id);
    let mut app = App::with_id_map(Box::new(btn), Theme::light(), ids);
    app.resize(Size::new(160.0, 80.0), 1.0);
    let _ = app.set_focus(None);

    let snap = app.a11y_snapshot();
    snap.validate().expect("button snapshot validates");
    let node = snap.node(id).expect("button node");
    assert_eq!(node.role, Role::Button);
    assert_eq!(node.name, "Send");
    assert!(node.bounds.h >= DEFAULT_TARGET_SIZE);
    assert!(node.states.contains(States::FOCUSABLE));
    assert!(node.actions.press && node.actions.focus);

    let canvas = app.render();
    assert_eq!(canvas.pixel(20, 0), NAVY);
    assert_eq!(canvas.pixel(20, 2), WHITE);

    app.handle(mouse_down(20.0, 16.0));
    let pressed = app.render();
    assert_eq!(pressed.pixel(20, 0), NAVY);
    assert_eq!(pressed.pixel(20, 1), NAVY);
    assert_eq!(pressed.pixel(20, 4), GLACIER);
}

#[test]
fn button_primary_and_disabled_states_paint_required_chrome() {
    let primary = Button::new("Broadcast")
        .primary()
        .focus_ring_style(FocusRingStyle::OnRail);
    let mut p_app = App::new(Box::new(primary), Theme::light());
    p_app.resize(Size::new(160.0, 80.0), 1.0);
    let _ = p_app.set_focus(None);
    assert_eq!(p_app.render().pixel(20, 2), NAVY);

    let mut d_ids = NodeIdMap::new();
    let d_id = d_ids.id_for_key(A11yKey::widget("disabled"));
    let disabled = Button::new("Sign").with_id(d_id).disabled(true);
    let mut d_app = App::with_id_map(Box::new(disabled), Theme::light(), d_ids);
    d_app.resize(Size::new(160.0, 80.0), 1.0);
    let d_snap = d_app.a11y_snapshot();
    d_snap.validate().expect("disabled button validates");
    let d_node = d_snap.node(d_id).expect("disabled node");
    assert!(d_node.states.contains(States::DISABLED));
    assert!(!d_node.states.contains(States::FOCUSABLE));
    assert!(d_node.actions.is_empty());
    let d_canvas = d_app.render();
    let top_row: Vec<u32> = (4..40).map(|x| d_canvas.pixel(x, 0)).collect();
    assert!(top_row.contains(&NAVY) && top_row.contains(&WHITE));
}

#[test]
fn button_sanitizes_label_and_falls_back_when_blank() {
    let blank = Button::new("   ");
    assert_eq!(blank.label(), "Button");

    let hostile = Button::new("Pay\u{202E}now\n!");
    assert!(!hostile.label().contains('\u{202E}'));
    assert!(!hostile.label().contains('\n'));
    assert!(hostile.label().contains('◊'));

    let long = Button::new("a".repeat(200));
    assert_eq!(long.label().chars().count(), 160);
    assert!(long.label().ends_with('…'));
}

#[test]
fn button_mouse_click_and_drag_out_cancel() {
    let count = Rc::new(Cell::new(0usize));
    let c = count.clone();
    let btn = Button::new("Confirm").on_press(move |_, _| c.set(c.get() + 1));
    let mut app = App::new(Box::new(btn), Theme::light());
    app.resize(Size::new(160.0, 80.0), 1.0);

    // Drag outside before release cancels press.
    app.handle(mouse_down(20.0, 16.0));
    app.handle(mouse_move(140.0, 60.0));
    app.handle(mouse_up(140.0, 60.0));
    assert_eq!(count.get(), 0);

    // Release inside activates press.
    app.handle(mouse_down(20.0, 16.0));
    app.handle(mouse_up(25.0, 16.0));
    assert_eq!(count.get(), 1);
}

#[test]
fn button_keyboard_enter_and_space_activate_when_focused() {
    let count = Rc::new(Cell::new(0usize));
    let c = count.clone();
    let mut ids = NodeIdMap::new();
    let id = ids.id_for_key(A11yKey::widget("act"));
    let btn = Button::new("Verify")
        .with_id(id)
        .on_press(move |_, _| c.set(c.get() + 1));
    let mut app = App::with_id_map(Box::new(btn), Theme::light(), ids);
    app.resize(Size::new(160.0, 80.0), 1.0);

    let _ = app.set_focus(Some(id));
    app.handle(key_down(Key::Enter, Mods::NONE));
    app.handle(key_down(Key::Space, Mods::NONE));
    assert_eq!(count.get(), 2);

    // Modifier chords do not activate.
    let cmd = Mods {
        cmd: true,
        ..Mods::NONE
    };
    app.handle(key_down(Key::Enter, cmd));
    assert_eq!(count.get(), 2);

    // Unfocused button does not activate.
    let _ = app.set_focus(None);
    app.handle(key_down(Key::Enter, Mods::NONE));
    assert_eq!(count.get(), 2);
}

#[test]
fn button_perform_a11y_press_runs_on_press_effects_and_focus() {
    let mut ids = NodeIdMap::new();
    let copy_id = ids.id_for_key(A11yKey::widget("copy"));
    let next_id = ids.id_for_key(A11yKey::widget("next"));
    let copy = Button::new("Copy address")
        .with_id(copy_id)
        .on_press(move |btn, cx| {
            assert!(cx.runs_for(btn));
            cx.set_clipboard(btn, "bc1qtest".into());
            cx.announce(btn, Announcement::polite("Address copied."));
            cx.request_focus(btn, Some(next_id));
        });
    let next = Button::new("Continue").with_id(next_id);
    let root = Column::new().gap(8.0).push(copy).push(next);
    let mut app = App::with_id_map(Box::new(root), Theme::light(), ids);
    app.resize(Size::new(200.0, 120.0), 1.0);

    let (res, effects) = app.perform_a11y(copy_id, A11yAction::Press, None);
    assert_eq!(res, A11yResult::Handled);
    assert!(effects.contains(&AppEffect::Clipboard("bc1qtest".into())));
    assert!(effects
        .iter()
        .any(|e| matches!(e, AppEffect::Announce(a) if a.text == "Address copied.")));
    assert_eq!(app.focus(), Some(next_id));
    app.a11y_snapshot()
        .validate()
        .expect("post-press snapshot validates");
}

struct DirectBypass {
    id: NodeId,
    child: Button,
}

impl Widget for DirectBypass {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        self.child.layout(cx, max)
    }
    fn paint(&self, cx: &mut PaintCx) {
        cx.paint_child(Rect::new(0.0, 0.0, 120.0, 32.0), &self.child);
    }
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        // Deliberately bypass dispatch_child to prove Button::event checks cx.runs_for(self).
        self.child.event(cx, ev)
    }
    fn build_a11y(&self, builder: &mut A11yBuilder) -> Option<NodeId> {
        builder.build_child(&self.child);
        None
    }
    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        vec![&self.child]
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![&mut self.child]
    }
}

#[test]
fn button_direct_event_call_rejected_by_runs_for() {
    let count = Rc::new(Cell::new(0usize));
    let c = count.clone();
    let mut ids = NodeIdMap::new();
    let wrap_id = ids.id_for_key(A11yKey::widget("wrap"));
    let btn_id = ids.id_for_key(A11yKey::widget("btn"));
    let child = Button::new("Secret action")
        .with_id(btn_id)
        .on_press(move |_, _| c.set(c.get() + 1));
    let root = DirectBypass { id: wrap_id, child };
    let mut app = App::with_id_map(Box::new(root), Theme::light(), ids);
    app.resize(Size::new(160.0, 80.0), 1.0);

    let (handled, _) = app.handle_event(mouse_down(20.0, 16.0));
    assert_eq!(handled, Handled::No);
    app.handle(mouse_up(20.0, 16.0));
    assert_eq!(count.get(), 0);
}
