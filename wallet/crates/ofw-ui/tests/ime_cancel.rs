//! These tests verify that the cancel of a discarded composition reaches the widget that owns the
//! composing node, even behind a modal or while the window is locked. The cancel carries no text,
//! and its effects still pass the clipboard guard. It follows the node's id onto its live id, and
//! walks to the owner by the slots of the build, so a widget that takes the owner's ids never
//! takes its cancel.

mod ime_support;
mod publisher_support;

use ime_support::{scene, shifting_scene, Cover};
use ofw_ui::{Event, NodeId};
use publisher_support::writes_clipboard;

#[test]
fn a_cancel_reaches_its_owner_behind_a_modal() {
    let mut s = scene();
    s.turn(Cover::Modal);
    let blocked = s.app.deliver_to(s.id, Event::Text("a".into())).0;
    assert!(
        !blocked.is_handled(),
        "the modal let targeted input through"
    );
    let effects = s.app.cancel_composition(s.id);
    assert!(s.heard_one_cancel(), "the owner missed the cancel");
    assert!(writes_clipboard(&effects), "a plain owner's write dropped");
}

#[test]
fn a_cancel_reaches_its_owner_while_locked_and_its_write_drops() {
    let mut s = scene();
    s.turn(Cover::Clash);
    assert!(s.app.is_locked(), "the clash published");
    let effects = s.app.cancel_composition(s.id);
    assert!(s.heard_one_cancel(), "the owner missed the cancel");
    assert!(!writes_clipboard(&effects), "a write passed the lock");
}

#[test]
fn a_cancel_for_a_node_nobody_published_reaches_no_widget() {
    let mut s = scene();
    let effects = s.app.cancel_composition(NodeId::next());
    assert!(s.heard.borrow().is_empty() && effects.is_empty());
}

#[test]
fn a_cancel_after_another_publish_under_the_lock_reaches_its_owner() {
    let mut s = scene();
    s.turn(Cover::Clash);
    let _ = s.app.update_root(|_, _| ());
    assert!(s.app.is_locked(), "the clash published");
    let _ = s.app.cancel_composition(s.id);
    assert!(s.heard_one_cancel(), "the owner missed the cancel");
}

#[test]
fn a_field_that_returns_behind_a_modal_on_a_new_id_gets_the_cancel() {
    let mut s = scene();
    s.shown.set(false);
    s.turn(Cover::Off);
    s.shown.set(true);
    s.turn(Cover::Modal);
    let _ = s.app.cancel_composition(s.id);
    assert!(s.heard_one_cancel(), "the owner missed the cancel");
}

#[test]
fn a_cancel_under_a_lock_from_a_twin_id_reaches_the_composer_and_not_the_twin() {
    let mut s = scene();
    s.turn(Cover::Twin(s.id));
    assert!(s.app.is_locked(), "two widgets on one id published");
    let _ = s.app.cancel_composition(s.id);
    assert!(s.decoy.borrow().is_empty(), "the twin took the cancel");
    assert!(s.heard_one_cancel(), "the owner missed the cancel");
}

#[test]
fn a_stray_stop_on_a_node_nobody_publishes_takes_no_cancel() {
    let mut s = scene();
    s.shown.set(false);
    s.turn(Cover::Stray(s.id));
    let _ = s.app.cancel_composition(s.id);
    assert!(
        s.decoy.borrow().is_empty(),
        "the stray stop took the cancel"
    );
}

#[test]
fn a_cancel_under_a_lock_from_a_stray_stop_on_the_field_reaches_the_composer() {
    let mut s = scene();
    s.turn(Cover::Stray(s.id));
    assert!(s.app.is_locked(), "the stray stop published");
    let _ = s.app.cancel_composition(s.id);
    assert!(
        s.decoy.borrow().is_empty(),
        "the stray stop took the cancel"
    );
    assert!(s.heard_one_cancel(), "the owner missed the cancel");
}

#[test]
fn a_cancel_under_a_duplicate_node_id_lock_reaches_the_composer_and_not_the_stranger() {
    let mut s = scene();
    s.turn(Cover::Duplicate(s.id));
    assert!(s.app.is_locked(), "the duplicate node id published");
    let effects = s.app.cancel_composition(s.id);
    assert!(
        s.decoy.borrow().is_empty(),
        "the colliding stranger took the cancel"
    );
    assert!(s.heard_one_cancel(), "the composer missed the cancel");
    assert!(!writes_clipboard(&effects), "a write passed the lock");
}

#[test]
fn a_cancel_under_a_duplicate_node_id_lock_survives_another_publish() {
    let mut s = scene();
    s.turn(Cover::Duplicate(s.id));
    let _ = s.app.update_root(|_, _| ());
    assert!(s.app.is_locked(), "the duplicate node id published");
    let _ = s.app.cancel_composition(s.id);
    assert!(
        s.decoy.borrow().is_empty(),
        "the colliding stranger took the cancel"
    );
    assert!(s.heard_one_cancel(), "the composer missed the cancel");
}

#[test]
fn a_cancel_under_a_twin_and_duplicate_lock_still_cancels_the_composer() {
    let mut s = scene();
    s.turn(Cover::TwinDuplicate(s.id));
    assert!(s.app.is_locked(), "the twin duplicate published");
    let _ = s.app.cancel_composition(s.id);
    assert!(
        s.decoy.borrow().is_empty(),
        "the twin stranger took the cancel"
    );
    assert!(s.heard_one_cancel(), "the composer missed the cancel");
}

#[test]
fn a_prepended_twin_shifting_the_composer_to_slot_1_does_not_steal_cancel() {
    let (mut s, prepend) = shifting_scene();
    prepend.set(true);
    s.turn(Cover::Twin(s.id));
    assert!(s.app.is_locked(), "the prepended twin published");
    let _ = s.app.cancel_composition(s.id);
    assert!(
        s.decoy.borrow().is_empty(),
        "the prepended twin stole the cancel"
    );
    assert!(s.heard_one_cancel(), "the shifted composer missed cancel");
}

#[test]
fn a_prepended_duplicate_of_another_type_does_not_receive_the_composers_cancel() {
    let (mut s, prepend) = shifting_scene();
    prepend.set(true);
    s.turn(Cover::TwinDuplicate(s.id));
    assert!(s.app.is_locked(), "the prepended duplicate published");
    let _ = s.app.cancel_composition(s.id);
    assert!(
        s.decoy.borrow().is_empty(),
        "the prepended widget of another type stole the cancel"
    );
}
