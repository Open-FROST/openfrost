use super::*;

fn key_event(app: &mut App, key: Key, down: bool) {
    app.handle(Event::Key {
        key,
        down,
        mods: Mods::NONE,
    });
    check(app);
}
#[test]
fn signing_and_broadcast_each_need_a_new_press() {
    for key in [Key::Space, Key::Enter] {
        let mut app = prepared();
        for next in ["Sign as 3", "Broadcast", "New payment"] {
            for _ in 0..3 {
                key_event(&mut app, key, true);
            }
            assert!(present(&app, next), "{key:?} skipped {next}");
            key_event(&mut app, key, false);
        }
    }
}
