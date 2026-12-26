use super::*;
use ofw_ui::Rect;
use std::cell::Cell;
use std::rc::Rc;

const SIZE: Size = Size::new(360.0, 120.0);

fn menu_host(lead: NodeId, stop: NodeId, nodes: [NodeId; 3]) -> Host {
    let [sheet, heading, ok] = nodes;
    let body = buttons(&[lead]).push(composite::menu(12).with_id(stop));
    let d = dialog(body, sheet, heading, &[ok]).focus_heading_first(true);
    let mut h = Host::new(vec![Box::new(d)]);
    h.event = Some(Box::new(|h, cx, ev| {
        if matches!(ev, Event::Key { key: Key::Tab, .. }) {
            cx.request_layout(h);
            return Handled::No;
        }
        let rect = Rect::from_origin_size(Point::ZERO, SIZE);
        cx.dispatch_child(rect, h.child::<Dialog>(0), ev)
    }));
    h
}

/// S-054. The second layout opens a dialog. Never replay Tab into it.
#[test]
fn rebuild_enters_the_new_top_and_commits_its_return() {
    let [lead, stop] = ids();
    let nodes @ [_, heading, _] = ids();
    let mut app = screen(menu_host(lead, stop, nodes));
    app.resize(SIZE, 1.0);
    assert!(app.set_focus(Some(lead)).0);
    let first = composite::scrolled_menu(&mut app, lead);
    let passes = Rc::new(Cell::new(0));
    let counter = Rc::clone(&passes);
    update(&mut app, |h: &mut Host| {
        h.layout = Some(Box::new(move |h| {
            counter.set(counter.get() + 1);
            if counter.get() == 2 {
                let _ = h.child::<Dialog>(0).open_from(Some(stop));
            }
        }));
    });
    passes.set(0);
    let count = app.focus_changes();
    let _ = tab(&mut app, false);
    assert_eq!(passes.get(), 2);
    assert_eq!(app.focus_changes(), count + 1);
    check_dialog(&mut app, nodes, heading, stop, first);
}

fn check_dialog(app: &mut App, nodes: [NodeId; 3], heading: NodeId, stop: NodeId, first: NodeId) {
    let mut events = nodes.map(Created).to_vec();
    let covered: Vec<_> = app
        .a11y_snapshot()
        .nodes
        .iter()
        .skip(1)
        .take_while(|n| n.id != nodes[0])
        .map(|n| StateChanged(n.id))
        .collect();
    events.extend_from_slice(&covered);
    events.push(FocusChanged(heading));
    check(app, Some(heading), &events);
    assert_eq!(press(app, Key::Escape), Handled::Yes);
    let mut events = nodes.map(Destroyed).to_vec();
    events.extend(covered);
    events.push(FocusChanged(stop));
    events.push(ActiveDescendantChanged {
        container: stop,
        active: Some(first),
    });
    check(app, Some(stop), &events);
    visible(app, first);
}

/// S-054. A temporary move to a deep control must not consume the sheet's entry.
#[test]
fn a_lock_during_reveal_preserves_pending_entry() {
    let [heading, ok] = ids();
    let content = Host::new(vec![Box::new(buttons(&[ok]))]);
    let request = Rc::clone(&content.request);
    let d = Dialog::new(lock(), content)
        .description("Details ".repeat(60))
        .heading_id(heading)
        .focus_heading_first(true);
    let mut app = screen(Host::new(vec![Box::new(d)]));
    app.resize(SIZE, 1.0);
    request.set(Some(Some(ok)));
    update(&mut app, |h: &mut Host| {
        let passes = Cell::new(0);
        h.layout = Some(Box::new(move |h| {
            passes.set(passes.get() + 1);
            cast::<Lock>(h.child::<Dialog>(0).background_mut()).armed = passes.get() == 2;
        }));
        let _ = h.child::<Dialog>(0).open_from(None);
    });
    assert!(app.is_locked());
    check(&mut app, None, &[]);
    let _ = app.update_root(|_, _| {});
    check_unlocked(&mut app, heading);
}

fn check_unlocked(app: &mut App, heading: NodeId) {
    let mut events: Vec<_> = app
        .a11y_snapshot()
        .nodes
        .iter()
        .skip(1)
        .map(|n| Created(n.id))
        .collect();
    events.push(FocusChanged(heading));
    check(app, Some(heading), &events);
}

/// A scroll rebuild can leave a stop in order but change its owner.
#[test]
fn a_learned_return_still_needs_its_owner_after_layout() {
    let menu = composite::menu(12);
    let stop = menu.id();
    let mut owner = Host::new(vec![Box::new(menu)]);
    owner.stops.push(stop);
    let opener = owner.id;
    owner.event = Some(Box::new(|h, cx, ev| {
        let rect = Rect::from_origin_size(Point::ZERO, SIZE);
        cx.dispatch_child(rect, h.child::<ofw_ui::Menu>(0), ev)
    }));
    let mut app = screen(MenuLayer::new(owner));
    app.resize(SIZE, 1.0);
    assert!(app.set_focus(Some(stop)).0);
    wheel(&mut app, Point::new(20.0, 20.0), 200.0);
    let first = named(&app, "Item 1");
    assert!(node(&app, first).bounds.bottom() < 0.0);
    update(&mut app, |p: &mut MenuLayer| {
        let _ = p.open_at("Popup", command(), Point::ZERO, Some(opener));
    });
    let popup = app.focus().unwrap();
    let item = named(&app, "Run");
    let _ = app.take_a11y_events();
    update(&mut app, close_and_change_owner);
    visible(&app, first);
    check_lost_return(&mut app, popup, item);
}

fn close_and_change_owner(p: &mut MenuLayer) {
    let _ = p.close();
    let passes = Cell::new(0);
    cast::<Host>(p.background_mut()).layout = Some(Box::new(move |h| {
        passes.set(passes.get() + 1);
        if passes.get() == 2 {
            h.stops.clear();
        }
    }));
}

fn check_lost_return(app: &mut App, menu: NodeId, item: NodeId) {
    let snap = app.a11y_snapshot();
    let exposed: Vec<_> = snap.nodes.iter().skip(1).map(|n| n.id).collect();
    check(app, None, &closed(menu, item, &exposed, snap.root));
}
