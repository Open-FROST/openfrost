use super::*;
#[test]
fn review_starts_at_its_heading() {
    let app = example();
    assert_eq!(
        app.focus(),
        Some(node(&app, Role::Heading, "Review payment").id)
    );
}
#[test]
fn pick_starts_with_no_request() {
    let mut app = example();
    fill(&mut app, "Transaction label", "Lunch");
    open(&mut app, "Choose signers");
    assert!(!text(&app, "Asked over Nostr"));
}
#[test]
fn responses_leave_focus_on_the_signed_slot_and_announce_progress() {
    let mut app = prepared();
    for slot in [1, 3] {
        let id = node(&app, Role::Button, &format!("Sign as {slot}")).id;
        let (answer, effects) = app.perform_a11y(id, A11yAction::Press, None);
        assert_eq!(answer, A11yResult::Handled);
        assert!(effects.iter().any(|e|matches!(e,ofw_ui::AppEffect::Announce(a) if a.text.contains(&format!("Signer {slot} signed")) && (slot==1||a.text.contains("Ready to broadcast")))));
        let status = node(&app, Role::Text, &format!("Signed by {slot}"));
        assert_eq!(app.focus(), Some(status.id));
        assert!(!status.actions.press);
        press(&mut app, Key::Enter);
        assert_eq!(app.focus(), Some(status.id));
        press(&mut app, Key::Tab);
        let next = if slot == 1 { "Sign as 3" } else { "Broadcast" };
        assert_eq!(app.focus(), Some(node(&app, Role::Button, next).id));
    }
}
