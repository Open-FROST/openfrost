#![forbid(unsafe_code)]

#[path = "chrome_support/basics.rs"]
mod basics;
#[path = "chrome_support/query.rs"]
mod query;
#[path = "chrome_support/table_fix.rs"]
mod table_fix;

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use basics::{id, key};
use ofw_ui::widgets::table::{Table, SET_COLUMN_WIDTH_ACTION};
use ofw_ui::{
    A11yAction, A11yResult, A11yValue, App, AppEffect, Button, Column, ColumnWidthDialog, Dialog,
    DialogKind, Event, Handled, Key, Mods, MouseButton, NodeId, NodeIdMap, Padding, Point, Role,
    Size, States, Theme,
};
use query::{node_by_name, node_by_role};
use table_fix::{two_cols, SmallModel};

struct Fix {
    app: App,
    bg_btn: NodeId,
    sheet_id: NodeId,
    head_id: NodeId,
    ask_btn: NodeId,
    cancel_btn: NodeId,
    bg_clicks: Rc<Cell<usize>>,
    cancels: Rc<Cell<usize>>,
    btn_closed: Rc<Cell<bool>>,
}

fn review_body(ask: NodeId, cancel: NodeId, closed: Rc<Cell<bool>>) -> Column {
    let ask_btn = Button::new("Ask selected signers to sign")
        .with_id(ask)
        .primary();
    let cancel_btn = Button::new("Cancel")
        .with_id(cancel)
        .on_press(move |_, _| closed.set(true));
    Column::new().gap(8.0).push(ask_btn).push(cancel_btn)
}

fn has_state(app: &App, node: NodeId, st: States) -> bool {
    app.a11y_snapshot().node(node).unwrap().states.contains(st)
}

fn review_dialog(
    bg_btn: NodeId,
    sheet_id: NodeId,
    head_id: NodeId,
    body: Column,
    bg_l: Rc<Cell<usize>>,
    c_l: Rc<Cell<usize>>,
) -> Dialog {
    let open_btn = Button::new("Open")
        .with_id(bg_btn)
        .on_press(move |_, _| bg_l.set(bg_l.get() + 1));
    let bg = Column::new().padding(Padding::all(12.0)).push(open_btn);
    Dialog::new(bg, body)
        .sheet_id(sheet_id)
        .heading_id(head_id)
        .kind(DialogKind::Alert)
        .title("Review transaction request")
        .description("Compare every output, the network and the fee with the signer screen.")
        .focus_heading_first(true)
        .on_cancel(move |_, _| c_l.set(c_l.get() + 1))
}

fn build_fix() -> Fix {
    let mut ids = NodeIdMap::new();
    let (bg_btn, sheet_id, head_id) = (id(&mut ids, "bg"), id(&mut ids, "sh"), id(&mut ids, "hd"));
    let (ask_btn, cancel_btn) = (id(&mut ids, "ask"), id(&mut ids, "cancel"));
    let (bg_clicks, cancels) = (Rc::new(Cell::new(0_usize)), Rc::new(Cell::new(0_usize)));
    let btn_closed = Rc::new(Cell::new(false));
    let body = review_body(ask_btn, cancel_btn, btn_closed.clone());
    let dlg = review_dialog(
        bg_btn,
        sheet_id,
        head_id,
        body,
        bg_clicks.clone(),
        cancels.clone(),
    );
    let mut app = App::with_id_map(Box::new(dlg), Theme::light(), ids);
    app.resize(Size::new(640.0, 360.0), 1.0);
    let _ = app.set_focus(Some(bg_btn));
    Fix {
        app,
        bg_btn,
        sheet_id,
        head_id,
        ask_btn,
        cancel_btn,
        bg_clicks,
        cancels,
        btn_closed,
    }
}

fn open_fix(f: &mut Fix) -> NodeId {
    let mut target = f.bg_btn;
    let _ = f.app.update_root(|root, _| {
        let d = (root as &mut dyn Any).downcast_mut::<Dialog>().unwrap();
        target = d.open_from(Some(f.bg_btn));
    });
    target
}

#[test]
fn dialog_focuses_heading_isolates_background_and_traps_keys() {
    let mut f = build_fix();
    assert_eq!(open_fix(&mut f), f.head_id);
    assert!(!f.app.is_locked() && f.app.focus() == Some(f.head_id));
    let snap = f.app.a11y_snapshot();
    snap.validate().expect("open modal validates");
    let sheet = snap.node(f.sheet_id).unwrap();
    assert!(sheet.role == Role::AlertDialog && sheet.states.contains(States::MODAL));
    assert!(has_state(&f.app, f.bg_btn, States::INACCESSIBLE));
    assert_eq!(
        f.app.perform_a11y(f.bg_btn, A11yAction::Press, None).0,
        A11yResult::Rejected
    );
    let ev = Event::MouseDown {
        at: Point::new(4.0, 4.0),
        button: MouseButton::Left,
        mods: Mods::NONE,
        clicks: 1,
    };
    assert!(f.app.handle_event(ev).0 == Handled::Yes && f.bg_clicks.get() == 0);
    let cmd = Mods {
        cmd: true,
        ..Mods::NONE
    };
    assert_eq!(f.app.handle_event(key(Key::F6, Mods::NONE)).0, Handled::Yes);
    assert_eq!(f.app.handle_event(key(Key::Char('1'), cmd)).0, Handled::Yes);
    assert_eq!(f.app.handle_event(Event::MenuCommand(9)).0, Handled::Yes);
}

#[test]
fn dialog_tabs_within_sheet_and_restores_opener_on_escape_and_a11y() {
    let mut f = build_fix();
    let _ = open_fix(&mut f);
    for want in [f.ask_btn, f.cancel_btn, f.head_id] {
        f.app.handle(key(Key::Tab, Mods::NONE));
        assert_eq!(f.app.focus(), Some(want));
    }
    f.app.handle(key(Key::Escape, Mods::NONE));
    assert!(f.cancels.get() == 1 && f.app.focus() == Some(f.bg_btn));
    assert!(f.app.a11y_snapshot().node(f.sheet_id).is_none());
    let _ = open_fix(&mut f);
    let live = node_by_role(&f.app, Role::AlertDialog);
    let res = f.app.perform_a11y(live, A11yAction::Cancel, None).0;
    assert!(res == A11yResult::Handled && f.cancels.get() == 2);
    assert_eq!(f.app.focus(), Some(f.bg_btn));
}

#[test]
fn dialog_close_button_restores_opener_without_locking() {
    let mut f = build_fix();
    let _ = open_fix(&mut f);
    let live_cancel = node_by_name(&f.app, "Cancel");
    let res = f.app.perform_a11y(live_cancel, A11yAction::Press, None).0;
    assert!(res == A11yResult::Handled && f.btn_closed.get());
    let _ = f.app.update_root(|r, _| {
        let _ = (r as &mut dyn Any)
            .downcast_mut::<Dialog>()
            .unwrap()
            .close();
    });
    assert!(f.app.focus() == Some(f.bg_btn) && !f.app.is_locked());
}

#[test]
fn dialog_scrolls_at_200_percent_and_keeps_tabbed_control_in_view() {
    let mut ids = NodeIdMap::new();
    let last_id = id(&mut ids, "last-btn");
    let mut col = Column::new().gap(12.0);
    for i in 0..8 {
        let btn = Button::new(format!("Item {i}"));
        col = col.push(if i == 7 { btn.with_id(last_id) } else { btn });
    }
    let mut dlg = Dialog::new(Button::new("BG"), col).title("Long form");
    let first = dlg.open_from(None);
    let mut app = App::with_id_map(Box::new(dlg), Theme::light().with_text_scale(2.0), ids);
    app.resize(Size::new(420.0, 220.0), 1.0);
    let _ = app.set_focus(Some(first));
    for _ in 0..7 {
        app.handle(key(Key::Tab, Mods::NONE));
    }
    assert_eq!(app.focus(), Some(last_id));
    let d = (app.root() as &dyn Any).downcast_ref::<Dialog>().unwrap();
    assert!(d.max_scroll() > 0.0 && d.scroll_offset() > 0.0);
    app.a11y_snapshot()
        .validate()
        .expect("scrolled dialog validates");
}

#[test]
fn table_header_triggers_column_width_request_and_sets_width() {
    let mut ids = NodeIdMap::new();
    let req = Rc::new(RefCell::new(Vec::new()));
    let log = req.clone();
    let tbl = Table::new(two_cols(), Box::new(SmallModel))
        .with_id(id(&mut ids, "tbl"))
        .on_header_width_request(move |c, w| log.borrow_mut().push((c, w)));
    let hdr_row = tbl.header_row_id();
    let mut app = App::with_id_map(Box::new(tbl), Theme::light(), ids);
    app.resize(Size::new(400.0, 180.0), 1.0);
    let _ = app.set_focus(Some(hdr_row));
    app.handle(key(
        Key::F10,
        Mods {
            shift: true,
            ..Mods::NONE
        },
    ));
    assert_eq!(*req.borrow(), vec![(0, 120.0)]);
    let h1 = node_by_name(&app, "Amount");
    let act = A11yAction::Custom(SET_COLUMN_WIDTH_ACTION.into());
    assert_eq!(app.perform_a11y(h1, act, None).0, A11yResult::Handled);
    assert_eq!(*req.borrow(), vec![(0, 120.0), (1, 140.0)]);
    let _ = app.update_root(|r, _| {
        let t = (r as &mut dyn Any).downcast_mut::<Table>().unwrap();
        assert!(t.set_column_width_points(1, 200.0) && t.column_widths()[1] == 200.0);
    });
}

#[test]
fn column_width_dialog_rejects_bad_input_and_accepts_valid_width() {
    let mut ids = NodeIdMap::new();
    let (fid, ok_id) = (id(&mut ids, "cw-field"), id(&mut ids, "cw-ok"));
    let applied = Rc::new(Cell::new(None));
    let log = applied.clone();
    let cw = ColumnWidthDialog::new("Amount", 140.0)
        .field_id(fid)
        .confirm_id(ok_id)
        .on_confirm(move |_, w, _| log.set(Some(w)));
    let mut app = App::with_id_map(Box::new(cw), Theme::light(), ids);
    app.resize(Size::new(360.0, 180.0), 1.0);
    let bad = Some(A11yValue::Text("5".into()));
    let _ = app.perform_a11y(fid, A11yAction::SetText, bad);
    let (_, fx) = app.perform_a11y(ok_id, A11yAction::Press, None);
    assert!(applied.get().is_none() && fx.iter().any(|e| matches!(e, AppEffect::Announce(_))));
    assert!(has_state(&app, fid, States::INVALID));
    let ok = Some(A11yValue::Text("240".into()));
    let _ = app.perform_a11y(fid, A11yAction::SetText, ok);
    let _ = app.perform_a11y(ok_id, A11yAction::Press, None);
    assert!(applied.get() == Some(240.0) && !has_state(&app, fid, States::INVALID));
}

fn cancel_position(kind: DialogKind, padding: f32, escape: bool) -> Point {
    use ofw_ui::{MenuEntry, MenuSpec};
    let mut ids = NodeIdMap::new();
    let sheet = id(&mut ids, "cancel-position");
    let mut dialog = Dialog::new(Button::new("Behind"), Button::new("Close"))
        .kind(kind)
        .sheet_id(sheet)
        .on_cancel(|w, cx| {
            let spec = MenuSpec {
                items: vec![MenuEntry::Separator],
            };
            cx.show_menu(w, spec, Point::new(4.0, 6.0));
        });
    let _ = dialog.open_from(None);
    let root = Column::new()
        .padding(Padding::all(padding))
        .push_flex(1.0, dialog);
    let mut app = App::with_id_map(Box::new(root), Theme::light(), ids);
    app.resize(Size::new(600.0, 400.0), 1.0);
    let effects = if escape {
        app.handle(key(Key::Escape, Mods::NONE))
    } else {
        app.perform_a11y(sheet, A11yAction::Cancel, None).1
    };
    menu_at(effects)
}

fn menu_at(effects: Vec<AppEffect>) -> Point {
    effects
        .into_iter()
        .find_map(|effect| match effect {
            AppEffect::ShowMenu { at, .. } => Some(at),
            _ => None,
        })
        .expect("cancel opened a menu")
}

#[test]
fn escape_uses_the_same_dialog_placement_as_accessible_cancel() {
    for kind in [DialogKind::Standard, DialogKind::Alert] {
        for inset in [0.0, 10.0] {
            let cancel = cancel_position(kind, inset, false);
            assert_eq!(cancel, Point::new(4.0 + inset, 6.0 + inset));
            assert_eq!(cancel_position(kind, inset, true), cancel);
        }
    }
}
