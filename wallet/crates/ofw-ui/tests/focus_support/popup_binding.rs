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
