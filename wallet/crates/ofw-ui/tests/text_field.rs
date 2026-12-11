use std::cell::RefCell;
use std::rc::Rc;

use ofw_ui::{
    A11yAction, A11yBuilder, A11yKey, A11yResult, A11yValue, App, AppEffect, Event, EventCx,
    Handled, Key, LayoutCx, Mods, MouseButton, NodeId, NodeIdMap, PaintCx, Point, Rect, Size,
    TextField, Theme, Widget,
};

const CMD: Mods = Mods {
    shift: false,
    ctrl: false,
    alt: false,
    cmd: true,
};
const SHIFT: Mods = Mods {
    shift: true,
    ctrl: false,
    alt: false,
    cmd: false,
};
const ALT: Mods = Mods {
    shift: false,
    ctrl: false,
    alt: true,
    cmd: false,
};

fn key(key: Key, mods: Mods) -> Event {
    Event::Key {
        key,
        mods,
        down: true,
    }
}

fn click(x: f32, y: f32, clicks: u8) -> Event {
    Event::MouseDown {
        at: Point::new(x, y),
        button: MouseButton::Left,
        mods: Mods::NONE,
        clicks,
    }
}

fn make_field_app(field: TextField, id: NodeId, ids: NodeIdMap) -> App {
    let mut app = App::with_id_map(Box::new(field), Theme::light(), ids);
    app.resize(Size::new(260.0, 60.0), 1.0);
    let _ = app.set_focus(Some(id));
    app
}

fn field_ref(app: &App) -> &TextField {
    (app.root() as &dyn std::any::Any)
        .downcast_ref::<TextField>()
        .expect("root is TextField")
}

#[test]
fn typing_shift_left_replace_and_plain_char_key_passthrough() {
    let seen = Rc::new(RefCell::new(Vec::<String>::new()));
    let s = seen.clone();
    let mut ids = NodeIdMap::new();
    let id = ids.id_for_key(A11yKey::widget("memo"));
    let field = TextField::new()
        .with_id(id)
        .with_name("Memo")
        .on_change(move |v| s.borrow_mut().push(v.to_string()));
    let mut app = make_field_app(field, id, ids);

    // Plain Key::Char and Key::Space must return Handled::No so Event::Text arrives.
    assert_eq!(
        app.handle_event(key(Key::Char('a'), Mods::NONE)).0,
        Handled::No
    );
    assert_eq!(app.handle_event(key(Key::Space, Mods::NONE)).0, Handled::No);

    app.handle(Event::Text("abc".into()));
    app.handle(key(Key::Left, SHIFT));
    app.handle(key(Key::Left, SHIFT));
    app.handle(Event::Text("Z".into()));
    assert_eq!(field_ref(&app).value(), "aZ");
    assert_eq!(*seen.borrow(), vec!["abc".to_string(), "aZ".to_string()]);
}

#[test]
fn word_jumps_home_end_and_backspace_delete() {
    let mut ids = NodeIdMap::new();
    let id = ids.id_for_key(A11yKey::widget("words"));
    let field = TextField::new()
        .with_id(id)
        .with_name("Notes")
        .with_value("alpha beta gamma");
    let mut app = make_field_app(field, id, ids);

    app.handle(key(Key::Home, Mods::NONE));
    assert_eq!(field_ref(&app).caret(), 0);
    app.handle(key(Key::Right, ALT));
    assert_eq!(field_ref(&app).caret(), 5);
    app.handle(key(Key::Right, ALT));
    assert_eq!(field_ref(&app).caret(), 10);
    app.handle(key(Key::Left, ALT));
    assert_eq!(field_ref(&app).caret(), 6);

    app.handle(key(Key::End, Mods::NONE));
    app.handle(key(Key::Backspace, Mods::NONE));
    assert_eq!(field_ref(&app).value(), "alpha beta gamm");
    app.handle(key(Key::Home, Mods::NONE));
    app.handle(key(Key::Delete, Mods::NONE));
    assert_eq!(field_ref(&app).value(), "lpha beta gamm");
}

#[test]
fn double_triple_click_and_drag_select_text() {
    let mut ids = NodeIdMap::new();
    let id = ids.id_for_key(A11yKey::widget("mouse"));
    let field = TextField::new()
        .with_id(id)
        .with_name("Label")
        .width(220.0)
        .with_value("hello world");
    let mut app = make_field_app(field, id, ids);

    // Double-click inside first word selects "hello".
    app.handle(click(18.0, 16.0, 2));
    assert_eq!(field_ref(&app).selection(), (0, 5));

    // Triple-click selects whole string.
    app.handle(click(18.0, 16.0, 3));
    assert_eq!(field_ref(&app).selection(), (0, 11));

    // Single click near left edge and drag right selects a non-empty prefix.
    app.handle(click(4.0, 16.0, 1));
    app.handle(Event::MouseMove {
        at: Point::new(80.0, 16.0),
        mods: Mods::NONE,
    });
    app.handle(Event::MouseUp {
        at: Point::new(80.0, 16.0),
        button: MouseButton::Left,
        mods: Mods::NONE,
    });
    let (s, e) = field_ref(&app).selection();
    assert_eq!(s, 0);
    assert!(e > 0 && e <= 11);
}

#[test]
fn max_chars_caps_typing_paste_ime_and_zero_limit() {
    let mut ids = NodeIdMap::new();
    let id = ids.id_for_key(A11yKey::widget("cap"));
    let field = TextField::new().with_id(id).with_name("Tag").max_chars(4);
    let mut app = make_field_app(field, id, ids);

    app.handle(Event::Text("ab😀cde".into()));
    assert_eq!(field_ref(&app).value(), "ab😀c");

    app.handle(Event::Paste("xyz".into()));
    assert_eq!(field_ref(&app).value(), "ab😀c");

    app.handle(key(Key::Char('a'), CMD));
    app.handle(Event::ImeCommit("123456".into()));
    assert_eq!(field_ref(&app).value(), "1234");

    // max_chars(0) never panics and keeps field empty.
    let zero = TextField::new().with_value("abc").max_chars(0);
    assert_eq!(zero.value(), "");
}

#[test]
fn clipboard_copy_cut_and_hostile_bidi_paste_preserve_raw_value() {
    let mut ids = NodeIdMap::new();
    let id = ids.id_for_key(A11yKey::widget("bidi"));
    let field = TextField::new().with_id(id).with_name("Address");
    let mut app = make_field_app(field, id, ids);

    let raw = "bc1\u{202E}xyz";
    app.handle(Event::Paste(raw.into()));
    assert_eq!(field_ref(&app).value(), raw);

    // Accessibility value and TextInfo sanitize U+202E 1:1 to lozenge.
    let snap = app.a11y_snapshot();
    snap.validate().expect("bidi snapshot validates");
    let node = snap.node(id).expect("field node");
    let safe = ofw_font::display_safe(raw, usize::MAX);
    assert_eq!(node.value, Some(A11yValue::Text(safe.clone())));
    assert_eq!(node.text.as_ref().unwrap().value, safe);

    // Cmd+A then Cmd+C copies raw value; Cmd+X cuts it.
    app.handle(key(Key::Char('a'), CMD));
    let copy_fx = app.handle(key(Key::Char('c'), CMD));
    assert!(copy_fx.contains(&AppEffect::Clipboard(raw.into())));
    let cut_fx = app.handle(key(Key::Char('x'), CMD));
    assert!(cut_fx.contains(&AppEffect::Clipboard(raw.into())));
    assert_eq!(field_ref(&app).value(), "");
}

struct DirectBypass {
    id: NodeId,
    child: TextField,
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
fn text_field_direct_event_call_rejected_by_runs_for() {
    let mut ids = NodeIdMap::new();
    let wrap_id = ids.id_for_key(A11yKey::widget("wrap"));
    let field_id = ids.id_for_key(A11yKey::widget("field"));
    let child = TextField::new().with_id(field_id).with_name("Memo");
    let root = DirectBypass { id: wrap_id, child };
    let mut app = App::with_id_map(Box::new(root), Theme::light(), ids);
    app.resize(Size::new(260.0, 60.0), 1.0);

    let (handled, _) = app.handle_event(click(20.0, 16.0, 1));
    assert_eq!(handled, Handled::No);
    assert_eq!(app.focus(), None);
}
