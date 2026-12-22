use super::*;

#[test]
fn recipient_and_change_read_in_groups_with_the_exact_text() {
    for scale in [1., 2.] {
        let mut app = start(scale);
        open(&mut app, "Fill example");
        open(&mut app, "Review");
        let addresses: Vec<_> = app
            .a11y_snapshot()
            .nodes
            .into_iter()
            .filter(|n| n.name == "Address")
            .filter_map(|n| match n.value {
                Some(A11yValue::Text(s)) => Some(s),
                _ => None,
            })
            .collect();
        assert_eq!(addresses.len(), 2);
        open(&mut app, "Payment details");
        for (i, address) in addresses.iter().enumerate() {
            open(&mut app, &format!("Address {}", i + 1));
            check_address(&mut app, address);
            open(&mut app, "Done");
        }
    }
}
fn check_address(app: &mut App, expected: &str) {
    let id = node(app, Role::Button, "Read as character groups").id;
    let info = node(app, Role::Text, "Address").text.unwrap();
    assert_eq!(info.value, expected);
    assert_eq!(info.char_bounds.len(), expected.len());
    let groups = expected
        .as_bytes()
        .chunks(4)
        .map(|s| std::str::from_utf8(s).unwrap())
        .collect::<Vec<_>>()
        .join(" ");
    let (_, effects) = app.perform_a11y(id, A11yAction::Press, None);
    assert!(effects
        .iter()
        .any(|e| matches!(e,ofw_ui::AppEffect::Announce(a) if a.text==groups)));
    open(app, "Code points");
    open(app, "Sanitized text");
}
#[test]
fn arrows_move_by_slot_without_toggling_the_signer() {
    let mut app = example();
    fill(&mut app, "Transaction label", "Lunch");
    open(&mut app, "Choose signers");
    for (key, slot) in [(Key::Down, 2), (Key::Down, 3), (Key::Up, 2)] {
        press(&mut app, key);
        let n = node(&app, Role::CheckBox, &format!("Select Signer {slot}"));
        assert_eq!(app.focus(), Some(n.id));
        assert!(!n.states.contains(States::CHECKED));
        let clip = n.clip.unwrap();
        assert!(n.bounds.y >= clip.y && n.bounds.bottom() <= clip.bottom());
    }
    press(&mut app, Key::Space);
    assert!(node(&app, Role::CheckBox, "Select Signer 2")
        .states
        .contains(States::CHECKED));
}
