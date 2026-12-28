use super::*;
fn arm(bg: &mut dyn Widget, value: bool) {
    cast::<Lock>(bg.children_mut().pop().unwrap()).armed = value;
}

fn locked(app: &mut App, old: &A11ySnapshot, release: bool) {
    assert!(app.is_locked());
    let gone: Vec<_> = old.nodes.iter().skip(1).map(|n| n.id).collect();
    let mut events: Vec<_> = gone.iter().copied().map(Destroyed).collect();
    events.push(FocusChanged(old.root));
    check(app, None, &events);
    if release {
        app.release_destroyed_a11y(&gone);
    }
}

fn unlocked(app: &mut App, restore: bool) {
    assert!(!app.is_locked());
    let snap = app.a11y_snapshot();
    let mut events: Vec<_> = snap.nodes.iter().skip(1).map(|n| Created(n.id)).collect();
    assert_eq!(snap.nodes.len(), 4);
    let target = restore.then(|| named(app, "Choice 1"));
    events.extend(target.map(FocusChanged));
    check(app, target, &events);
}

pub fn lock_popup(release: bool) {
    let [op, a, b] = ids();
    let bg = buttons(&[op, a, b]).push(lock());
    let mut app = screen(MenuLayer::new(bg));
    update(&mut app, |p: &mut MenuLayer| {
        let _ = p.open_at_with_focus("Ctx", command(), Point::ZERO, Some(op), Some(a));
    });
    let menu = get::<MenuLayer>(app.root()).menu().id();
    let item = named(&app, "Run");
    let mut events = vec![Created(menu), Created(item)];
    events.extend([op, a, b].map(StateChanged));
    events.push(FocusChanged(menu));
    events.push(ActiveDescendantChanged {
        container: menu,
        active: Some(item),
    });
    check(&mut app, Some(menu), &events);
    let old = app.a11y_snapshot();
    update(&mut app, |p: &mut MenuLayer| {
        arm(p.background_mut(), true);
        let _ = p.open_at_with_focus("Ctx", command(), Point::ZERO, Some(op), Some(b));
    });
    locked(&mut app, &old, release);
    update(&mut app, |p: &mut MenuLayer| {
        arm(p.background_mut(), false);
        let _ = p.close();
    });
    unlocked(&mut app, true);
}

pub fn lock_dialog(release: bool, close_early: bool) {
    let [op, a, b, sheet, heading, ok] = ids();
    let d = dialog(buttons(&[op, a, b]).push(lock()), sheet, heading, &[ok]);
    let mut app = screen(d);
    assert!(app.set_focus(Some(a)).0);
    check(&mut app, Some(a), &[FocusChanged(a)]);
    update(&mut app, |d: &mut Dialog| {
        let _ = d.open_from(Some(a));
    });
    let mut events = vec![Created(sheet), Created(heading), Created(ok)];
    events.extend([op, a, b].map(StateChanged));
    events.push(FocusChanged(ok));
    check(&mut app, Some(ok), &events);
    let old = app.a11y_snapshot();
    update(&mut app, |d: &mut Dialog| {
        arm(d.background_mut(), true);
        if close_early {
            let _ = d.close();
        } else {
            d.set_content(Button::new("New"));
        }
    });
    locked(&mut app, &old, release);
    unlock_dialog(&mut app, close_early);
}

fn unlock_dialog(app: &mut App, close_early: bool) {
    update(app, |d: &mut Dialog| {
        arm(d.background_mut(), false);
        if !close_early {
            let _ = d.close();
        }
    });
    unlocked(app, !close_early);
}

#[test]
fn dialog_reopened_under_lock_has_no_return_on_unlock() {
    let [op, a, b, sheet, heading, ok] = ids();
    let mut d = dialog(buttons(&[op, a, b]).push(lock()), sheet, heading, &[ok]);
    let _ = d.open_from(Some(a));
    let mut app = screen(d);
    check(&mut app, Some(ok), &[]);
    let old = app.a11y_snapshot();
    update(&mut app, |d: &mut Dialog| {
        arm(d.background_mut(), true);
        let _ = d.close();
        let _ = d.open_from(Some(b));
    });
    locked(&mut app, &old, false);
    update(&mut app, |d: &mut Dialog| {
        arm(d.background_mut(), false);
        let _ = d.close();
    });
    unlocked(&mut app, false);
}

#[test]
fn popup_reopened_under_lock_has_no_return_on_unlock() {
    let [op, a, b] = ids();
    let p = popup(buttons(&[op, a, b]).push(lock()), Some(op), Some(a));
    let menu = p.menu().id();
    let mut app = screen(p);
    check(&mut app, Some(menu), &[]);
    let old = app.a11y_snapshot();
    update(&mut app, |p: &mut MenuLayer| {
        arm(p.background_mut(), true);
        let _ = p.close();
        let _ = p.open_at("Ctx", command(), Point::ZERO, Some(b));
    });
    locked(&mut app, &old, false);
    update(&mut app, |p: &mut MenuLayer| {
        arm(p.background_mut(), false);
        let _ = p.close();
    });
    unlocked(&mut app, false);
}

fn lock_and_refocus(control: impl Widget) {
    let id = control.id();
    let mut d = Dialog::new(lock(), control);
    let _ = d.open_from(None);
    let mut app = screen(d);
    check(&mut app, Some(id), &[]);
    let old = app.a11y_snapshot();
    let before = app.focus_changes();
    update(&mut app, |d: &mut Dialog| {
        cast::<Lock>(d.background_mut()).armed = true;
    });
    locked(&mut app, &old, false);
    let after_lock = app.focus_changes();
    update(&mut app, |d: &mut Dialog| {
        cast::<Lock>(d.background_mut()).armed = false;
        let _ = d.open_from(None);
    });
    let snap = app.a11y_snapshot();
    let mut events: Vec<_> = snap.nodes.iter().skip(1).map(|n| Created(n.id)).collect();
    let role = old.node(id).unwrap().role;
    let focused = snap.nodes.iter().find(|n| n.role == role).unwrap().id;
    events.push(FocusChanged(focused));
    check(&mut app, Some(focused), &events);
    assert_eq!([after_lock, app.focus_changes()], [before + 1, before + 2]);
}

#[test]
fn lock_and_unlock_each_count_once_with_secure_modal_focus() {
    lock_and_refocus(SecureTextField::new(32));
}

#[test]
fn lock_and_unlock_each_count_once_with_plain_modal_focus() {
    lock_and_refocus(Button::new("Continue"));
}

#[test]
fn lock_during_focus_reveal_counts_only_the_published_clear() {
    const ROWS: usize = 8;
    let rows: [_; ROWS] = ids();
    let [sheet, heading] = ids();
    let armed = std::rc::Rc::new(std::cell::Cell::new(false));
    let trigger = armed.clone();
    let mut bg = Host::new(vec![Box::new(lock())]);
    bg.layout = Some(Box::new(move |h| h.child::<Lock>(0).armed = trigger.get()));
    let mut d = dialog(bg, sheet, heading, &rows);
    let _ = d.open_from(None);
    let mut app = screen(d);
    app.resize(Size::new(400.0, 220.0), 1.0);
    let old = app.a11y_snapshot();
    let before = app.focus_changes();
    armed.set(true);
    let _ = app.set_focus(rows.last().copied());
    locked(&mut app, &old, false);
    assert_eq!(app.focus_changes(), before + 1);
}
