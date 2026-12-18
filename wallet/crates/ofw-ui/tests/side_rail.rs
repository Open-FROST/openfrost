#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use ofw_ui::{
    A11yAction, A11yKey, A11yResult, App, Column, Event, Key, Mods, MouseButton, NodeId, NodeIdMap,
    Point, RailItem, Rect, Role, SetInfo, SideRail, Size, States, Theme, FOCUS_RING_WIDTH,
    FOCUS_SEPARATION_WIDTH,
};

fn key_press(key: Key) -> Event {
    Event::Key {
        key,
        mods: Mods::NONE,
        down: true,
    }
}

fn build_rail_app() -> (App, NodeId, [NodeId; 4], Rc<RefCell<Vec<usize>>>) {
    let mut ids = NodeIdMap::new();
    let rail_id = ids.id_for_key(A11yKey::widget("rail"));
    let item_ids = [
        ids.id_for_key(A11yKey::widget("rail-tx")),
        ids.id_for_key(A11yKey::widget("rail-send")),
        ids.id_for_key(A11yKey::widget("rail-disabled")),
        ids.id_for_key(A11yKey::widget("rail-settings")),
    ];
    let picked = Rc::new(RefCell::new(Vec::new()));
    let log = picked.clone();
    let rail = SideRail::new(vec![
        RailItem::new("Transactions").with_id(item_ids[0]),
        RailItem::new("Send").with_id(item_ids[1]),
        RailItem::new("Locked").with_id(item_ids[2]).enabled(false),
        RailItem::new("Settings").with_id(item_ids[3]),
    ])
    .with_id(rail_id)
    .on_select(move |_, idx, _cx| log.borrow_mut().push(idx));
    let mut app = App::with_id_map(Box::new(rail), Theme::light(), ids);
    app.resize(Size::new(220.0, 260.0), 1.0);
    (app, rail_id, item_ids, picked)
}

#[test]
fn side_rail_publishes_navigation_landmark_set_info_and_skips_disabled_on_arrows() {
    let (mut app, rail_id, ids, picked) = build_rail_app();
    assert!(!app.is_locked());
    let snap = app.a11y_snapshot();
    snap.validate().expect("rail tree validates");
    let rail = snap.node(rail_id).expect("rail node");
    assert_eq!(rail.role, Role::Navigation);
    assert_eq!(rail.relations.active_descendant, Some(ids[0]));
    assert_eq!(
        snap.node(ids[0]).unwrap().set_info,
        Some(SetInfo {
            position: 1,
            size: 4
        })
    );
    assert!(snap.node(ids[0]).unwrap().states.contains(States::CURRENT));
    assert!(snap.node(ids[2]).unwrap().states.contains(States::DISABLED));

    let _ = app.set_focus(Some(rail_id));
    app.handle(key_press(Key::Down));
    assert_eq!(app.a11y_snapshot().active_descendant, Some(ids[1]));
    app.handle(key_press(Key::Down));
    assert_eq!(app.a11y_snapshot().active_descendant, Some(ids[3]));
    app.handle(key_press(Key::Home));
    assert_eq!(app.a11y_snapshot().active_descendant, Some(ids[0]));
    app.handle(key_press(Key::End));
    assert_eq!(app.a11y_snapshot().active_descendant, Some(ids[3]));
    assert!(picked.borrow().is_empty());
}

#[test]
fn side_rail_activates_on_enter_space_click_and_a11y_press_only_for_enabled() {
    let (mut app, rail_id, ids, picked) = build_rail_app();
    let _ = app.set_focus(Some(rail_id));
    app.handle(key_press(Key::Down));
    app.handle(key_press(Key::Enter));
    assert_eq!(*picked.borrow(), vec![1]);
    assert!(app
        .a11y_snapshot()
        .node(ids[1])
        .unwrap()
        .states
        .contains(States::CURRENT));

    app.handle(key_press(Key::End));
    app.handle(key_press(Key::Space));
    assert_eq!(*picked.borrow(), vec![1, 3]);

    let (res_bad, _) = app.perform_a11y(ids[2], A11yAction::Press, None);
    assert_eq!(res_bad, A11yResult::Rejected);
    let (res_ok, _) = app.perform_a11y(ids[0], A11yAction::Press, None);
    assert_eq!(res_ok, A11yResult::Handled);
    assert_eq!(*picked.borrow(), vec![1, 3, 0]);
}

#[test]
fn side_rail_voiceover_focus_updates_active_descendant_without_selecting() {
    let (mut app, rail_id, ids, picked) = build_rail_app();
    let _ = app.set_focus(None);
    let (res, _) = app.perform_a11y(ids[3], A11yAction::Focus, None);
    assert_eq!(res, A11yResult::Handled);
    let snap = app.a11y_snapshot();
    snap.validate().expect("valid after a11y focus");
    assert_eq!(snap.focus, Some(rail_id));
    assert_eq!(snap.active_descendant, Some(ids[3]));
    assert!(picked.borrow().is_empty());
}

#[test]
fn side_rail_pointer_click_focuses_and_paints_on_rail_focus_ring() {
    let (mut app, rail_id, ids, picked) = build_rail_app();
    let item1_bounds = app.a11y_snapshot().node(ids[1]).unwrap().bounds;
    let center = Point::new(
        item1_bounds.x + item1_bounds.w * 0.5,
        item1_bounds.y + item1_bounds.h * 0.5,
    );
    app.handle(Event::MouseDown {
        at: center,
        button: MouseButton::Left,
        mods: Mods::NONE,
        clicks: 1,
    });
    assert_eq!(app.focus(), Some(rail_id));
    assert_eq!(*picked.borrow(), vec![1]);
    let rail = app.a11y_snapshot().node(rail_id).unwrap().bounds;
    let ring = item1_bounds
        .outset(FOCUS_SEPARATION_WIDTH + FOCUS_RING_WIDTH)
        .intersect(rail)
        .unwrap();
    assert_ring_drawn(&mut app, ring);
}

/// `assert_ring_drawn` compares the frame with and without focus, the selection the same. Focus
/// must paint accent pixels, and only inside `ring`, the selected item's ring inside the rail.
fn assert_ring_drawn(app: &mut App, ring: Rect) {
    let width = app.render().width() as usize;
    let focused = app.render().pixels().to_vec();
    let _ = app.set_focus(None);
    let plain = app.render().pixels().to_vec();
    let accent = Theme::light().accent;
    let accent_px = (u32::from(accent.a) << 24)
        | (u32::from(accent.r) << 16)
        | (u32::from(accent.g) << 8)
        | u32::from(accent.b);
    let changed: Vec<usize> = (0..focused.len())
        .filter(|&i| focused[i] != plain[i])
        .collect();
    let at = |i: usize| Point::new((i % width) as f32 + 0.5, (i / width) as f32 + 0.5);
    assert!(
        changed.iter().any(|&i| focused[i] == accent_px),
        "focus painted no accent ring"
    );
    assert!(
        changed.iter().all(|&i| ring.contains(at(i))),
        "focus painted outside the selected item's ring"
    );
}

#[test]
fn side_rail_with_all_disabled_items_takes_no_focus_stop() {
    let mut ids = NodeIdMap::new();
    let rail_id = ids.id_for_key(A11yKey::widget("empty-rail"));
    let rail = SideRail::new(vec![RailItem::new("Off").enabled(false)]).with_id(rail_id);
    let root = Column::new().push(rail);
    let mut app = App::with_id_map(Box::new(root), Theme::light(), ids);
    app.resize(Size::new(220.0, 120.0), 1.0);
    assert!(!app.is_locked());
    assert_eq!(app.focus(), None);
    let snap = app.a11y_snapshot();
    snap.validate().expect("disabled rail validates");
    assert_eq!(
        snap.node(rail_id).unwrap().relations.active_descendant,
        None
    );
}
