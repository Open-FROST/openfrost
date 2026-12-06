mod table_support;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use ofw_ui::widgets::table::{Table, TableModel};
use ofw_ui::{A11yAction, A11yResult, Event, Key, Mods, Point};
use table_support::{
    build_action_app, focus_table_body, key_press, make_app, row_node_at, sample_columns,
    table_node, TestModel, SHIFT_MODS, VIEWPORT,
};

struct DuplicateFarKeyModel;

impl TableModel for DuplicateFarKeyModel {
    fn rows(&self) -> usize {
        6_000
    }

    fn revision(&self) -> u64 {
        0
    }

    fn row_key(&self, row: usize) -> u64 {
        if row == 0 || row == 5_000 {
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

#[test]
fn duplicate_key_published_at_row_5000_presses_row_5000() {
    let activated: Rc<RefCell<Vec<usize>>> = Rc::new(RefCell::new(Vec::new()));
    let act_cb = activated.clone();
    let table = Table::new(sample_columns(), Box::new(DuplicateFarKeyModel))
        .on_activate(move |row| act_cb.borrow_mut().push(row));
    let (mut app, _) = make_app(table, VIEWPORT, 1.0);
    let tid = table_node(&app.a11y_snapshot()).id;

    assert_eq!(
        app.perform_a11y(tid, A11yAction::ScrollToRow(5_000), None)
            .0,
        A11yResult::Handled
    );
    let snap = app.a11y_snapshot();
    assert!(snap
        .nodes
        .iter()
        .all(|n| n.table_info.and_then(|t| t.row) != Some(0)));
    let row5000 = row_node_at(&snap, 5_000).id;
    assert_eq!(
        app.perform_a11y(row5000, A11yAction::Press, None).0,
        A11yResult::Handled
    );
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
