use super::*;
use std::cell::Cell;
use std::rc::Rc;

pub enum Trigger {
    Press,
    Enter,
    BackTab,
}

pub fn new_dialog(trigger: Trigger) {
    let [id, sheet, heading, ok] = ids();
    let flag = Rc::new(Cell::new(false));
    let open = flag.clone();
    let mut app = match trigger {
        Trigger::BackTab => opens(
            on_tab(id, move |_, _| open.set(true)),
            flag,
            [id, sheet, heading, ok],
        ),
        _ => {
            let btn = Button::new("Open").with_id(id).on_press(move |btn, cx| {
                open.set(true);
                cx.request_focus(btn, None);
                cx.request_layout(btn);
            });
            opens(btn, flag, [id, sheet, heading, ok])
        }
    };
    match trigger {
        Trigger::Press => action(&mut app, id, A11yAction::Press),
        Trigger::Enter => assert_eq!(press(&mut app, Key::Enter), Handled::Yes),
        Trigger::BackTab => assert_eq!(tab(&mut app, true), Handled::Yes),
    }
    let events = opening(sheet, heading, ok, id, heading);
    check(&mut app, Some(heading), &events);
}

fn opens(btn: impl Widget, flag: Rc<Cell<bool>>, [id, sheet, heading, ok]: [NodeId; 4]) -> App {
    let d = dialog(btn, sheet, heading, &[ok]).focus_heading_first(true);
    let mut app = screen(change_on_layout(d, flag, move |h| {
        let _ = h.child::<Dialog>(0).open_from(Some(id));
    }));
    assert!(app.set_focus(Some(id)).0);
    let _ = app.take_a11y_events();
    app
}

pub fn cancel_composition(clear: bool) {
    let [id, sheet, heading, ok, alt] = ids();
    let seen = Rc::new(Cell::new(false));
    let cancel = seen.clone();
    let mut composer = Host::new(vec![Box::new(buttons(&[id]))]);
    composer.stops.push(id);
    composer.event = Some(Box::new(move |h, cx, ev| {
        if matches!(ev,Event::ImePreedit {text, ..} if text.is_empty()) {
            cancel.set(true);
            cx.request_focus(h, (!clear).then_some(alt));
        }
        Handled::Yes
    }));
    let mut app = screen(dialog(composer, sheet, heading, &[ok, alt]));
    assert!(app.set_focus(Some(id)).0);
    let _ = app.handle(Event::ImePreedit {
        text: "a".into(),
        caret: 1,
    });
    update(&mut app, |d: &mut Dialog| {
        let _ = d.open_from(None);
    });
    let _ = app.take_a11y_events();
    let _ = app.cancel_composition(id);
    assert!(seen.get());
    check(&mut app, Some(ok), &[]);
}

pub fn vanished(shift: bool, replace: bool) {
    let [a, b, c, x] = ids();
    let flag = Rc::new(Cell::new(false));
    let go = flag.clone();
    let middle = on_tab(b, move |_, _| go.set(true));
    let mut root = change_on_layout(buttons(&[a]), flag, move |h| {
        h.children.remove(1);
        if replace {
            h.children.insert(1, Box::new(buttons(&[x])));
        }
    });
    root.children
        .extend([Box::new(middle) as Box<dyn Widget>, Box::new(buttons(&[c]))]);
    let mut app = screen(root);
    assert!(app.set_focus(Some(b)).0);
    let _ = app.take_a11y_events();
    assert_eq!(tab(&mut app, shift), Handled::Yes);
    let target = if shift { a } else { c };
    let mut events = vec![Destroyed(b)];
    if replace {
        events.push(Created(x));
    }
    events.push(FocusChanged(target));
    check(&mut app, Some(target), &events);
}

pub fn cleared() {
    let [a, b] = ids();
    let mut app = screen(buttons(&[a, b]));
    for (shift, target) in [(true, b), (false, a)] {
        let _ = app.set_focus(None);
        let _ = app.take_a11y_events();
        assert_eq!(tab(&mut app, shift), Handled::Yes);
        check(&mut app, Some(target), &[FocusChanged(target)]);
    }
}

#[test]
fn queued_tab_does_not_traverse_a_dialog_uncovered_during_layout() {
    for shift in [false, true] {
        let [sheet, heading, first, opener, last, cover, title, stop] = ids();
        let mut lower = dialog(Button::new("Open"), sheet, heading, &[first, opener, last]);
        let _ = lower.open_from(None);
        let flag = Rc::new(Cell::new(false));
        let close = flag.clone();
        let trigger = on_tab(stop, move |_, _| close.set(true));
        let mut upper = Dialog::new(lower, trigger)
            .sheet_id(cover)
            .heading_id(title);
        let _ = upper.open_from(Some(opener));
        let mut app = screen(change_on_layout(upper, flag, |h| {
            let _ = h.child::<Dialog>(0).close();
        }));
        check(&mut app, Some(stop), &[]);
        assert_eq!(tab(&mut app, shift), Handled::Yes);
        // Traversal would pick the first or last stop. The cover returns to the middle.
        let mut events = vec![Destroyed(cover), Destroyed(title), Destroyed(stop)];
        events.extend([sheet, heading, first, opener, last].map(StateChanged));
        events.push(FocusChanged(opener));
        check(&mut app, Some(opener), &events);
    }
}
