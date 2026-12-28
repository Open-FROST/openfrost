use super::slot::Slot;
use super::*;
use ofw_ui::widgets::dialog::ScrollPane;
use ofw_ui::{Column, DialogKind, Mods, MouseButton};
use std::cell::Cell;
use std::rc::Rc;

fn offset(app: &App) -> f32 {
    get::<Dialog>(app.root()).scroll_offset()
}

fn opened(content: impl Widget, description: String, scale: f32) -> App {
    let mut d = Dialog::new(Column::new(), content)
        .title("Saved")
        .description(description);
    let _ = d.open_from(None);
    let mut app = App::new(Box::new(d), Theme::light().with_text_scale(scale));
    app.resize(Size::new(400.0, 220.0), 1.0);
    app
}

fn captured(clicks: Rc<Cell<usize>>) -> (App, NodeId, Point) {
    let [a, b, c] = ids();
    let button = Button::new("Press")
        .with_id(b)
        .on_press(move |_, _| clicks.set(clicks.get() + 1));
    let content = buttons(&[a])
        .gap(20.0)
        .push(button)
        .push(scroll_table::table().with_id(c));
    let mut app = opened(content, String::new(), 2.0);
    let at = strip(&app, b);
    assert_eq!(offset(&app), 0.0);
    let _ = app.take_a11y_events();
    assert_eq!(click(&mut app, at), Handled::Yes);
    check(&mut app, Some(b), &[StateChanged(a), FocusChanged(b)]);
    let at = at.offset(1.0, 0.0);
    let _ = app.handle(Event::MouseMove {
        at,
        mods: Mods::NONE,
    });
    assert_eq!(offset(&app), 0.0);
    let _ = app.update_root(|_, _| {});
    assert_eq!(offset(&app), 0.0);
    action(&mut app, c, A11yAction::ScrollTo);
    assert_eq!(offset(&app), 0.0);
    check(&mut app, Some(b), &[]);
    (app, b, at)
}

fn release(app: &mut App, at: Point) {
    let _ = app.handle(Event::MouseUp {
        at,
        button: MouseButton::Left,
        mods: Mods::NONE,
    });
}

/// S-041. Only the deferred focus reveal runs on release.
#[test]
fn capture_defers_reveal_across_intervening_publishes() {
    let clicks = Rc::default();
    let (mut app, b, at) = captured(Rc::clone(&clicks));
    release(&mut app, at);
    assert_eq!(clicks.get(), 1);
    assert!(offset(&app) > 0.0);
    check(&mut app, Some(b), &[]);
    visible(&app, b);
}

/// S-041. Neither a wheel nor a clear should leave a reveal for the release.
#[test]
fn wheel_or_clear_cancels_capture_reveal() {
    for clear in [false, true] {
        let (mut app, b, at) = captured(Rc::default());
        if clear {
            assert!(app.set_focus(None).0);
            let root = app.a11y_snapshot().root;
            check(&mut app, None, &[StateChanged(b), FocusChanged(root)]);
        } else {
            wheel(&mut app, at, -100.0);
        }
        release(&mut app, at);
        check(&mut app, (!clear).then_some(b), &[]);
        assert_eq!(offset(&app), 0.0);
        let _ = app.update_root(|_, _| {});
        assert_eq!(offset(&app), 0.0);
        // Panic recovery explicitly forces a new reveal.
        app.republish();
        assert_eq!(offset(&app) > 0.0, !clear);
    }
}

/// S-051. A resize and larger text both reveal the existing stop.
#[test]
fn viewport_changes_reveal_the_same_control() {
    let done = Button::new("Done");
    let id = done.id();
    let mut app = opened(done, "Word ".repeat(40), 1.0);
    app.resize(Size::new(400.0, 260.0), 1.0);
    assert_eq!(offset(&app), 0.0);
    visible(&app, id);
    let _ = app.take_a11y_events();
    app.resize(Size::new(400.0, 120.0), 1.0);
    assert!(offset(&app) > 0.0);
    check(&mut app, Some(id), &[]);
    visible(&app, id);
    app.resize(Size::new(400.0, 260.0), 1.0);
    app.set_theme(Theme::light().with_text_scale(2.0));
    check(&mut app, Some(id), &[]);
    visible(&app, id);
}

/// S-052. A background reflow preserves the wheel. Explicit traversal reveals again.
#[test]
fn same_stop_reveal_is_silent() {
    let done = Button::new("Done");
    let id = done.id();
    let mut app = opened(done, "word ".repeat(95), 1.0);
    let _ = app.take_a11y_events();
    for keyboard in [true, false] {
        wheel(&mut app, Point::new(200.0, 110.0), -400.0);
        let y = offset(&app);
        if keyboard {
            update(&mut app, |d: &mut Dialog| {
                d.set_header(DialogKind::Standard, "Saved", "word ".repeat(96), false);
            });
            assert_eq!(offset(&app), y);
            assert!(node(&app, id).bounds.bottom() > node(&app, id).clip.unwrap().bottom());
            let desc = node(&app, app.a11y_snapshot().nodes[1].id).children[1];
            check(&mut app, Some(id), &[ValueChanged(desc)]);
            let _ = tab(&mut app, false);
        } else {
            action(&mut app, id, A11yAction::Focus);
        }
        check(&mut app, Some(id), &[]);
        assert!(offset(&app) > y);
        visible(&app, id);
    }
}

fn nested(top: NodeId, deep: NodeId) -> Column {
    let content = Column::new()
        .push(Slot::new(450.0, Button::new("Start").with_id(top)))
        .push(Button::new("End").with_id(deep));
    let inner = ScrollPane::new(content, 600.0);
    Column::new()
        .push(Slot::new(100.0, inner))
        .push(Slot::new(500.0, Column::new()))
}

/// S-053. Measure the outer target after the inner viewport moved.
#[test]
fn nested_scroll_uses_the_inner_displacement() {
    for sheet in [false, true] {
        let [top, deep] = ids();
        let body = nested(top, deep);
        let mut app = if sheet {
            opened(body, String::new(), 1.0)
        } else {
            screen(ScrollPane::new(body, 600.0))
        };
        app.resize(Size::new(400.0, 200.0), 1.0);
        let _ = app.set_focus(Some(top));
        assert_eq!(app.focus(), Some(top));
        let _ = app.take_a11y_events();
        assert!(app.set_focus(Some(deep)).0);
        check(
            &mut app,
            Some(deep),
            &[StateChanged(top), FocusChanged(deep)],
        );
        visible(&app, deep);
        let b = node(&app, deep).bounds;
        assert!(b.y >= 0.0 && b.bottom() <= 200.0);
    }
}

fn strip(app: &App, b: NodeId) -> Point {
    let n = node(app, b);
    let edge = n.clip.unwrap().bottom();
    assert!(
        n.bounds.y < edge && edge < n.bounds.bottom(),
        "{:?} {edge}",
        n.bounds
    );
    Point::new(n.bounds.x + 8.0, edge - 2.0)
}
