mod table_support;

use std::cell::RefCell;
use std::rc::Rc;

use ofw_ui::widgets::table::{Table, TableModel};
use ofw_ui::{A11yAction, A11yResult, Key, Mods};
use table_support::{key_press, make_app, row_node_at, sample_columns, SHIFT_MODS, VIEWPORT};

type Records = Rc<RefCell<Vec<(u64, [String; 3])>>>;

struct LiveModel {
    records: Records,
}

impl LiveModel {
    fn new(records: Records) -> LiveModel {
        LiveModel { records }
    }
}

impl TableModel for LiveModel {
    fn rows(&self) -> usize {
        self.records.borrow().len()
    }

    fn row_key(&self, row: usize) -> u64 {
        self.records.borrow()[row].0
    }

    fn cell(&self, row: usize, col: usize) -> String {
        self.records.borrow()[row].1[col].clone()
    }

    fn sort(&mut self, col: usize, ascending: bool) {
        self.records.borrow_mut().sort_by(|a, b| {
            let ord = a.1[col].cmp(&b.1[col]).then_with(|| a.0.cmp(&b.0));
            if ascending {
                ord
            } else {
                ord.reverse()
            }
        });
    }
}

fn make_record(key: u64, label: &str) -> (u64, [String; 3]) {
    (
        key,
        [
            format!("2026-12-{:02}", (key % 28) + 1),
            label.to_string(),
            format!("{key} sats"),
        ],
    )
}

#[test]
fn selection_and_active_follow_record_across_remove_and_insert() {
    let records: Records = Rc::new(RefCell::new(vec![
        make_record(10, "A"),
        make_record(20, "B"),
        make_record(30, "C"),
    ]));
    let activated: Rc<RefCell<Vec<usize>>> = Rc::new(RefCell::new(Vec::new()));
    let act_cb = activated.clone();
    let table = Table::new(sample_columns(), Box::new(LiveModel::new(records.clone())))
        .on_activate(move |row| act_cb.borrow_mut().push(row));
    let (mut app, tbl) = make_app(table, VIEWPORT, 1.0);

    app.handle(key_press(Key::Tab, Mods::NONE));
    app.handle(key_press(Key::Home, Mods::NONE));
    app.handle(key_press(Key::Down, Mods::NONE));
    assert_eq!(tbl.borrow().selected(), vec![1]);
    assert_eq!(tbl.borrow().selected_keys(), vec![20]);
    assert_eq!(tbl.borrow().model().row_for_key(20), Some(1));

    // Remove A above B without running layout first.
    records.borrow_mut().remove(0);
    assert_eq!(tbl.borrow().selected(), vec![0]);
    assert_eq!(tbl.borrow().selected_keys(), vec![20]);
    app.handle(key_press(Key::Enter, Mods::NONE));
    assert_eq!(*activated.borrow(), vec![0]);
    assert_eq!(records.borrow()[0].0, 20);

    // Insert X above B without running layout first.
    records.borrow_mut().insert(0, make_record(5, "X"));
    assert_eq!(tbl.borrow().selected(), vec![1]);
    assert_eq!(tbl.borrow().selected_keys(), vec![20]);
    app.handle(key_press(Key::Enter, Mods::NONE));
    assert_eq!(*activated.borrow(), vec![0, 1]);
    assert_eq!(records.borrow()[1].0, 20);

    // Remove B itself.
    records.borrow_mut().remove(1);
    assert!(tbl.borrow().selected().is_empty());
    assert!(tbl.borrow().selected_keys().is_empty());
    app.handle(key_press(Key::Enter, Mods::NONE));
    let last_row = *activated.borrow().last().unwrap();
    assert!(last_row < records.borrow().len());
    app.a11y_snapshot().validate().expect("valid after removal");
}

#[test]
fn shrinking_model_before_layout_clamps_up_shift_up_and_page_up() {
    for (key, mods) in [
        (Key::Up, Mods::NONE),
        (Key::Up, SHIFT_MODS),
        (Key::PageUp, Mods::NONE),
        (Key::PageUp, SHIFT_MODS),
    ] {
        let initial: Vec<_> = (0..20)
            .map(|i| make_record(100 + i as u64, &format!("Row {i}")))
            .collect();
        let records: Records = Rc::new(RefCell::new(initial));
        let table = Table::new(sample_columns(), Box::new(LiveModel::new(records.clone())));
        let (mut app, tbl) = make_app(table, VIEWPORT, 1.0);

        app.handle(key_press(Key::Tab, Mods::NONE));
        app.handle(key_press(Key::End, Mods::NONE));
        assert_eq!(tbl.borrow().selected(), vec![19]);

        records.borrow_mut().truncate(5);
        app.handle(key_press(key, mods));
        let sel = tbl.borrow().selected();
        assert!(!sel.is_empty(), "key {key:?} with {mods:?}");
        assert!(
            sel.iter().all(|&r| r < 5),
            "selected {sel:?} after {key:?} with {mods:?}"
        );
        app.a11y_snapshot().validate().expect("valid after shrink");
    }
}

#[test]
fn duplicate_row_keys_emit_one_node_and_validate() {
    let records: Records = Rc::new(RefCell::new(vec![
        make_record(77, "First"),
        make_record(77, "Duplicate"),
        make_record(88, "Third"),
    ]));
    let activated: Rc<RefCell<Vec<usize>>> = Rc::new(RefCell::new(Vec::new()));
    let act_cb = activated.clone();
    let table = Table::new(sample_columns(), Box::new(LiveModel::new(records)))
        .on_activate(move |row| act_cb.borrow_mut().push(row));
    let (mut app, _) = make_app(table, VIEWPORT, 1.0);

    let snap = app.a11y_snapshot();
    snap.validate()
        .expect("snapshot with duplicate keys must still validate");
    let row0 = row_node_at(&snap, 0);
    let (res, _) = app.perform_a11y(row0.id, A11yAction::Press, None);
    assert_eq!(res, A11yResult::Handled);
    assert_eq!(*activated.borrow(), vec![0]);
}
