use super::*;
use ofw_ui::{Column, Menu, MenuEntry, MenuSpec, Mods, RailItem, Row, SideRail};

pub(super) fn menu(count: u32) -> Menu {
    let items = (1..=count)
        .map(|id| MenuEntry::Item {
            id,
            title: format!("Item {id}"),
            key: None,
            enabled: true,
        })
        .collect();
    Menu::new("Actions", MenuSpec { items })
}

pub(super) fn scrolled_menu(app: &mut App, lead: NodeId) -> NodeId {
    assert_eq!(app.focus(), Some(lead));
    let first = named(app, "Item 1");
    let b = node(app, first).bounds;
    wheel(app, Point::new(b.x + 5.0, b.y + 5.0), 240.0);
    let n = node(app, first);
    assert!(n.bounds.bottom() <= n.clip.unwrap().y);
    let _ = app.take_a11y_events();
    first
}

/// S-042. The inner panel and the surrounding dialog must agree on the same row.
#[test]
fn menu_entry_publishes_the_revealed_item() {
    for inside in [false, true] {
        let lead = Button::new("Start");
        let list = menu(if inside { 15 } else { 12 });
        let (start, stop) = (lead.id(), list.id());
        let mut app = if inside {
            // A sheet measures content with a tall allowance. Limit the inner panel too.
            let body = Column::new().push(lead).push(slot::Slot::new(110.0, list));
            let mut d = Dialog::new(Column::new(), body);
            let _ = d.open_from(None);
            let mut app = screen(d);
            app.resize(Size::new(400.0, 180.0), 1.0);
            app
        } else {
            let mut app = screen(Column::new().push(lead).push(list));
            app.resize(Size::new(320.0, 110.0), 1.0);
            assert!(app.set_focus(Some(start)).0);
            app
        };
        let first = scrolled_menu(&mut app, start);
        let _ = tab(&mut app, false);
        entered(&mut app, start, stop, first);
        visible(&app, first);
    }
}

fn rail(count: usize, current: usize, size: Size) -> (App, NodeId, NodeId) {
    let items = (0..count)
        .map(|i| RailItem::new(format!("Item {i}")))
        .collect();
    let rail = SideRail::new(items).current(current);
    let button = Button::new("Next");
    let (id, next) = (rail.id(), button.id());
    let mut app = screen(Row::new().push(rail).push_flex(1.0, button));
    app.resize(size, 1.0);
    (app, id, next)
}

const OVER_RAIL: Point = Point::new(40.0, 60.0);

/// S-043. Wheel, hover and layout preserve the view until focus comes back.
#[test]
fn rail_waits_for_reentry() {
    let (mut app, id, next) = rail(10, 0, Size::new(360.0, 140.0));
    assert!(app.set_focus(Some(id)).0);
    let first = named(&app, "Item 0");
    let _ = app.take_a11y_events();
    wheel(&mut app, OVER_RAIL, 220.0);
    let y = node(&app, first).bounds.y;
    assert!(node(&app, first).bounds.bottom() <= 0.0);
    let _ = app.handle(Event::MouseMove {
        at: OVER_RAIL,
        mods: Mods::NONE,
    });
    let _ = app.update_root(|_, _| {});
    check(&mut app, Some(id), &[]);
    assert_eq!(node(&app, first).bounds.y, y);
    let _ = tab(&mut app, false);
    check(
        &mut app,
        Some(next),
        &[StateChanged(id), FocusChanged(next)],
    );
    let _ = tab(&mut app, false);
    entered(&mut app, next, id, first);
    visible(&app, first);
}

fn reflow(app: &mut App, scale: bool, height: f32) {
    if scale {
        app.set_theme(Theme::light().with_text_scale(2.0));
    } else {
        app.resize(Size::new(220.0, height), 1.0);
    }
}

/// S-044. A visible active item stays visible through a reflow.
#[test]
fn rail_reflow_keeps_the_last_item_visible() {
    for scale in [true, false] {
        let (mut app, id, _) = rail(8, 0, Size::new(220.0, 310.0));
        assert!(app.set_focus(Some(id)).0);
        let _ = press(&mut app, Key::End);
        let last = named(&app, "Item 7");
        visible(&app, last);
        let _ = app.take_a11y_events();
        reflow(&mut app, scale, 180.0);
        check(&mut app, Some(id), &[]);
        assert_eq!(app.a11y_snapshot().active_descendant, Some(last));
        visible(&app, last);
        assert!(node(&app, named(&app, "Item 0")).bounds.y < 0.0);
    }
}

/// S-045. Initial placement and clamping work without keyboard focus.
#[test]
fn short_rail_starts_at_current_and_clamps_on_growth() {
    let (mut app, _, _) = rail(6, 2, Size::new(180.0, 44.0));
    visible(&app, named(&app, "Item 2"));
    assert_eq!(app.focus(), None);
    wheel(&mut app, Point::new(40.0, 20.0), 400.0);
    visible(&app, named(&app, "Item 5"));
    let _ = app.take_a11y_events();
    app.resize(Size::new(180.0, 400.0), 1.0);
    check(&mut app, None, &[]);
    for i in 0..6 {
        visible(&app, named(&app, &format!("Item {i}")));
    }
}

/// S-046. A reflow respects a wheel position that hid the active item.
#[test]
fn rail_reflow_preserves_the_wheel_offset() {
    for scale in [true, false] {
        let (mut app, id, _) = rail(10, 0, Size::new(220.0, 160.0));
        assert!(app.set_focus(Some(id)).0);
        let first = named(&app, "Item 0");
        let _ = app.take_a11y_events();
        wheel(&mut app, OVER_RAIL, 200.0);
        let y = node(&app, first).bounds.y;
        assert!(y < 0.0);
        reflow(&mut app, scale, 140.0);
        check(&mut app, Some(id), &[]);
        assert_eq!(node(&app, first).bounds.y, y);
    }
}

/// S-047. Keep a visible item visible and a wheeled-away item out of view.
#[test]
fn menu_reflow_respects_the_wheel_offset() {
    let mut app = screen(menu(12));
    app.resize(Size::new(320.0, 120.0), 1.0);
    let id = app.root().id();
    assert!(app.set_focus(Some(id)).0);
    wheel(&mut app, Point::new(40.0, 40.0), 200.0);
    let first = named(&app, "Item 1");
    let y = node(&app, first).bounds.y;
    assert!(y < 0.0);
    let _ = app.take_a11y_events();
    app.resize(Size::new(321.0, 120.0), 1.0);
    check(&mut app, Some(id), &[]);
    assert_eq!(node(&app, first).bounds.y, y);
    app.resize(Size::new(320.0, 360.0), 1.0);
    let _ = press(&mut app, Key::End);
    let last = named(&app, "Item 12");
    visible(&app, last);
    let _ = app.take_a11y_events();
    app.resize(Size::new(320.0, 120.0), 1.0);
    check(&mut app, Some(id), &[]);
    visible(&app, last);
}

fn drag_host(lead: NodeId, stop: NodeId) -> Host {
    let content = buttons(&[lead]).push(menu(12).with_id(stop));
    let mut h = Host::new(vec![Box::new(content)]);
    h.event = Some(Box::new(move |h, cx, ev| {
        if matches!(ev, Event::MouseDown { .. }) {
            cx.request_focus(h, Some(stop));
            cx.capture_pointer(h, h.id);
            return Handled::Yes;
        }
        let rect = ofw_ui::Rect::new(0.0, 0.0, 320.0, 110.0);
        cx.dispatch_child(rect, h.child::<Column>(0), ev)
    }));
    h
}

/// S-041 and S-042. Replay composite entry once, unless a later wheel superseded it.
#[test]
fn menu_entry_during_capture_waits_for_release() {
    for cancel in [false, true] {
        let [lead, stop] = ids();
        let mut app = screen(drag_host(lead, stop));
        app.resize(Size::new(320.0, 110.0), 1.0);
        assert!(app.set_focus(Some(lead)).0);
        let first = scrolled_menu(&mut app, lead);
        let at = Point::new(10.0, 10.0);
        assert_eq!(click(&mut app, at), Handled::Yes);
        entered(&mut app, lead, stop, first);
        let _ = app.update_root(|_, _| {});
        let old = node(&app, first).bounds;
        assert!(old.bottom() < 0.0);
        if cancel {
            wheel(&mut app, at, 20.0);
            app.resize(Size::new(321.0, 110.0), 1.0);
        }
        let _ = app.handle(Event::MouseUp {
            at,
            button: ofw_ui::MouseButton::Left,
            mods: Mods::NONE,
        });
        check(&mut app, Some(stop), &[]);
        if cancel {
            assert_eq!(node(&app, first).bounds, old);
        } else {
            visible(&app, first);
        }
    }
}

/// A row that fits by itself must not be clipped by the panel padding.
#[test]
fn entry_can_reveal_a_row_in_exactly_one_row_of_space() {
    let mut app = screen(menu(12));
    let first = named(&app, "Item 1");
    let height = node(&app, first).bounds.h;
    app.resize(Size::new(320.0, height), 1.0);
    wheel(&mut app, Point::new(40.0, height / 2.0), 200.0);
    let _ = app.take_a11y_events();
    let _ = tab(&mut app, false);
    let stop = app.root().id();
    let events = [
        FocusChanged(stop),
        ActiveDescendantChanged {
            container: stop,
            active: Some(first),
        },
    ];
    check(&mut app, Some(stop), &events);
    visible(&app, first);
}
