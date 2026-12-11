mod table_support;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use ofw_ui::widgets::table::{Table, TableModel};
use ofw_ui::{A11yAction, A11yResult, Key, Mods};
use table_support::{
    focus_table_body, key_press, make_app, move_pointer, row_node_at, sample_columns, table_of,
    SHIFT_MODS, VIEWPORT,
};

type Record = (u64, [String; 3]);

#[derive(Clone)]
struct LiveData {
    records: Rc<RefCell<Vec<Record>>>,
    revision: Rc<Cell<u64>>,
}

impl LiveData {
    fn new(records: Vec<Record>) -> LiveData {
        LiveData {
            records: Rc::new(RefCell::new(records)),
            revision: Rc::new(Cell::new(0)),
        }
    }

    fn bump(&self) {
        self.revision.set(self.revision.get().wrapping_add(1));
    }

    fn remove(&self, idx: usize) -> Record {
        let removed = self.records.borrow_mut().remove(idx);
        self.bump();
        removed
    }

    fn insert(&self, idx: usize, record: Record) {
        self.records.borrow_mut().insert(idx, record);
        self.bump();
    }

    fn truncate(&self, len: usize) {
        self.records.borrow_mut().truncate(len);
        self.bump();
    }
}

struct LiveModel {
    data: LiveData,
}

impl LiveModel {
    fn new(data: LiveData) -> LiveModel {
        LiveModel { data }
    }
}

impl TableModel for LiveModel {
    fn rows(&self) -> usize {
        self.data.records.borrow().len()
    }

    fn revision(&self) -> u64 {
        self.data.revision.get()
    }

    fn row_key(&self, row: usize) -> u64 {
        self.data.records.borrow()[row].0
    }

    fn cell(&self, row: usize, col: usize) -> String {
        self.data.records.borrow()[row].1[col].clone()
    }

    fn sort(&mut self, col: usize, ascending: bool) {
        self.data.records.borrow_mut().sort_by(|a, b| {
            let ord = a.1[col].cmp(&b.1[col]).then_with(|| a.0.cmp(&b.0));
            if ascending {
                ord
            } else {
                ord.reverse()
            }
        });
        self.data.bump();
    }
}

fn make_record(key: u64, label: &str) -> Record {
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
    let data = LiveData::new(vec![
        make_record(10, "A"),
        make_record(20, "B"),
        make_record(30, "C"),
    ]);
    let activated: Rc<RefCell<Vec<usize>>> = Rc::new(RefCell::new(Vec::new()));
    let act_cb = activated.clone();
    let table = Table::new(sample_columns(), Box::new(LiveModel::new(data.clone())))
        .on_activate(move |row| act_cb.borrow_mut().push(row));
    let mut app = make_app(table, VIEWPORT, 1.0);

    focus_table_body(&mut app);
    app.handle(key_press(Key::Home, Mods::NONE));
    app.handle(key_press(Key::Down, Mods::NONE));
    assert_eq!(table_of(&app).selected(), vec![1]);
    assert_eq!(table_of(&app).selected_keys(), vec![20]);
    assert_eq!(table_of(&app).model().row_for_key(20), Some(1));

    // Remove A above B without running layout first.
    data.remove(0);
    assert_eq!(table_of(&app).selected(), vec![0]);
    assert_eq!(table_of(&app).selected_keys(), vec![20]);
    app.handle(key_press(Key::Enter, Mods::NONE));
    assert_eq!(*activated.borrow(), vec![0]);
    assert_eq!(data.records.borrow()[0].0, 20);

    // Insert X above B without running layout first.
    data.insert(0, make_record(5, "X"));
    assert_eq!(table_of(&app).selected(), vec![1]);
    assert_eq!(table_of(&app).selected_keys(), vec![20]);
    app.handle(key_press(Key::Enter, Mods::NONE));
    assert_eq!(*activated.borrow(), vec![0, 1]);
    assert_eq!(data.records.borrow()[1].0, 20);

    // Remove B itself.
    data.remove(1);
    assert!(table_of(&app).selected().is_empty());
    assert!(table_of(&app).selected_keys().is_empty());
    app.handle(key_press(Key::Enter, Mods::NONE));
    let last_row = *activated.borrow().last().unwrap();
    assert!(last_row < data.records.borrow().len());
    app.a11y_snapshot().validate().expect("valid after removal");
}

#[test]
fn removed_key_is_pruned_at_next_event_so_reinsert_stays_unselected() {
    let data = LiveData::new(vec![
        make_record(10, "A"),
        make_record(20, "B"),
        make_record(30, "C"),
    ]);
    let table = Table::new(sample_columns(), Box::new(LiveModel::new(data.clone())));
    let mut app = make_app(table, VIEWPORT, 1.0);
    focus_table_body(&mut app);
    app.handle(key_press(Key::Home, Mods::NONE));
    app.handle(key_press(Key::Down, Mods::NONE));
    assert_eq!(table_of(&app).selected_keys(), vec![20]);

    // Remove B, send an event without layout, then reinsert B.
    let removed = data.remove(1);
    move_pointer(&mut app, 40.0, 80.0);
    data.insert(1, removed);
    assert!(table_of(&app).selected().is_empty());
    assert!(table_of(&app).selected_keys().is_empty());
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
        let data = LiveData::new(initial);
        let table = Table::new(sample_columns(), Box::new(LiveModel::new(data.clone())));
        let mut app = make_app(table, VIEWPORT, 1.0);

        focus_table_body(&mut app);
        app.handle(key_press(Key::End, Mods::NONE));
        assert_eq!(table_of(&app).selected(), vec![19]);

        data.truncate(5);
        app.handle(key_press(key, mods));
        let sel = table_of(&app).selected();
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
    let data = LiveData::new(vec![
        make_record(77, "First"),
        make_record(77, "Duplicate"),
        make_record(88, "Third"),
    ]);
    let activated: Rc<RefCell<Vec<usize>>> = Rc::new(RefCell::new(Vec::new()));
    let act_cb = activated.clone();
    let table = Table::new(sample_columns(), Box::new(LiveModel::new(data)))
        .on_activate(move |row| act_cb.borrow_mut().push(row));
    let mut app = make_app(table, VIEWPORT, 1.0);

    let snap = app.a11y_snapshot();
    snap.validate()
        .expect("snapshot with duplicate keys must still validate");
    let row0 = row_node_at(&snap, 0);
    let (res, _) = app.perform_a11y(row0.id, A11yAction::Press, None);
    assert_eq!(res, A11yResult::Handled);
    assert_eq!(*activated.borrow(), vec![0]);
}
