#![forbid(unsafe_code)]

pub mod focus_support;
use focus_support::*;
use ofw_ui::A11yEvent::*;
use ofw_ui::{
    A11yAction, App, Button, Dialog, Event, Handled, Key, MenuLayer, NodeId, Point, Size, Theme,
    Widget,
};

const ROWS: usize = 8;

fn close(top: &mut Dialog) {
    let _ = top.close();
}

fn scrolled(top: Dialog) -> App {
    let mut app = App::new(Box::new(top), Theme::light().with_text_scale(2.0));
    app.resize(Size::new(400.0, 220.0), 1.0);
    let _ = app.handle(Event::Scroll {
        dx: 0.0,
        dy: 96.0,
        at: Point::new(200.0, 110.0),
    });
    let _ = app.take_a11y_events();
    app
}

/// S-001. Opening a lower dialog must leave the upper wheel position alone.
#[test]
fn covered_open_preserves_wheel_until_uncover() {
    let [lower, heading, ok, upper, title] = std::array::from_fn(|_| NodeId::next());
    let rows: [_; ROWS] = std::array::from_fn(|_| NodeId::next());
    let id = NodeId::next();
    let bg = dialog(Button::new("Open").with_id(id), lower, heading, &[ok]);
    let mut top = dialog(bg, upper, title, &rows);
    let _ = top.open_from(Some(id));
    let mut app = scrolled(top);
    let offset = get::<Dialog>(app.root()).scroll_offset();
    assert!(offset > 0.0);
    update(&mut app, |top: &mut Dialog| {
        let _ = cast::<Dialog>(top.background_mut()).open_from(None);
    });
    let created = [Created(lower), Created(heading), Created(ok)];
    check(&mut app, Some(rows[0]), &created);
    assert_eq!(get::<Dialog>(app.root()).scroll_offset(), offset);
    update(&mut app, close);
    let mut events = vec![Destroyed(upper), Destroyed(title)];
    events.extend(rows.map(Destroyed));
    events.extend([
        StateChanged(lower),
        StateChanged(heading),
        StateChanged(ok),
        FocusChanged(ok),
    ]);
    check(&mut app, Some(ok), &events);
    let lower = get::<Dialog>(get::<Dialog>(app.root()).background());
    assert_eq!(lower.scroll_offset(), 0.0);
}

/// S-001. Each dismissal path yields to the pending dialog under the popup.
#[test]
fn covered_entry_beats_named_clear_on_every_dismissal() {
    for dismiss in [escape, cancel, outside, run, close_popup] {
        let [op, sheet, heading] = ids();
        let rows: [_; ROWS] = ids();
        let d = dialog(Button::new("Open").with_id(op), sheet, heading, &rows);
        let p = popup(d, Some(op), None);
        let menu = p.menu().id();
        let mut app = screen(p);
        app.resize(Size::new(400.0, 220.0), 1.0);
        let item = named(&app, "Run");
        let _ = app.take_a11y_events();
        update(&mut app, |p: &mut MenuLayer| {
            let _ = cast::<Dialog>(p.background_mut()).open_from(None);
        });
        let exposed: Vec<_> = [sheet, heading].into_iter().chain(rows).collect();
        let events: Vec<_> = exposed.iter().copied().map(Created).collect();
        check(&mut app, Some(menu), &events);
        dismiss(&mut app, menu);
        check(
            &mut app,
            Some(rows[0]),
            &closed(menu, item, &exposed, rows[0]),
        );
        let d = get::<Dialog>(get::<MenuLayer>(app.root()).background());
        assert_eq!(d.scroll_offset(), 0.0);
    }
}

fn escape(app: &mut App, _: NodeId) {
    assert_eq!(press(app, Key::Escape), Handled::Yes);
}
fn cancel(app: &mut App, menu: NodeId) {
    action(app, menu, A11yAction::Cancel);
}
fn outside(app: &mut App, _: NodeId) {
    assert_eq!(click(app, Point::new(390.0, 210.0)), Handled::Yes);
}
fn run(app: &mut App, _: NodeId) {
    assert_eq!(press(app, Key::Enter), Handled::Yes);
}
fn close_popup(app: &mut App, _: NodeId) {
    update(app, |p: &mut MenuLayer| {
        let _ = p.close();
    });
}

#[path = "focus_support/composite.rs"]
mod composite;
#[path = "focus_support/containers.rs"]
mod containers;
#[path = "focus_support/rebuild.rs"]
mod rebuild;
#[path = "focus_support/scroll_table.rs"]
mod scroll_table;
#[path = "focus_support/slot.rs"]
mod slot;
mod table_support;

fn wheel(app: &mut App, at: Point, dy: f32) {
    let _ = app.handle(Event::Scroll { at, dx: 0.0, dy });
}

fn node(app: &App, id: NodeId) -> ofw_ui::A11yNode {
    app.a11y_snapshot().node(id).unwrap().clone()
}

#[track_caller]
fn visible(app: &App, id: NodeId) {
    let n = node(app, id);
    let b = n.bounds;
    let clip = n.clip.unwrap();
    assert!(
        b.h > 0.0 && b.y >= clip.y && b.bottom() <= clip.bottom(),
        "{b:?} outside {clip:?}"
    );
}

fn entered(app: &mut App, from: NodeId, to: NodeId, active: NodeId) {
    let events = [
        StateChanged(from),
        FocusChanged(to),
        ActiveDescendantChanged {
            container: to,
            active: Some(active),
        },
    ];
    check(app, Some(to), &events);
    assert_eq!(app.a11y_snapshot().active_descendant, Some(active));
}
