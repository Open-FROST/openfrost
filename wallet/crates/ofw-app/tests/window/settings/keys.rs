use super::*;

fn reach(app: &mut App, id: NodeId) {
    const TAB_LIMIT: usize = 32;
    for _ in 0..TAB_LIMIT {
        if app.focus() == Some(id) {
            return;
        }
        press(app, Key::Tab);
    }
    panic!("unreachable {id:?}")
}
fn run(app: &mut App, actions: &[&str]) {
    for name in actions {
        let id = button(app, name);
        reach(app, id);
        let snap = app.a11y_snapshot();
        let n = snap.node(id).unwrap();
        assert!(n.actions.press, "{name}");
        if let Some(clip) = n.clip {
            assert!(
                n.bounds.x >= clip.x
                    && n.bounds.right() <= clip.right()
                    && n.bounds.y >= clip.y
                    && n.bounds.bottom() <= clip.bottom(),
                "{name} {:?} {clip:?}",
                n.bounds
            );
        }
        press(app, Key::Space);
    }
}
fn start() -> App {
    let mut app = wallet(fixtures::normal());
    app.resize(MIN_SIZE, 1.);
    app.set_theme(Theme::light().with_text_scale(2.).with_reduced_motion(true));
    app.handle(Event::Key {
        key: Key::Char(','),
        mods: Mods {
            cmd: true,
            ..Mods::NONE
        },
        down: true,
    });
    press(&mut app, Key::F6);
    press(&mut app, Key::F6);
    assert_eq!(app.focus(), Some(button(&app, "Backend")));
    app
}

#[test]
fn keyboard_backend_and_display() {
    let mut app = start();
    run(
        &mut app,
        &[
            "Backend",
            "Use RPC user",
            "Use cookie",
            "Use Electrum",
            "Turn TLS off",
            "Turn TLS on",
            "Use Bitcoin Core",
        ],
    );
    for name in ["Host", "Port"] {
        let id = node(&app, Role::TextField, name).id;
        reach(&mut app, id);
        for _ in 0..4 {
            press(&mut app, Key::F6);
        }
        assert_eq!(app.focus(), Some(id));
    }
    run(
        &mut app,
        &["Check settings", "All settings", "Display", "All settings"],
    );
    let mut app = section(fixtures::hostile(), "Backend");
    run(&mut app, &["Saved pin", "Done"]);
}

#[test]
fn keyboard_wallet_and_labels() {
    let mut app = start();
    run(
        &mut app,
        &[
            "Wallet",
            "Read name",
            "Done",
            "Export wallet card",
            "Cancel",
        ],
    );
    for name in ["Export wallet card", "Export descriptor"] {
        run(&mut app, &[name, "Show text", "Done"]);
    }
    labels(app);
}
fn labels(mut app: App) {
    run(
        &mut app,
        &[
            "Export labels",
            "Next",
            "Previous",
            "Code points",
            "Sanitized text",
            "Done",
            "Import labels",
        ],
    );
    assert_eq!(app.focus(), Some(node(&app, Role::TextField, PASTE).id));
    app.handle(Event::Paste("no".into()));
    run(
        &mut app,
        &[
            "Preview import",
            "Edit text",
            "Back to wallet",
            "All settings",
        ],
    );
}

#[test]
fn keyboard_unlock_and_about() {
    let mut app = start();
    run(&mut app, &["Unlock", "Add keyslot", "Done"]);
    for n in 1..=3 {
        run(
            &mut app,
            &[
                &format!("Replace {n}"),
                "Done",
                &format!("Remove {n}"),
                "Done",
            ],
        );
    }
    run(
        &mut app,
        &[
            "All settings",
            "About",
            "Version",
            "Done",
            "MIT license",
            "Done",
            "Inter license",
            "Done",
            "All settings",
        ],
    );
}
