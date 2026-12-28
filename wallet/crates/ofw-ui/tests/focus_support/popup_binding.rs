//! A review can reuse every node id from the previous transaction.

use super::*;

fn review() -> (App, NodeId) {
    let [sheet, heading, approve] = ids();
    let mut d = dialog(lock(), sheet, heading, &[approve]).focus_heading_first(true);
    let _ = d.open_from(None);
    let mut app = screen(MenuLayer::new(d));
    check(&mut app, Some(heading), &[]);
    assert!(app.set_focus(Some(approve)).0);
    check(
        &mut app,
        Some(approve),
        &[StateChanged(heading), FocusChanged(approve)],
    );
    (app, approve)
}

fn open(p: &mut MenuLayer, approve: NodeId) {
    let _ = p.open_at_with_focus("Ctx", command(), Point::ZERO, Some(approve), Some(approve));
}

fn replace(p: &mut MenuLayer, approve: NodeId) {
    cast::<Dialog>(p.background_mut()).set_content(buttons(&[approve]));
}

fn dismiss(app: &mut App, replaced: bool) {
    let snap = app.a11y_snapshot();
    let role = |role| snap.nodes.iter().find(|n| n.role == role).unwrap().id;
    let menu = role(Role::Menu);
    let item = named(app, "Run");
    let review = [role(Role::Dialog), role(Role::Heading), role(Role::Button)];
    let target = if replaced { review[1] } else { review[2] };
    check(app, Some(menu), &[]);
    assert_eq!(press(app, Key::Escape), Handled::Yes);
    check(app, Some(target), &closed(menu, item, &review, target));
}

#[test]
fn popup_opened_as_the_review_changes_cannot_return_to_the_new_approval() {
    for replaced in [false, true] {
        let (mut app, approve) = review();
        update(&mut app, |p: &mut MenuLayer| {
            open(p, approve);
            if replaced {
                replace(p, approve);
            }
        });
        let _ = app.take_a11y_events();
        dismiss(&mut app, replaced);
    }
}

fn set_lock(p: &mut MenuLayer, armed: bool) {
    let d = cast::<Dialog>(p.background_mut());
    cast::<Lock>(d.background_mut()).armed = armed;
}

#[test]
fn popup_opened_under_lock_keeps_the_pre_lock_review() {
    for release in [false, true] {
        let (mut app, approve) = review();
        let old = app.a11y_snapshot();
        update(&mut app, |p: &mut MenuLayer| {
            open(p, approve);
            replace(p, approve);
            set_lock(p, true);
        });
        assert!(app.is_locked());
        let gone: Vec<_> = old.nodes.iter().skip(1).map(|n| n.id).collect();
        let mut events: Vec<_> = gone.iter().copied().map(Destroyed).collect();
        events.push(FocusChanged(old.root));
        check(&mut app, None, &events);
        if release {
            app.release_destroyed_a11y(&gone);
        }
        update(&mut app, |p| set_lock(p, false));
        let _ = app.take_a11y_events();
        dismiss(&mut app, true);
    }
}

#[test]
fn replacing_the_hosted_menu_preserves_the_review_binding() {
    for replaced in [false, true] {
        let (mut app, approve) = review();
        update(&mut app, |p| open(p, approve));
        let old = named(&app, "Ctx");
        let item = named(&app, "Run");
        let _ = app.take_a11y_events();
        if replaced {
            update(&mut app, |p| replace(p, approve));
        }
        check(&mut app, Some(old), &[]);
        update(&mut app, |p: &mut MenuLayer| {
            *p.menu_mut() = Menu::new("New", command());
        });
        let menu = named(&app, "New");
        assert_ne!(menu, old);
        let new = named(&app, "Run");
        let mut events = vec![Destroyed(old), Destroyed(item), Created(menu), Created(new)];
        events.push(FocusChanged(menu));
        events.push(ActiveDescendantChanged {
            container: menu,
            active: Some(new),
        });
        check(&mut app, Some(menu), &events);
        dismiss(&mut app, replaced);
    }
}

#[test]
fn renaming_the_same_return_through_a_live_alias_keeps_the_first_review() {
    let (mut app, approve) = review();
    update(&mut app, |p| open(p, approve));
    update(&mut app, |p| replace(p, approve));
    update(&mut app, |p| set_lock(p, true));
    assert!(app.is_locked());
    update(&mut app, |p| set_lock(p, false));
    let live = named(&app, "Choice 0");
    assert_ne!(approve, live);
    update(&mut app, |p| open(p, live));
    let _ = app.take_a11y_events();
    dismiss(&mut app, true);
}

#[test]
fn naming_the_implicit_stop_keeps_the_first_review() {
    for replaced in [false, true] {
        let (mut app, approve) = review();
        update(&mut app, |p: &mut MenuLayer| {
            let _ = p.open_at("Ctx", command(), Point::ZERO, Some(approve));
        });
        if replaced {
            update(&mut app, |p| replace(p, approve));
        }
        update(&mut app, |p| open(p, approve));
        let _ = app.take_a11y_events();
        dismiss(&mut app, replaced);
    }
}

#[test]
fn naming_a_different_stop_binds_to_the_current_review() {
    let (mut app, approve) = review();
    update(&mut app, |p| open(p, approve));
    let [other] = ids();
    update(&mut app, |p| replace(p, other));
    update(&mut app, |p: &mut MenuLayer| {
        *p.menu_mut() = Menu::new("New", command());
        open(p, other);
    });
    let _ = app.take_a11y_events();
    dismiss(&mut app, false);
}

#[test]
fn a_different_sheet_cannot_inherit_the_published_approval_stop() {
    let (mut app, approve) = review();
    let [new_sheet, title] = ids();
    update(&mut app, |p: &mut MenuLayer| {
        open(p, approve);
        let mut next = dialog(lock(), new_sheet, title, &[approve]).focus_heading_first(true);
        let _ = next.open_from(None);
        *cast::<Dialog>(p.background_mut()) = next;
    });
    let _ = app.take_a11y_events();
    dismiss(&mut app, true);
}
