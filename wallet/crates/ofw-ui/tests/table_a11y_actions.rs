mod table_support;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use ofw_ui::widgets::table::{Table, TableModel};
use ofw_ui::{
    A11yAction, A11yResult, A11ySnapshot, A11yValue, Event, Key, Mods, MouseButton, Point, States,
};
use table_support::{
    build_action_app, focus_table_body, key_press, make_app, mouse_down, mouse_up, move_pointer,
    row_node_at, sample_columns, table_node, TestModel, CMD_MODS, SHIFT_MODS, VIEWPORT,
};

struct DuplicateKeyModel {
    rows: usize,
    dup_row: usize,
    rev: Rc<Cell<u64>>,
}

impl DuplicateKeyModel {
    fn new(dup_row: usize, rev: Rc<Cell<u64>>) -> DuplicateKeyModel {
        DuplicateKeyModel {
            rows: dup_row + 1_000,
            dup_row,
            rev,
        }
    }
}

impl TableModel for DuplicateKeyModel {
    fn rows(&self) -> usize {
        self.rows
    }

    fn revision(&self) -> u64 {
        self.rev.get()
    }

    fn row_key(&self, row: usize) -> u64 {
        if row == 0 || row == self.dup_row {
            77
        } else {
            10_000 + row as u64
        }
    }

    fn cell(&self, row: usize, col: usize) -> String {
        format!("r{row}c{col}")
    }

    fn sort(&mut self, _col: usize, _ascending: bool) {}
}

fn cell_text(snap: &A11ySnapshot, row: usize, col: usize) -> String {
    let row_node = row_node_at(snap, row);
    let cell = snap.node(row_node.children[col]).expect("cell node");
    match cell.value.as_ref() {
        Some(A11yValue::Text(t)) => t.clone(),
        _ => panic!("missing text value on row {row} col {col}"),
    }
}

fn has_row_node(snap: &A11ySnapshot, row: usize) -> bool {
    snap.nodes.iter().any(|n| {
        n.table_info
            .is_some_and(|t| t.row == Some(row) && t.col.is_none())
    })
}

#[test]
fn duplicate_key_published_at_row_5000_presses_row_5000() {
    let activated: Rc<RefCell<Vec<usize>>> = Rc::new(RefCell::new(Vec::new()));
    let act_cb = activated.clone();
    let model = DuplicateKeyModel::new(5_000, Rc::new(Cell::new(0)));
    let table = Table::new(sample_columns(), Box::new(model))
        .on_activate(move |row| act_cb.borrow_mut().push(row));
    let (mut app, _) = make_app(table, VIEWPORT, 1.0);
    let tid = table_node(&app.a11y_snapshot()).id;

    run_handled(&mut app, tid, A11yAction::ScrollToRow(5_000));
    let snap = app.a11y_snapshot();
    assert!(!has_row_node(&snap, 0));
    let row5000 = row_node_at(&snap, 5_000).id;
    run_handled(&mut app, row5000, A11yAction::Press);
    assert_eq!(*activated.borrow(), vec![5_000]);
}

#[test]
fn row_scroll_to_moves_active_and_anchor_without_changing_selection() {
    let (calls, sorts) = (Rc::new(Cell::new(0)), Rc::new(RefCell::new(Vec::new())));
    let table = Table::new(
        sample_columns(),
        Box::new(TestModel::generated(20, calls, sorts)),
    );
    let (mut app, tbl) = make_app(table, VIEWPORT, 1.0);
    focus_table_body(&mut app);
    app.handle(key_press(Key::Home, Mods::NONE));
    app.handle(key_press(Key::Down, Mods::NONE));
    assert_eq!(tbl.borrow().selected(), vec![1]);

    let row17 = row_node_at(&app.a11y_snapshot(), 17).id;
    assert_eq!(
        app.perform_a11y(row17, A11yAction::ScrollTo, None).0,
        A11yResult::Handled
    );
    assert_eq!(tbl.borrow().selected(), vec![1]);
    assert_eq!(app.a11y_snapshot().active_descendant, Some(row17));

    app.handle(key_press(Key::Down, SHIFT_MODS));
    assert_eq!(tbl.borrow().selected(), vec![17, 18]);
}

#[test]
fn row_press_makes_row_active_before_calling_on_activate() {
    let activated = Rc::new(RefCell::new(Vec::new()));
    let menus = Rc::new(RefCell::new(Vec::new()));
    let (mut app, _) = build_action_app(activated.clone(), menus);
    focus_table_body(&mut app);

    let row3 = row_node_at(&app.a11y_snapshot(), 3).id;
    assert_eq!(
        app.perform_a11y(row3, A11yAction::Press, None).0,
        A11yResult::Handled
    );
    assert_eq!(*activated.borrow(), vec![3]);
    assert_eq!(app.a11y_snapshot().active_descendant, Some(row3));

    app.handle(key_press(Key::Enter, Mods::NONE));
    assert_eq!(*activated.borrow(), vec![3, 3]);
}

fn run_handled(app: &mut ofw_ui::App, id: ofw_ui::NodeId, action: A11yAction) {
    assert_eq!(app.perform_a11y(id, action, None).0, A11yResult::Handled);
}

#[test]
fn row_show_menu_mirrors_pointer_right_click_selection_and_active() {
    let menus = Rc::new(RefCell::new(Vec::new()));
    let (mut app, tbl) = build_action_app(Rc::new(RefCell::new(Vec::new())), menus.clone());
    focus_table_body(&mut app);
    let snap = app.a11y_snapshot();
    let (r1, r3, r4) = (
        row_node_at(&snap, 1).id,
        row_node_at(&snap, 3).id,
        row_node_at(&snap, 4).id,
    );
    run_handled(&mut app, r1, A11yAction::Toggle);
    run_handled(&mut app, r3, A11yAction::Toggle);

    // ShowMenu on an already selected row keeps selection and moves active.
    run_handled(&mut app, r1, A11yAction::ShowMenu);
    assert_eq!(tbl.borrow().selected(), vec![1, 3]);
    assert_eq!(app.a11y_snapshot().active_descendant, Some(r1));

    // ShowMenu on an unselected row selects only that row and makes it active.
    run_handled(&mut app, r4, A11yAction::ShowMenu);
    assert_eq!(tbl.borrow().selected(), vec![4]);
    assert_eq!(app.a11y_snapshot().active_descendant, Some(r4));
    let rows: Vec<_> = menus.borrow().iter().map(|x| x.0).collect();
    assert_eq!(rows, vec![1, 4]);
}

#[test]
fn root_scroll_to_row_moves_anchor_and_root_scroll_to_shows_active() {
    let (calls, sorts) = (Rc::new(Cell::new(0)), Rc::new(RefCell::new(Vec::new())));
    let model = TestModel::generated(10_000, calls, sorts);
    let (mut app, tbl) = make_app(Table::new(sample_columns(), Box::new(model)), VIEWPORT, 1.0);
    focus_table_body(&mut app);
    app.handle(key_press(Key::Home, Mods::NONE));
    let tid = table_node(&app.a11y_snapshot()).id;

    run_handled(&mut app, tid, A11yAction::ScrollToRow(5_000));
    app.handle(key_press(Key::Down, SHIFT_MODS));
    assert_eq!(tbl.borrow().selected(), vec![5_000, 5_001]);

    // Wheel away so active row 5001 is off-screen, then invoke root ScrollTo.
    app.handle(Event::Scroll {
        dx: 0.0,
        dy: -1_000.0,
        at: Point::new(40.0, 80.0),
    });
    run_handled(&mut app, tid, A11yAction::ScrollTo);
    let snap = app.a11y_snapshot();
    let active = row_node_at(&snap, 5_001);
    let clip = active.clip.expect("body clip");
    assert!(active.bounds.y >= clip.y && active.bounds.bottom() <= clip.bottom());
}

#[test]
fn duplicate_key_reconcile_and_cache_keep_record_for_5000_and_30() {
    for dup_row in [5_000, 30] {
        let rev = Rc::new(Cell::new(0));
        let model = DuplicateKeyModel::new(dup_row, rev.clone());
        let (mut app, tbl) = make_app(Table::new(sample_columns(), Box::new(model)), VIEWPORT, 1.0);
        let tid = table_node(&app.a11y_snapshot()).id;
        assert_eq!(cell_text(&app.a11y_snapshot(), 0, 0), "r0c0");

        run_handled(&mut app, tid, A11yAction::ScrollToRow(dup_row));
        focus_table_body(&mut app);
        app.handle(key_press(Key::Space, Mods::NONE));
        let snap = app.a11y_snapshot();
        snap.validate().expect("valid duplicate snapshot");
        assert!(!has_row_node(&snap, 0));
        assert_eq!(snap.active_descendant, Some(row_node_at(&snap, dup_row).id));
        assert_eq!(cell_text(&snap, dup_row, 0), format!("r{dup_row}c0"));

        rev.set(1);
        move_pointer(&mut app, 40.0, 80.0);
        assert_eq!(tbl.borrow().selected(), vec![dup_row]);
        assert_eq!(tbl.borrow().selected_keys(), vec![77]);
    }
}

fn assert_dup_published_only(snap: &A11ySnapshot, kept: usize, dropped: usize, selected: bool) {
    assert!(has_row_node(snap, kept) && !has_row_node(snap, dropped));
    let node = row_node_at(snap, kept);
    assert_eq!(node.states.contains(States::SELECTED), selected);
    assert_eq!(cell_text(snap, kept, 0), format!("r{kept}c0"));
}

#[test]
fn duplicate_key_publish_priority_prefers_active_visible_selected_then_margin() {
    for dup_row in [30, 5_000] {
        let model = DuplicateKeyModel::new(dup_row, Rc::new(Cell::new(0)));
        let (mut app, _) = make_app(Table::new(sample_columns(), Box::new(model)), VIEWPORT, 1.0);
        let tid = table_node(&app.a11y_snapshot()).id;

        // Active off-screen dup_row beats visible row 0.
        run_handled(&mut app, tid, A11yAction::ScrollToRow(dup_row));
        focus_table_body(&mut app);
        app.handle(key_press(Key::Space, Mods::NONE));
        let scroll = Event::Scroll {
            dx: 0.0,
            dy: -200_000.0,
            at: Point::new(40.0, 80.0),
        };
        app.handle(scroll);
        let snap = app.a11y_snapshot();
        assert_dup_published_only(&snap, dup_row, 0, true);
        assert_eq!(snap.active_descendant, Some(row_node_at(&snap, dup_row).id));

        // Visible row 0 beats off-screen selected proxy, and selected proxy beats margin row 0.
        run_handled(&mut app, tid, A11yAction::ScrollToRow(1));
        assert_dup_published_only(&app.a11y_snapshot(), 0, dup_row, false);
        run_handled(&mut app, tid, A11yAction::ScrollToRow(10));
        assert_dup_published_only(&app.a11y_snapshot(), dup_row, 0, true);
    }
}

#[derive(Clone, Copy, Debug)]
enum ToggleBy {
    CmdClick,
    CmdSpace,
    Action,
}

fn toggle_row(app: &mut ofw_ui::App, row: usize, by: ToggleBy) {
    let node = row_node_at(&app.a11y_snapshot(), row).clone();
    let at = Point::new(40.0, node.bounds.y + node.bounds.h * 0.5);
    match by {
        ToggleBy::CmdClick => {
            app.handle(mouse_down(at, MouseButton::Left, CMD_MODS));
            app.handle(mouse_up(at, MouseButton::Left));
        }
        ToggleBy::CmdSpace => {
            app.handle(key_press(Key::Space, CMD_MODS));
        }
        ToggleBy::Action => run_handled(app, node.id, A11yAction::Toggle),
    }
}

#[test]
fn toggling_a_duplicate_key_row_moves_the_selection_to_that_row() {
    for by in [ToggleBy::CmdClick, ToggleBy::CmdSpace, ToggleBy::Action] {
        let model = DuplicateKeyModel::new(30, Rc::new(Cell::new(0)));
        let (mut app, tbl) = make_app(Table::new(sample_columns(), Box::new(model)), VIEWPORT, 1.0);
        let tid = table_node(&app.a11y_snapshot()).id;
        focus_table_body(&mut app);
        app.handle(key_press(Key::Home, Mods::NONE));
        assert_eq!(tbl.borrow().selected(), vec![0]);

        run_handled(&mut app, tid, A11yAction::ScrollToRow(30));
        toggle_row(&mut app, 30, by);
        assert_eq!(tbl.borrow().selected(), vec![30], "{by:?}");
        assert_dup_published_only(&app.a11y_snapshot(), 30, 0, true);
        toggle_row(&mut app, 30, by);
        assert!(tbl.borrow().selected().is_empty(), "{by:?}");
    }
}
