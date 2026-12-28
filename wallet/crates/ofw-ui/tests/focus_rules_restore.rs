#![forbid(unsafe_code)]

pub mod focus_support;
use focus_support::*;
use ofw_ui::A11yEvent::*;
use ofw_ui::*;

#[test]
fn unpublished_dialog_cannot_restore_the_previous_opener() {
    let [a, b, sheet, heading, ok] = ids();
    let mut d = dialog(buttons(&[a, b]), sheet, heading, &[ok]);
    let _ = d.open_from(Some(a));
    let mut app = screen(d);
    check(&mut app, Some(ok), &[]);
    update(&mut app, |d: &mut Dialog| {
        let _ = d.close();
        let _ = d.open_from(Some(b));
        let _ = d.close();
    });
    let mut events = vec![Destroyed(sheet), Destroyed(heading), Destroyed(ok)];
    events.extend([
        StateChanged(a),
        StateChanged(b),
        FocusChanged(app.a11y_snapshot().root),
    ]);
    check(&mut app, None, &events);
}

#[test]
fn unpublished_popup_cannot_restore_the_previous_opener() {
    let [a, b] = ids();
    let p = popup(buttons(&[a, b]), Some(a), Some(a));
    let menu = p.menu().id();
    let mut app = screen(p);
    let item = named(&app, "Run");
    check(&mut app, Some(menu), &[]);
    update(&mut app, |p: &mut MenuLayer| {
        let _ = p.close();
        let _ = p.open_at("Ctx", command(), Point::ZERO, Some(b));
        let _ = p.close();
    });
    let events = closed(menu, item, &[a, b], app.a11y_snapshot().root);
    check(&mut app, None, &events);
}

#[test]
fn quiet_dialog_recovers_its_heading_after_a_plain_popup() {
    let [sheet, heading] = ids();
    let text = Label::new("No changes");
    let body = text.id();
    let mut lower = Dialog::new(Button::new("Open"), text)
        .sheet_id(sheet)
        .heading_id(heading);
    let _ = lower.open_from(None);
    let mut app = screen(MenuLayer::new(lower));
    check(&mut app, Some(heading), &[]);
    update(&mut app, |p: &mut MenuLayer| {
        let _ = p.open_at("Ctx", command(), Point::ZERO, None);
    });
    let menu = app.focus().unwrap();
    let item = named(&app, "Run");
    let _ = app.take_a11y_events();
    assert_eq!(press(&mut app, Key::Escape), Handled::Yes);
    check(
        &mut app,
        Some(heading),
        &closed(menu, item, &[sheet, heading, body], heading),
    );
}

/// S-037. Changing host eligibility never advances an already valid stop.
#[test]
fn custom_modal_keeps_its_own_focus_policy() {
    let [a, b] = ids();
    let m = Host::modal(&[a, b], false);
    let id = m.id;
    let mut app = screen(m);
    check(&mut app, None, &[]);
    assert!(app.set_focus(Some(a)).0);
    check(&mut app, Some(a), &[FocusChanged(a)]);
    for disabled in [true, false] {
        update(&mut app, |m: &mut Host| m.modal = Some(disabled));
        check(&mut app, Some(a), &[StateChanged(id)]);
    }
}

use ofw_ui::widgets::table::{Align, Column as Field, Table, TableModel};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

#[derive(Clone, Default)]
struct Rows {
    keys: Rc<RefCell<Vec<u64>>>,
    revision: Rc<Cell<u64>>,
}

impl TableModel for Rows {
    fn rows(&self) -> usize {
        self.keys.borrow().len()
    }
    fn revision(&self) -> u64 {
        self.revision.get()
    }
    fn row_key(&self, row: usize) -> u64 {
        self.keys.borrow()[row]
    }
    fn cell(&self, row: usize, _: usize) -> String {
        self.row_key(row).to_string()
    }
    fn sort(&mut self, _: usize, _: bool) {}
}

fn table(rows: Rows) -> Table {
    let field = Field {
        title: "Key".into(),
        width: 120.0,
        min_width: 60.0,
        align: Align::Left,
        sortable: false,
    };
    Table::new(vec![field], Box::new(rows))
}

fn shell([rail, item, head, name, body, status]: [NodeId; 6], waiting: usize) -> Row {
    let side = SideRail::new(vec![RailItem::new("Home").with_id(item)]).with_id(rail);
    let header = Header::new("Vault", (2, 3))
        .with_id(head)
        .with_action(Button::new("Name").with_id(name));
    let bar = StatusBar::new(BackendStatus::Offline {
        name: "Core".into(),
    })
    .with_id(status)
    .nostr_waiting(waiting);
    let main = Column::new()
        .push(header)
        .push_flex(1.0, table(Rows::default()).with_id(body))
        .push(bar);
    Row::new().push(side).push_flex(1.0, main)
}

/// S-039. The toolkit preserves a live header stop across both kinds of refresh.
#[test]
fn header_focus_survives_background_updates() {
    let nodes = ids();
    let [_, _, _, name, _, _] = nodes;
    let mut app = screen(shell(nodes, 0));
    assert!(app.set_focus(Some(name)).0);
    let _ = app.take_a11y_events();
    let _ = app.update_root(|root, _| {
        let main = root.children_mut().pop().unwrap();
        cast::<StatusBar>(main.children_mut().pop().unwrap()).set_nostr_waiting(1);
    });
    let count = named(&app, "Nostr requests");
    check(&mut app, Some(name), &[Created(count)]);
    let _ = app.set_root(Box::new(shell(nodes, 2)));
    check(&mut app, Some(name), &[ValueChanged(count)]);
}

fn row(app: &App, index: usize) -> [NodeId; 2] {
    let snap = app.a11y_snapshot();
    let n = snap
        .nodes
        .iter()
        .find(|n| n.role == Role::Row && n.table_info.and_then(|t| t.row) == Some(index))
        .unwrap();
    [n.id, n.children[0]]
}

// Every surviving cell reports the new table size. Numbered rows that shifted
// also change their accessible name.
fn resized(app: &App, indices: std::ops::Range<usize>, shifted: usize) -> Vec<A11yEvent> {
    let snap = app.a11y_snapshot();
    let header = snap
        .nodes
        .iter()
        .find(|n| n.role == Role::ColumnHeader)
        .unwrap();
    let mut events = vec![Reordered(app.focus().unwrap()), Reordered(header.id)];
    for i in indices {
        let [id, cell] = row(app, i);
        if i >= shifted {
            events.push(NameChanged(id));
        }
        events.extend([Reordered(id), Reordered(cell)]);
    }
    events
}

fn focused_table() -> (Rows, App, NodeId) {
    let data = Rows::default();
    *data.keys.borrow_mut() = vec![10, 20, 30, 40, 50];
    let t = table(data.clone());
    let id = t.id();
    let mut app = screen(t);
    app.resize(Size::new(360.0, 220.0), 1.0);
    assert!(app.set_focus(Some(id)).0);
    let _ = press(&mut app, Key::Down);
    (data, app, id)
}

/// S-040. A surviving active key stays silent. Removing it changes the descendant.
#[test]
fn table_refresh_tracks_the_active_key() {
    let (data, mut app, id) = focused_table();
    let [old, cell] = row(&app, 1);
    assert_eq!(app.a11y_snapshot().active_descendant, Some(old));
    let _ = app.take_a11y_events();
    data.keys.borrow_mut().insert(0, 99);
    data.revision.set(1);
    let _ = app.update_root(|_, _| {});
    assert_eq!(app.a11y_snapshot().active_descendant, Some(old));
    let [inserted, key] = row(&app, 0);
    let mut events = vec![Created(inserted), Created(key)];
    events.extend(resized(&app, 1..6, 1));
    check(&mut app, Some(id), &events);
    data.keys.borrow_mut().remove(2);
    data.revision.set(2);
    let _ = app.update_root(|_, _| {});
    let next = row(&app, 2)[0];
    assert_eq!(app.a11y_snapshot().active_descendant, Some(next));
    let active = ActiveDescendantChanged {
        container: id,
        active: Some(next),
    };
    let mut events = vec![Destroyed(old), Destroyed(cell)];
    events.extend(resized(&app, 0..5, 2));
    events.push(active);
    check(&mut app, Some(id), &events);
}

/// The host republishes after a panic before it reconciles secure input.
#[test]
fn republish_completes_interrupted_tab_once() {
    let [plain, secure] = ids();
    let mut root = Host::new(vec![
        Box::new(Button::new("Start").with_id(plain)),
        Box::new(SecureTextField::new(32).with_id(secure)),
    ]);
    root.event = Some(Box::new(|host, _, _| {
        host.panic_on_drain = true;
        Handled::No
    }));
    let mut app = screen(root);
    assert!(app.set_focus(Some(plain)).0);
    check(&mut app, Some(plain), &[FocusChanged(plain)]);
    for (from, target) in [(plain, secure), (secure, plain)] {
        let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| tab(&mut app, false)));
        assert!(panic.is_err());
        app.republish();
        check(
            &mut app,
            Some(target),
            &[StateChanged(from), FocusChanged(target)],
        );
        assert_eq!(app.a11y_snapshot().is_secure_focus(), target == secure);
        app.republish();
        check(&mut app, Some(target), &[]);
    }
}

#[path = "focus_support/continuity.rs"]
mod continuity;

#[path = "focus_support/reentry.rs"]
mod reentry;

#[path = "focus_support/hidden.rs"]
mod hidden;
#[path = "focus_support/slot.rs"]
mod slot;
