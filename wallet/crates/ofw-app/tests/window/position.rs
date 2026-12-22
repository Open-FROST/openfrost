use super::*;
use ofw_app::replace_snapshot;
#[test]
fn refreshing_preserves_highlight_and_current_destination_independently() {
    for (current, key, next) in [
        ("Send", Key::Down, "Receive"),
        ("Signers", Key::Down, "Settings"),
        ("Settings", Key::Up, "Signers"),
    ] {
        let mut w = fixtures::normal();
        let mut app = wallet(w.clone());
        open(&mut app, current);
        let rail = node(&app, Role::Navigation, "Wallet sections").id;
        act(&mut app, rail, A11yAction::Focus);
        press(&mut app, key);
        let target = node(&app, Role::Button, next).id;
        w.sync.height += 1;
        let _ = replace_snapshot(&mut app, w);
        assert_eq!(app.focus(), Some(rail));
        assert!(node(&app, Role::Button, current)
            .states
            .contains(States::CURRENT));
        assert_eq!(
            node(&app, Role::Navigation, "Wallet sections")
                .relations
                .active_descendant,
            Some(target)
        );
        press(&mut app, Key::Enter);
        node(&app, Role::Main, next);
    }
}
