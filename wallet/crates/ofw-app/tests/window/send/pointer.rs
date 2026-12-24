use super::*;
use ofw_mac::secure::SecureInputState;
use ofw_mac::text_input::{drive_set_marked_text, sync_focus_state, ImeState, Utf16Range};
use ofw_ui::{MouseButton, Point};

const AMOUNT: &str = "Amount 1 in sats";

fn composing() -> (App, ImeState, NodeId) {
    let mut app = start(1.);
    open(&mut app, "Fill example");
    let id = node(&app, Role::TextField, AMOUNT).id;
    act(&mut app, id, A11yAction::Focus);
    let mut ime = ImeState::new();
    let selection = Utf16Range::new(4, 0);
    let old = Utf16Range::new(0, 5);
    drive_set_marked_text(&mut app, &mut ime, "5000".into(), selection, old);
    assert_eq!(ime.marked_text(), Some("5000"));
    (app, ime, id)
}

fn click(app: &mut App, ime: &mut ImeState, target: A11yNode) -> bool {
    let at = target.bounds.origin().offset(4., 4.);
    assert!(target.clip.is_none_or(|clip| clip.contains(at)));
    press_with(app, ime, at, MouseButton::Left)
}

fn press_with(app: &mut App, ime: &mut ImeState, at: Point, button: MouseButton) -> bool {
    let mods = Mods::NONE;
    let mut effects = app.handle(Event::MouseDown {
        at,
        button,
        mods,
        clicks: 1,
    });
    let mut secure = SecureInputState::new();
    let cancelled = sync_focus_state(app, ime, &mut secure, &mut effects);
    let mut effects = app.handle(Event::MouseUp { at, button, mods });
    sync_focus_state(app, ime, &mut secure, &mut effects);
    check(app);
    cancelled
}

#[test]
fn a_mouse_press_on_review_cannot_cancel_the_mark_and_review_the_old_amount() {
    let (mut app, mut ime, id) = composing();
    let review = node(&app, Role::Button, "Review");
    let cancelled = click(&mut app, &mut ime, review);
    assert!(
        !present(&app, "Transaction diagram"),
        "reviewed after mouse-up"
    );
    assert!(!cancelled);
    assert_eq!(ime.marked_text(), Some("5000"));
    assert_eq!(app.focus(), Some(id));
    assert!(text(&app, "Finish editing the field first."));
    let amount = node(&app, Role::TextField, AMOUNT).text.unwrap();
    assert_eq!(amount.value, "5000");
    assert!(amount.marked_range.is_some());
}

#[test]
fn a_mouse_press_can_still_cancel_or_change_fields() {
    let (mut app, mut ime, _) = composing();
    let address = node(&app, Role::TextField, "Address 1");
    let id = address.id;
    assert!(click(&mut app, &mut ime, address));
    assert_eq!(app.focus(), Some(id));
    assert!(!text(&app, "Finish editing the field first."));
    let (mut app, mut ime, _) = composing();
    let cancel = node(&app, Role::Button, "Cancel draft");
    assert!(click(&mut app, &mut ime, cancel));
    assert_eq!(node(&app, Role::TextField, AMOUNT).text.unwrap().value, "");
}

fn refused(app: &App, field: &str) {
    assert!(text(app, "Finish editing the field first."));
    let n = node(app, Role::TextField, field);
    assert_eq!(app.focus(), Some(n.id));
    assert!(n.text.unwrap().marked_range.is_some());
}

fn compose_mark(app: &mut App, field: &str) -> ImeState {
    let id = node(app, Role::TextField, field).id;
    act(app, id, A11yAction::Focus);
    let mut ime = ImeState::new();
    let none = Utf16Range::NOT_FOUND;
    drive_set_marked_text(app, &mut ime, "7".into(), Utf16Range::new(1, 0), none);
    ime
}

fn click_name(app: &mut App, field: &str, name: &str) {
    let id = node(app, Role::Button, name).id;
    let mut ime = compose_mark(app, field);
    let here = node(app, Role::Button, name);
    assert!(!click(app, &mut ime, here));
    refused(app, field);
    assert_eq!(node(app, Role::Button, name).id, id);
}

fn two_drafts() -> App {
    let mut app = start(1.);
    app.resize(ofw_ui::Size::new(1000., 1400.), 1.);
    for name in ["Fill example", "Review", "Save draft", "Fill example"] {
        open(&mut app, name);
    }
    app
}

#[test]
fn every_command_on_the_form_refuses_a_mouse_press_during_a_mark() {
    for name in [
        "Fill example",
        "Send max",
        "Coin control",
        "Review",
        "Add recipient",
        "Resume draft 1",
    ] {
        click_name(&mut two_drafts(), AMOUNT, name);
    }
}

#[test]
fn every_command_on_the_review_refuses_a_mouse_press_during_a_mark() {
    for name in [
        "Payment details",
        "Choose signers",
        "Edit payment",
        "Save draft",
    ] {
        let mut app = two_drafts();
        open(&mut app, "Review");
        open(&mut app, "Continue");
        click_name(&mut app, "Transaction label", name);
    }
}

#[test]
fn only_the_left_button_is_a_press() {
    let (mut app, mut ime, id) = composing();
    let at = node(&app, Role::Button, "Review")
        .bounds
        .origin()
        .offset(4., 4.);
    assert!(!press_with(&mut app, &mut ime, at, MouseButton::Right));
    assert!(!text(&app, "Finish editing the field first."));
    assert_eq!(app.focus(), Some(id));
    assert_eq!(ime.marked_text(), Some("5000"));
}

#[test]
fn keyboard_focus_and_accessibility_presses_still_reach_a_guarded_button() {
    let (mut app, _, _) = composing();
    open(&mut app, "Review");
    refused(&app, AMOUNT);
    super::composition::cancel(&mut app);
    reach(&mut app, "Review");
    press(&mut app, Key::Space);
    assert!(present(&app, "Transaction diagram"));
}
