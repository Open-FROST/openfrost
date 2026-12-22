use super::*;
fn start(section: &str) -> App {
    let mut app = wallet(fixtures::normal());
    app.resize(MIN_SIZE, 1.);
    activate(&mut app, Role::Button, "Settings");
    activate(&mut app, Role::Button, section);
    app
}
#[test]
fn sections() {
    for name in ["Backend", "Wallet", "Unlock", "Display", "About"] {
        assert_png(
            &mut start(name),
            &format!("settings-{}", name.to_ascii_lowercase()),
            MIN_SIZE,
        );
    }
}
#[test]
fn export_warning() {
    for (name, tag) in [
        ("Export wallet card", "card"),
        ("Export descriptor", "descriptor"),
    ] {
        let mut app = start("Wallet");
        activate(&mut app, Role::Button, name);
        assert_png(&mut app, &format!("settings-{tag}-warning"), MIN_SIZE);
    }
}
#[test]
fn import_refusals() {
    let mut app = start("Wallet");
    activate(&mut app, Role::Button, "Import labels");
    let input = format!(
        "{{\"type\":\"tx\",\"ref\":\"{:064x}\",\"label\":\"Demo\"}}\nno\n{{\"type\":\"future\"}}",
        1
    );
    app.handle(Event::Paste(input));
    activate(&mut app, Role::Button, "Preview import");
    assert_png(&mut app, "settings-refusals", MIN_SIZE);
}

#[test]
fn electrum_and_pin() {
    let mut w = fixtures::normal();
    w.sync.backend = "Electrum".into();
    w.settings.backend = fixtures::hostile().settings.backend;
    let mut app = wallet(w);
    app.resize(MIN_SIZE, 1.);
    for name in ["Settings", "Backend"] {
        activate(&mut app, Role::Button, name);
    }
    assert_png(&mut app, "settings-electrum", MIN_SIZE);
    activate(&mut app, Role::Button, "Saved pin");
    assert_png(&mut app, "settings-pin", MIN_SIZE);
}
