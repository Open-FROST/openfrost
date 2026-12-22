use ofw_ui::{
    wipe_string, A11yKey, A11yValue, App, Color, Event, Key, Label, Mods, NodeIdMap, Role, Size,
    TextStyle, Theme,
};

const NAVY: u32 = 0xFF10_2F3B;
const MUTED: u32 = 0xFF3C_5560;
const CUSTOM_HEX: u32 = 0x2F6B4F;
const CUSTOM: u32 = 0xFF2F_6B4F;

fn has_pixel(canvas: &ofw_raster::Canvas, expected: u32) -> bool {
    for y in 0..canvas.height() {
        for x in 0..canvas.width() {
            if canvas.pixel(x, y) == expected {
                return true;
            }
        }
    }
    false
}

fn assert_taken_secret(mut ev: Event, expected: &[u8]) {
    let mut secret = ev.take_text().expect("text event yields a secret");
    assert_eq!(secret.as_bytes(), expected);
    let hook = secret.record_on_drop();
    drop(secret);
    let wiped = hook.lock().unwrap().take().expect("drop hook ran");
    assert_eq!(wiped.len, 0);
    assert_eq!(wiped.bytes, vec![0; expected.len()]);
    match ev {
        Event::Text(s) | Event::Paste(s) | Event::ImeCommit(s) => {
            assert!(s.is_empty());
            assert_eq!(s.capacity(), 0);
        }
        other => panic!("unexpected variant {other:?}"),
    }
}

#[test]
fn event_take_text_moves_into_secret_and_wipes_event() {
    let mut raw = String::from("secret-buffer");
    wipe_string(&mut raw);
    assert!(raw.is_empty());
    assert_eq!(raw.capacity(), 0);

    assert_taken_secret(Event::Text("typed".into()), b"typed");
    assert_taken_secret(Event::Paste("pasted".into()), b"pasted");
    assert_taken_secret(Event::ImeCommit("committed".into()), b"committed");

    let mut key = Event::Key {
        key: Key::Enter,
        mods: Mods::NONE,
        down: true,
    };
    assert!(key.take_text().is_none());
}

#[test]
fn event_wipe_text_clears_ime_preedit_and_replace() {
    let mut preedit = Event::ImePreedit {
        text: "nihon".into(),
        caret: 5,
    };
    assert!(preedit.take_text().is_none());
    preedit.wipe_text();
    assert_eq!(
        preedit,
        Event::ImePreedit {
            text: String::new(),
            caret: 0
        }
    );

    let mut replace = Event::ImeReplace {
        range: (1, 3),
        text: "abc".into(),
    };
    assert!(replace.take_text().is_none());
    replace.wipe_text();
    assert_eq!(
        replace,
        Event::ImeReplace {
            range: (1, 3),
            text: String::new()
        }
    );
}

#[test]
fn event_wipe_text_clears_typed_key_payloads() {
    let typed = |key| Event::Key {
        key,
        mods: Mods {
            shift: true,
            ..Mods::NONE
        },
        down: true,
    };
    let wiped = Event::Key {
        key: Key::Char('\0'),
        mods: Mods::NONE,
        down: true,
    };
    // The character and the Shift that cased it are the keystroke; the string marker is separate.
    for key in [Key::Char('q'), Key::Space] {
        let mut ev = typed(key);
        ev.wipe_text();
        assert_eq!(ev, wiped, "{key:?}");
    }
    let mut named = typed(Key::Backspace);
    named.wipe_text();
    assert_eq!(
        named,
        typed(Key::Backspace),
        "a named key carries no typed text"
    );
}

#[test]
fn label_styles_colors_and_text_updates() {
    let mut ids = NodeIdMap::new();
    let id = ids.id_for_key(A11yKey::widget("title"));
    let mut label = Label::new("Balance").with_id(id).style(TextStyle::Strong);
    assert_eq!(label.text(), "Balance");
    label.set_text("Confirmed");
    assert_eq!(label.text(), "Confirmed");

    let mut app = App::with_id_map(Box::new(label), Theme::light(), ids);
    app.resize(Size::new(200.0, 40.0), 1.0);
    assert!(has_pixel(app.render(), NAVY));

    let muted = Label::new("Fee rate").muted().style(TextStyle::Small);
    let mut app = App::new(Box::new(muted), Theme::light());
    app.resize(Size::new(200.0, 40.0), 1.0);
    assert!(has_pixel(app.render(), MUTED));

    let custom = Label::new("Signed").color(Color::hex(CUSTOM_HEX));
    let mut app = App::new(Box::new(custom), Theme::light());
    app.resize(Size::new(200.0, 40.0), 1.0);
    assert!(has_pixel(app.render(), CUSTOM));
}

#[test]
fn label_sanitizes_hostile_bidi_and_keeps_full_a11y_value_when_ellipsized() {
    let mut ids = NodeIdMap::new();
    let id = ids.id_for_key(A11yKey::widget("hostile"));
    let raw = "bc1q\u{202E}evil\nline2-very-long-address-tail-0123456789";
    let label = Label::new(raw).with_id(id);
    let mut app = App::with_id_map(Box::new(label), Theme::light(), ids);
    app.resize(Size::new(60.0, 32.0), 1.0);

    let snap = app.a11y_snapshot();
    snap.validate().expect("label snapshot must validate");
    let node = snap.node(id).expect("label node present");
    assert_eq!(node.role, Role::Text);
    assert!(node.name.is_empty());
    let expected = raw
        .replace('\u{202E}', "[U+202E RLO]")
        .replace('\n', "[LF]");
    assert!(!expected.contains('\u{202E}'));
    assert!(!expected.contains('\n'));
    assert!(matches!(&node.value, Some(A11yValue::Text(text)) if text == &expected));
    assert!(node.bounds.w <= 60.0);

    // Painting inside a narrow viewport clips and ellipsizes without panicking.
    assert!(has_pixel(app.render(), NAVY));
}

#[test]
fn decorative_label_emits_no_a11y_node() {
    let mut ids = NodeIdMap::new();
    let id = ids.id_for_key(A11yKey::widget("deco"));
    let label = Label::new("•").with_id(id).decorative(true);
    let mut app = App::with_id_map(Box::new(label), Theme::light(), ids);
    app.resize(Size::new(60.0, 32.0), 1.0);

    let snap = app.a11y_snapshot();
    snap.validate().expect("decorative snapshot validates");
    assert!(snap.node(id).is_none());
    assert!(has_pixel(app.render(), NAVY));
}
