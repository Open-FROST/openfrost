mod secret_support;

use ofw_ui::{
    A11yAction, A11yBuilder, A11yEvent, A11yKey, A11yResult, A11yValue, App, AppEffect, Event,
    EventCx, Handled, Key, LayoutCx, Mods, NodeId, NodeIdMap, PaintCx, Priority, Rect, Role,
    SecureTextField, Size, Theme, Widget,
};
use secret_support::{events_hold_secret, holds_secret};

const CMD: Mods = Mods {
    shift: false,
    ctrl: false,
    alt: false,
    cmd: true,
};

fn key(key: Key, mods: Mods) -> Event {
    Event::Key {
        key,
        mods,
        down: true,
    }
}

fn make_app(field: SecureTextField, id: NodeId, ids: NodeIdMap) -> App {
    let mut app = App::with_id_map(Box::new(field), Theme::light(), ids);
    app.resize(Size::new(260.0, 60.0), 1.0);
    let _ = app.set_focus(Some(id));
    let _ = app.take_a11y_events();
    app
}

fn sec_ref(app: &App) -> &SecureTextField {
    (app.root() as &dyn std::any::Any)
        .downcast_ref::<SecureTextField>()
        .expect("root is SecureTextField")
}

#[test]
fn typing_stores_secret_wipes_events_and_redacts_debug() {
    let mut ids = NodeIdMap::new();
    let id = ids.id_for_key(A11yKey::widget("pw"));
    let field = SecureTextField::new(32).with_id(id).with_name("Password");
    assert_eq!(format!("{field:?}"), "SecureTextField(..)");
    let mut app = make_app(field, id, ids);

    // Plain character keys stay unhandled so Event::Text arrives.
    assert_eq!(
        app.handle_event(key(Key::Char('h'), Mods::NONE)).0,
        Handled::No
    );
    assert_eq!(app.handle_event(key(Key::Space, Mods::NONE)).0, Handled::No);

    let mut ev = Event::Text("hunter2".into());
    let (handled, _) = app.handle_event_mut(&mut ev);
    assert_eq!(handled, Handled::Yes);
    assert_eq!(ev, Event::Text(String::new()));

    let sec = sec_ref(&app);
    assert_eq!(sec.len(), 7);
    assert_eq!(sec.char_count(), 7);
    assert_eq!(sec.capacity(), 32);
    assert!(!sec.is_empty());
    assert_eq!(sec.with_secret(|b| b.to_vec()), b"hunter2");
    assert_eq!(format!("{sec:?}"), "SecureTextField(..)");
}

#[test]
fn paste_refused_and_wiped_by_default_and_utf8_clamped_when_allowed() {
    let mut ids = NodeIdMap::new();
    let id = ids.id_for_key(A11yKey::widget("pw-paste"));
    let field = SecureTextField::new(5).with_id(id).with_name("PIN");
    let mut app = make_app(field, id, ids);

    let mut refused = Event::Paste("secret".into());
    let (h, _) = app.handle_event_mut(&mut refused);
    assert_eq!(h, Handled::Yes);
    assert_eq!(refused, Event::Paste(String::new()));
    assert!(sec_ref(&app).is_empty());

    // Enable paste and insert 1-byte + 4-byte emoji + 1-byte: truncates cleanly to 5 bytes.
    let mut ids2 = NodeIdMap::new();
    let id2 = ids2.id_for_key(A11yKey::widget("pw-allow"));
    let field2 = SecureTextField::new(5)
        .with_id(id2)
        .with_name("PIN")
        .allow_paste(true);
    let mut app2 = make_app(field2, id2, ids2);
    let mut paste = Event::Paste("a😀b".into());
    let (h2, _) = app2.handle_event_mut(&mut paste);
    assert_eq!(h2, Handled::Yes);
    assert_eq!(paste, Event::Paste(String::new()));
    assert_eq!(sec_ref(&app2).with_secret(|b| b.to_vec()), "a😀".as_bytes());
    assert_eq!(sec_ref(&app2).char_count(), 2);
}

#[test]
fn copy_cut_undo_and_ime_refused_without_clipboard_or_mutation() {
    let mut ids = NodeIdMap::new();
    let id = ids.id_for_key(A11yKey::widget("pw-no-clip"));
    let field = SecureTextField::new(32).with_id(id).with_name("Password");
    let mut app = make_app(field, id, ids);

    app.handle(Event::Text("hunter2".into()));
    app.handle(key(Key::Char('a'), CMD));
    for ch in ['c', 'x', 'z'] {
        let (h, fx) = app.handle_event(key(Key::Char(ch), CMD));
        assert_eq!(h, Handled::Yes);
        assert!(!fx.iter().any(|e| matches!(e, AppEffect::Clipboard(_))));
    }
    assert_eq!(sec_ref(&app).with_secret(|b| b.to_vec()), b"hunter2");

    let mut ime = Event::ImeCommit("extra".into());
    let _ = app.handle_event_mut(&mut ime);
    assert_eq!(ime, Event::ImeCommit(String::new()));
    assert_eq!(sec_ref(&app).with_secret(|b| b.to_vec()), b"hunter2");
}

#[test]
fn hidden_bullets_match_across_secrets_and_reveal_differs() {
    let render_pw = |pw: &str, reveal: bool| -> Vec<u32> {
        let mut ids = NodeIdMap::new();
        let id = ids.id_for_key(A11yKey::widget("pw"));
        let field = SecureTextField::new(32)
            .with_id(id)
            .with_name("Password")
            .reveal(reveal);
        let mut app = make_app(field, id, ids);
        app.handle(Event::Text(pw.into()));
        let _ = app.set_focus(None);
        app.render().pixels().to_vec()
    };

    assert_eq!(render_pw("hunter2", false), render_pw("zzzzzzz", false));
    assert_ne!(render_pw("hunter2", true), render_pw("zzzzzzz", true));
}

#[test]
fn a11y_hides_secret_even_when_revealed_and_reports_count_description() {
    let mut ids = NodeIdMap::new();
    let id = ids.id_for_key(A11yKey::widget("pw-a11y"));
    let field = SecureTextField::new(32)
        .with_id(id)
        .with_name("Device password")
        .reveal(true);
    let mut app = make_app(field, id, ids);

    assert_eq!(
        app.a11y_snapshot().node(id).unwrap().description.as_deref(),
        Some("0 characters")
    );
    app.handle(Event::Text("x".into()));
    assert_eq!(
        app.a11y_snapshot().node(id).unwrap().description.as_deref(),
        Some("1 character")
    );

    app.handle(Event::Text("hunter2".into()));
    let snap = app.a11y_snapshot();
    snap.validate().expect("secure snapshot validates");
    let node = snap.node(id).expect("secure node");
    assert_eq!(node.role, Role::SecureTextField);
    assert_eq!(node.value, None);
    assert_eq!(node.text, None);
    assert_eq!(node.description.as_deref(), Some("8 characters"));
    assert!(!holds_secret(&snap, "hunter2"));
    assert!(!snap.to_json().contains("hunter2"));
}

#[test]
fn read_back_custom_action_announces_polite_character_count_only() {
    let mut ids = NodeIdMap::new();
    let id = ids.id_for_key(A11yKey::widget("pw-readback"));
    let field = SecureTextField::new(32)
        .with_id(id)
        .with_name("Device password");
    let mut app = make_app(field, id, ids);

    app.handle(Event::Text("hunter2".into()));
    let (res, fx) = app.perform_a11y(id, A11yAction::Custom("read_back".into()), None);
    assert_eq!(res, A11yResult::Handled);
    let ann = fx
        .iter()
        .find_map(|e| match e {
            AppEffect::Announce(a) => Some(a),
            _ => None,
        })
        .expect("read_back emits announcement");
    assert_eq!(ann.priority, Priority::Polite);
    assert_eq!(ann.text, "Device password has 7 characters.");
    assert!(!ann.text.contains("hunter2"));
    let events = app.take_a11y_events();
    assert!(!events_hold_secret(&events, "hunter2"));
    assert!(events
        .iter()
        .any(|e| matches!(e, A11yEvent::Announcement(a) if a.text == ann.text)));
}

#[test]
fn zero_capacity_and_caret_selection_events_never_panic() {
    let mut ids = NodeIdMap::new();
    let id = ids.id_for_key(A11yKey::widget("zero"));
    let field = SecureTextField::new(0).with_id(id).with_name("Empty");
    let mut app = make_app(field, id, ids);
    let mut ev = Event::Text("abc".into());
    let _ = app.handle_event_mut(&mut ev);
    assert_eq!(ev, Event::Text(String::new()));
    assert!(sec_ref(&app).is_empty());
    let (r, _) = app.perform_a11y(id, A11yAction::SetCaret(3), None);
    assert_eq!(r, A11yResult::Handled);
    app.a11y_snapshot().validate().expect("zero-cap validates");
}

struct DirectBypass {
    id: NodeId,
    child: SecureTextField,
}

impl Widget for DirectBypass {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        self.child.layout(cx, max)
    }
    fn paint(&self, cx: &mut PaintCx) {
        cx.paint_child(Rect::new(0.0, 0.0, 220.0, 32.0), &self.child);
    }
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        self.child.event(cx, ev)
    }
    fn build_a11y(&self, builder: &mut A11yBuilder) -> Option<NodeId> {
        builder.build_child(&self.child);
        None
    }
    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        vec![&self.child]
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![&mut self.child]
    }
}

#[test]
fn secure_field_direct_event_call_rejected_by_runs_for() {
    let mut ids = NodeIdMap::new();
    let wrap_id = ids.id_for_key(A11yKey::widget("wrap"));
    let sec_id = ids.id_for_key(A11yKey::widget("sec"));
    let child = SecureTextField::new(16).with_id(sec_id).with_name("PIN");
    let root = DirectBypass { id: wrap_id, child };
    let mut app = App::with_id_map(Box::new(root), Theme::light(), ids);
    app.resize(Size::new(260.0, 60.0), 1.0);

    let (handled, _) = app.handle_event(Event::Text("1234".into()));
    assert_eq!(handled, Handled::No);
}

#[test]
fn read_back_limits_the_name_separately_and_never_speaks_the_secret() {
    let mut ids = NodeIdMap::new();
    let id = ids.id_for_key(A11yKey::widget("readback-limit"));
    let raw = "[".repeat(11);
    let field = SecureTextField::new(32).with_id(id).with_name(&raw);
    let mut app = make_app(field, id, ids);
    app.handle(Event::Text("private".into()));
    let snap = app.a11y_snapshot();
    assert_eq!(snap.node(id).unwrap().name, "[U+005B]".repeat(11));
    let action = A11yAction::Custom("read_back".into());
    let (result, effects) = app.perform_a11y(id, action, None);
    assert_eq!(result, A11yResult::Handled);
    let name = ofw_ui::sanitize_live_arg(&raw);
    let expected = ofw_ui::Announcement::polite(ofw_ui::A11yText::join(
        [name, "has 7 characters.".into()],
        " ",
    ));
    assert!(effects.contains(&AppEffect::Announce(expected.clone())));
    let events = app.take_a11y_events();
    assert!(events.contains(&A11yEvent::Announcement(expected)));
    assert!(!events_hold_secret(&events, "private"));
    assert!(!effects
        .iter()
        .any(|e| matches!(e, AppEffect::Announce(a) if a.text.contains("private"))));
}
