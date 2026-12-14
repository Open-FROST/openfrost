//! Regression tests for Commit 2 lock lifecycle, context-menu invalidation and vertical scroll.

use ofw_mac::effects::{run_effect_batch, EffectBatch, EffectHost};
use ofw_mac::events::translate_scroll_deltas;
use ofw_mac::menu::MacMenuItem;
use ofw_ui::widgets::table::{Align, Column as TableCol, Table, TableModel};
use ofw_ui::{
    A11ySnapshot, Announcement, App, AppEffect, Column, Cursor, Event, MenuEntry, MenuSpec, NodeId,
    Point, Size, TextField, Theme,
};

struct LockOnPopupHost {
    locked: bool,
    opener: Option<NodeId>,
    right_down: Option<Point>,
    dispatched: usize,
    clipboard_writes: usize,
    cursor_sets: usize,
    announcements: usize,
    popups: usize,
}

impl LockOnPopupHost {
    fn new(opener: Option<NodeId>) -> LockOnPopupHost {
        LockOnPopupHost {
            locked: false,
            opener,
            right_down: Some(Point::new(10.0, 10.0)),
            dispatched: 0,
            clipboard_writes: 0,
            cursor_sets: 0,
            announcements: 0,
            popups: 0,
        }
    }
}

impl EffectHost for LockOnPopupHost {
    fn is_secure_focus(&self) -> bool {
        self.locked
    }
    fn is_locked(&self) -> bool {
        self.locked
    }
    fn set_cursor(&mut self, _cursor: Cursor) {
        self.cursor_sets += 1;
    }
    fn write_clipboard(&mut self, _text: &str) {
        self.clipboard_writes += 1;
    }
    fn popup_context_menu(&mut self, _items: &[MacMenuItem], _at: Point) -> bool {
        self.popups += 1;
        self.locked = true;
        true
    }
    fn replace_menu_opener(&mut self, opener: Option<NodeId>) -> Option<NodeId> {
        std::mem::replace(&mut self.opener, opener)
    }
    fn menu_opener(&self) -> Option<NodeId> {
        self.opener
    }
    fn deliver_to_opener_mut(&mut self, _id: NodeId, _ev: &mut Event) {}
    fn take_right_down_point(&mut self) -> Option<Point> {
        self.right_down.take()
    }
    fn dispatch_event(&mut self, _ev: Event) {
        self.dispatched += 1;
    }
    fn request_redraw(&mut self) {}
    fn announce(&mut self, _a: &Announcement) {
        self.announcements += 1;
    }
}

fn one_item_menu() -> MenuSpec {
    MenuSpec {
        items: vec![MenuEntry::Item {
            id: 1,
            title: "Act".into(),
            key: None,
            enabled: true,
        }],
    }
}

#[test]
fn transient_mid_step_lock_blocks_clipboard_and_announcements() {
    let app = App::new(
        Box::new(Column::new().push(TextField::new())),
        Theme::light(),
    );
    let unlocked = app.a11y_snapshot();
    let mut locked = unlocked.clone();
    locked.locked = true;
    let mut host = LockOnPopupHost::new(None);
    let batch = EffectBatch::from_step(
        &unlocked,
        &locked,
        &unlocked,
        vec![
            AppEffect::Clipboard("mid".into()),
            AppEffect::Announce(Announcement::polite("mid")),
        ],
    );
    run_effect_batch(&mut host, batch);
    assert_eq!((host.clipboard_writes, host.announcements), (0, 0));
}

#[test]
fn popup_locking_window_stops_trailing_effects_and_clears_opener() {
    let mut host = LockOnPopupHost::new(Some(NodeId::next()));
    let popup = EffectBatch::new(
        false,
        vec![
            AppEffect::ShowMenu {
                opener: Some(NodeId::next()),
                spec: one_item_menu(),
                at: Point::new(10.0, 10.0),
            },
            AppEffect::SetCursor(Cursor::Pointer),
            AppEffect::Clipboard("late".into()),
            AppEffect::Announce(Announcement::polite("late")),
        ],
    );
    run_effect_batch(&mut host, popup);
    assert_eq!(host.popups, 1);
    assert_eq!(host.cursor_sets, 0);
    assert_eq!(host.clipboard_writes, 0);
    assert_eq!(host.announcements, 0);
    assert_eq!(host.opener, None);
    assert_eq!(host.right_down, None);
    assert_eq!(host.dispatched, 0);
}

struct SimpleRows(usize);

impl TableModel for SimpleRows {
    fn rows(&self) -> usize {
        self.0
    }
    fn revision(&self) -> u64 {
        1
    }
    fn row_key(&self, row: usize) -> u64 {
        (row as u64) + 1
    }
    fn row_for_key(&self, key: u64) -> Option<usize> {
        let idx = key.checked_sub(1)? as usize;
        (idx < self.0).then_some(idx)
    }
    fn cell(&self, row: usize, _col: usize) -> String {
        format!("Row-{row}")
    }
    fn sort(&mut self, _col: usize, _ascending: bool) {}
}

fn max_visible_row(snap: &A11ySnapshot) -> Option<usize> {
    snap.nodes
        .iter()
        .filter_map(|n| n.table_info.as_ref().and_then(|t| t.row))
        .max()
}

fn build_table_app() -> App {
    let cols = vec![TableCol {
        title: "Name".into(),
        width: 180.0,
        min_width: 60.0,
        align: Align::Left,
        sortable: false,
    }];
    let table = Table::new(cols, Box::new(SimpleRows(200))).with_id(NodeId::next());
    let mut app = App::new(Box::new(table), Theme::light());
    app.resize(Size::new(300.0, 160.0), 1.0);
    let _ = app.render();
    app
}

#[test]
fn scroll_down_negative_appkit_delta_advances_table_downward() {
    let (_, dy_up) = translate_scroll_deltas(0.0, 5.0, false);
    let (dx, dy_down) = translate_scroll_deltas(0.0, -10.0, false);
    assert_eq!((dy_up, dy_down), (-120.0, 240.0));
    let mut app = build_table_app();
    let before = max_visible_row(&app.a11y_snapshot()).unwrap();
    let at = Point::new(40.0, 60.0);
    let (up_handled, _) = app.handle_event(Event::Scroll {
        at,
        dx: 0.0,
        dy: dy_up,
    });
    assert!(!up_handled.is_handled());
    let (down_handled, _) = app.handle_event(Event::Scroll {
        at,
        dx,
        dy: dy_down,
    });
    assert!(down_handled.is_handled());
    let _ = app.render();
    assert!(max_visible_row(&app.a11y_snapshot()).unwrap() > before);
}
