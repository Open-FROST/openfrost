//! These tests verify `NSTextInputClient` focus ownership, replacements, geometry and keys.

use ofw_mac::text_input::{
    character_index_from_snapshot, first_rect_from_snapshot, marked_range_from_snapshot,
    selected_range_from_snapshot, ImeState, Utf16Range, NS_NOT_FOUND,
};
use ofw_ui::{
    A11yAction, A11yBuilder, A11yNode, A11yResult, A11ySnapshot, A11yValue, App, Column, Event,
    EventCx, Handled, Key, LayoutCx, Mods, NodeId, PaintCx, Point, Rect, Role, Size, States,
    TextInfo, Theme, Widget,
};

struct DocField {
    id: NodeId,
    info: Option<TextInfo>,
}

impl Widget for DocField {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        Size::new(200.0, 48.0)
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, _cx: &mut EventCx, _ev: &Event) -> Handled {
        Handled::No
    }
    fn focusable(&self) -> bool {
        true
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut node = A11yNode::new(
            self.id,
            Role::TextField,
            "Field",
            b.bounds(Size::new(200.0, 48.0)),
        );
        node.states = States::FOCUSABLE | States::EDITABLE;
        node.text = self.info.clone();
        Some(b.add_leaf(node))
    }
    fn perform_a11y(&mut self, _id: NodeId, _a: A11yAction, _v: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}

fn snap_with(info: Option<TextInfo>) -> (A11ySnapshot, NodeId) {
    let id = NodeId::next();
    let mut app = App::new(
        Box::new(Column::new().push(DocField { id, info })),
        Theme::light(),
    );
    app.resize(Size::new(300.0, 120.0), 1.0);
    assert!(app.set_focus(Some(id)).0);
    (app.a11y_snapshot(), id)
}

fn text_snap(
    value: &str,
    caret: usize,
    marked: Option<(usize, usize)>,
    bounds: Vec<Rect>,
) -> A11ySnapshot {
    snap_with(Some(TextInfo {
        value: value.into(),
        selection: (0, 0),
        caret,
        marked_range: marked,
        attributes: Vec::new(),
        char_bounds: bounds,
    }))
    .0
}

fn mark_ni(ime: &mut ImeState, snap: &A11ySnapshot) {
    let _ = ime.set_marked_text(
        snap,
        "ni".into(),
        Utf16Range::new(2, 0),
        Utf16Range::NOT_FOUND,
    );
}

#[test]
fn focus_change_drops_composition_and_sends_nothing_to_new_node() {
    let (snap_a, id_a) = snap_with(Some(TextInfo::default()));
    let (snap_b, _id_b) = snap_with(Some(TextInfo::default()));
    let mut ime = ImeState::new();
    mark_ni(&mut ime, &snap_a);
    assert!(ime
        .insert_text(&snap_b, "你".into(), Utf16Range::NOT_FOUND)
        .is_empty());
    assert!(!ime.has_marked_text());
    assert_eq!(ime.sync_snapshot(&snap_b).and_then(|d| d.owner), Some(id_a));
    assert!(ime.sync_snapshot(&snap_b).is_none());

    mark_ni(&mut ime, &snap_a);
    let hao = ime.set_marked_text(
        &snap_b,
        "hao".into(),
        Utf16Range::new(3, 0),
        Utf16Range::NOT_FOUND,
    );
    assert!(hao.is_empty() && !ime.has_marked_text());
    assert_eq!(ime.sync_snapshot(&snap_b).and_then(|d| d.owner), Some(id_a));

    mark_ni(&mut ime, &snap_a);
    assert!(ime.unmark_text(&snap_b).is_empty());
    assert_eq!(ime.take_composition().and_then(|d| d.owner), Some(id_a));
}

#[test]
fn begin_key_down_resets_stale_pending_insert() {
    let snap = text_snap("", 0, None, Vec::new());
    let mut ime = ImeState::new();
    // Simulate an interrupted keyDown: leaving `in_key_down` set with stale pending text.
    ime.begin_key_down(snap.focus);
    let _ = ime.insert_text(&snap, "stale".into(), Utf16Range::NOT_FOUND);

    ime.begin_key_down(snap.focus);
    let tab = Event::Key {
        key: Key::Tab,
        mods: Mods::NONE,
        down: true,
    };
    assert_eq!(ime.finish_key_down(Some(tab.clone())), vec![tab]);
}

#[test]
fn preedit_then_commit_in_one_key_event_keeps_order() {
    let snap = text_snap("", 0, None, Vec::new());
    let mut ime = ImeState::new();
    ime.begin_key_down(snap.focus);
    let mut out = ime.set_marked_text(
        &snap,
        "n".into(),
        Utf16Range::new(1, 0),
        Utf16Range::NOT_FOUND,
    );
    out.extend(ime.insert_text(&snap, "你".into(), Utf16Range::NOT_FOUND));
    let key = Event::Key {
        key: Key::Char('n'),
        mods: Mods::NONE,
        down: true,
    };
    out.extend(ime.finish_key_down(Some(key)));
    assert_eq!(
        out,
        vec![
            Event::ImePreedit {
                text: "n".into(),
                caret: 1
            },
            Event::ImeCommit("你".into()),
        ]
    );
}

#[test]
fn replacement_range_emits_ime_replace_clamps_and_skips_missing_text() {
    let snap = text_snap("teh", 3, None, Vec::new());
    let mut ime = ImeState::new();
    assert_eq!(
        ime.insert_text(&snap, "the".into(), Utf16Range::new(0, 3)),
        vec![Event::ImeReplace {
            range: (0, 3),
            text: "the".into()
        }]
    );
    assert_eq!(
        ime.insert_text(&snap, "!".into(), Utf16Range::new(1, 99)),
        vec![Event::ImeReplace {
            range: (1, 3),
            text: "!".into()
        }]
    );

    let (no_text_snap, _) = snap_with(None);
    assert!(ime
        .insert_text(&no_text_snap, "the".into(), Utf16Range::new(0, 3))
        .is_empty());
}

#[test]
fn a_mark_with_a_range_is_one_provisional_edit() {
    let snap = text_snap("e", 1, None, Vec::new());
    let mut ime = ImeState::new();
    assert_eq!(
        ime.set_marked_text(
            &snap,
            "é".into(),
            Utf16Range::new(1, 0),
            Utf16Range::new(0, 1)
        ),
        vec![Event::ImePreeditRange {
            range: Some((0, 1)),
            text: "é".into(),
            selection: (1, 1),
        }]
    );
}

#[test]
fn first_rect_accepts_zero_width_caret_clamps_actual_and_uses_first_line() {
    let bounds = vec![
        Rect::new(10.0, 20.0, 8.0, 16.0),
        Rect::new(18.0, 20.0, 8.0, 16.0),
        Rect::new(10.0, 38.0, 8.0, 16.0),
        Rect::new(18.0, 38.0, 8.0, 16.0),
    ];
    let snap = text_snap("abcd", 1, None, bounds);
    assert_eq!(
        first_rect_from_snapshot(&snap, Utf16Range::new(1, 0)),
        (Rect::new(18.0, 20.0, 0.0, 16.0), Utf16Range::new(1, 0))
    );
    assert_eq!(
        first_rect_from_snapshot(&snap, Utf16Range::new(2, 50)),
        (Rect::new(10.0, 38.0, 16.0, 16.0), Utf16Range::new(2, 2))
    );
    assert_eq!(
        first_rect_from_snapshot(&snap, Utf16Range::new(0, 4)),
        (Rect::new(10.0, 20.0, 16.0, 16.0), Utf16Range::new(0, 2))
    );
}

#[test]
fn character_index_hit_tests_bounds_in_utf16_or_returns_not_found() {
    let bounds = vec![
        Rect::new(10.0, 20.0, 8.0, 16.0),
        Rect::new(18.0, 20.0, 14.0, 16.0),
        Rect::new(32.0, 20.0, 14.0, 16.0),
    ];
    let snap = text_snap("a😀你", 2, Some((2, 3)), bounds);
    for (x, want) in [(12.0, 0), (20.0, 1), (35.0, 3), (4.0, NS_NOT_FOUND)] {
        assert_eq!(
            character_index_from_snapshot(&snap, Point::new(x, 24.0)),
            want
        );
    }
    assert_eq!(selected_range_from_snapshot(&snap), Utf16Range::new(3, 0));
}

#[test]
fn without_published_text_selected_is_not_found_and_marked_falls_back_to_zero() {
    let (no_text, _) = snap_with(None);
    let mut ime = ImeState::new();
    assert_eq!(
        marked_range_from_snapshot(&no_text, &ime),
        Utf16Range::NOT_FOUND
    );
    mark_ni(&mut ime, &no_text);
    assert!(ime.has_marked_text());
    assert_eq!(
        selected_range_from_snapshot(&no_text),
        Utf16Range::NOT_FOUND
    );
    assert_eq!(
        marked_range_from_snapshot(&no_text, &ime),
        Utf16Range::new(0, 2)
    );
}

#[test]
fn embedded_nul_is_kept_and_shift_f6_types_nothing() {
    let snap = text_snap("", 0, None, Vec::new());
    let mut ime = ImeState::new();
    assert_eq!(
        ime.insert_text(&snap, "a\0b".into(), Utf16Range::NOT_FOUND),
        vec![Event::Text("a\0b".into())]
    );

    let shift_f6 = Event::Key {
        key: Key::F6,
        mods: Mods {
            shift: true,
            ..Mods::NONE
        },
        down: true,
    };
    ime.begin_key_down(snap.focus);
    assert!(ime
        .insert_text(&snap, "\u{F709}".into(), Utf16Range::NOT_FOUND)
        .is_empty());
    assert_eq!(ime.finish_key_down(Some(shift_f6.clone())), vec![shift_f6]);
}
