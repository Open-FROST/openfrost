#![forbid(unsafe_code)]

use std::any::Any;
use std::cell::Cell;
use std::rc::Rc;

use ofw_ui::{
    A11yAction, A11yBuilder, A11yKey, A11yNode, A11yResult, A11yValue, App, Button,
    ColumnWidthDialog, Dialog, Event, EventCx, Handled, Key, LayoutCx, Mods, NodeId, NodeIdMap,
    PaintCx, Point, Rect, Role, Size, States, TextField, Theme, Widget,
};

fn id(ids: &mut NodeIdMap, k: &str) -> NodeId {
    ids.id_for_key(A11yKey::widget(k))
}

struct A11yDialogHost {
    id: NodeId,
    trigger: NodeId,
    dlg: Dialog,
}

impl Widget for A11yDialogHost {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        self.dlg.layout(cx, max)
    }
    fn paint(&self, cx: &mut PaintCx) {
        cx.paint_child(
            Rect::from_origin_size(Point::ZERO, Size::new(400.0, 300.0)),
            &self.dlg,
        );
    }
    fn event(&mut self, _: &mut EventCx, _: &Event) -> Handled {
        Handled::No
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut btn = A11yNode::new(
            self.trigger,
            Role::Button,
            "Open",
            b.bounds(Size::new(80.0, 32.0)),
        );
        btn.states.insert(States::FOCUSABLE);
        btn.actions.press = true;
        let _ = b.add_leaf(btn);
        let _ = b.build_child(&self.dlg);
        None
    }
    fn focus_stops(&self) -> Vec<NodeId> {
        vec![self.trigger]
    }
    fn perform_a11y(&mut self, id: NodeId, action: A11yAction, _: Option<A11yValue>) -> A11yResult {
        if id == self.trigger && action == A11yAction::Press {
            let _ = self.dlg.open_from(Some(self.trigger));
            return A11yResult::Handled;
        }
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        vec![&self.dlg]
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![&mut self.dlg]
    }
}

#[test]
fn perform_a11y_opening_dialog_drains_post_layout_focus() {
    let mut ids = NodeIdMap::new();
    let (host, trig, ok) = (id(&mut ids, "h"), id(&mut ids, "t"), id(&mut ids, "ok"));
    let dlg = Dialog::new(Button::new("BG"), Button::new("Done").with_id(ok)).title("Opened");
    let root = A11yDialogHost {
        id: host,
        trigger: trig,
        dlg,
    };
    let mut app = App::with_id_map(Box::new(root), Theme::light(), ids);
    assert_eq!(
        app.perform_a11y(trig, A11yAction::Press, None).0,
        A11yResult::Handled
    );
    assert_eq!(app.focus(), Some(ok));
}

fn is_invalid(app: &App, fid: NodeId) -> bool {
    app.a11y_snapshot()
        .node(fid)
        .unwrap()
        .states
        .contains(States::INVALID)
}

#[test]
fn column_width_clears_error_on_edit_and_set_value() {
    let mut ids = NodeIdMap::new();
    let (fid, ok) = (id(&mut ids, "f"), id(&mut ids, "ok"));
    let got = Rc::new(Cell::new(None));
    let log = got.clone();
    let cw = ColumnWidthDialog::new("Col", 120.0)
        .with_range(20.2, 20.8)
        .field_id(fid)
        .confirm_id(ok)
        .on_confirm(move |_, w, _| log.set(Some(w)));
    let mut app = App::with_id_map(Box::new(cw), Theme::light(), ids);
    let _ = app.perform_a11y(fid, A11yAction::SetText, Some(A11yValue::Text("21".into())));
    let _ = app.perform_a11y(ok, A11yAction::Press, None);
    assert!(got.get().is_none());
    let y_err = app.a11y_snapshot().node(ok).unwrap().bounds.y;
    let _ = app.set_focus(Some(fid));
    let _ = app.handle(Event::Text("0".into()));
    assert!(app.a11y_snapshot().node(ok).unwrap().bounds.y < y_err);
    let _ = app.perform_a11y(ok, A11yAction::Press, None);
    let _ = app.update_root(|r, _| {
        (r.children_mut()[0] as &mut dyn Any)
            .downcast_mut::<TextField>()
            .unwrap()
            .set_value("21");
    });
    assert!(!is_invalid(&app, fid));
}

#[test]
fn column_width_clears_invalid_on_preedit_cancel() {
    let mut ids = NodeIdMap::new();
    let (fid, ok) = (id(&mut ids, "f"), id(&mut ids, "ok"));
    let cw = ColumnWidthDialog::new("Col", 120.0)
        .field_id(fid)
        .confirm_id(ok);
    let mut app = App::with_id_map(Box::new(cw), Theme::light(), ids);
    let _ = app.set_focus(Some(fid));
    let _ = app.handle(Event::ImePreedit {
        text: "2".into(),
        caret: 1,
    });
    let _ = app.perform_a11y(ok, A11yAction::Press, None);
    assert!(is_invalid(&app, fid));
    let _ = app.handle(Event::ImePreedit {
        text: String::new(),
        caret: 0,
    });
    assert!(!is_invalid(&app, fid));
}

#[test]
fn column_width_rejects_reversed_range() {
    let rev = ColumnWidthDialog::new("Rev", 100.0).with_range(100.0, 50.0);
    let mut app = App::new(Box::new(rev), Theme::light());
    let btn = app
        .a11y_snapshot()
        .nodes
        .iter()
        .find(|n| n.name == "Apply")
        .unwrap()
        .id;
    let _ = app.perform_a11y(btn, A11yAction::Press, None);
    assert!(app
        .a11y_snapshot()
        .nodes
        .iter()
        .any(|n| n.name == "Width error"));
}

/// `Ending` names one way to end a composition without changing the committed text.
#[derive(Clone, Copy, Debug)]
enum Ending {
    ArrowKey,
    EmptyCommit,
    EmptyTextInput,
    SameText,
    Caret,
}

fn end_composition(app: &mut App, fid: NodeId, how: Ending) {
    let key = |k| Event::Key {
        key: k,
        mods: Mods::NONE,
        down: true,
    };
    match how {
        Ending::ArrowKey => drop(app.handle(key(Key::Left))),
        Ending::EmptyCommit => drop(app.handle(Event::ImeCommit(String::new()))),
        Ending::EmptyTextInput => drop(app.handle(Event::Text(String::new()))),
        Ending::SameText => {
            let same = Some(A11yValue::Text("120".into()));
            drop(app.perform_a11y(fid, A11yAction::SetText, same));
        }
        Ending::Caret => drop(app.perform_a11y(fid, A11yAction::SetCaret(1), None)),
    }
}

#[test]
fn column_width_clears_the_composition_error_on_every_composition_end() {
    use Ending::*;
    for how in [ArrowKey, EmptyCommit, EmptyTextInput, SameText, Caret] {
        let mut ids = NodeIdMap::new();
        let (fid, ok) = (id(&mut ids, "f"), id(&mut ids, "ok"));
        let cw = ColumnWidthDialog::new("Col", 120.0)
            .field_id(fid)
            .confirm_id(ok);
        let mut app = App::with_id_map(Box::new(cw), Theme::light(), ids);
        let _ = app.set_focus(Some(fid));
        let _ = app.handle(Event::ImePreedit {
            text: "2".into(),
            caret: 1,
        });
        let _ = app.perform_a11y(ok, A11yAction::Press, None);
        assert!(is_invalid(&app, fid), "{how:?}: apply during composition");
        end_composition(&mut app, fid, how);
        assert!(!is_invalid(&app, fid), "{how:?} left the composition error");
    }
}

fn composing_width() -> (App, NodeId) {
    let (fid, ok) = (NodeId::next(), NodeId::next());
    let dialog = ColumnWidthDialog::new("Col", 120.)
        .field_id(fid)
        .confirm_id(ok)
        .with_validator(
            |s| {
                if s.contains('!') {
                    Err("Refused.")
                } else {
                    Ok(())
                }
            },
            &[],
        );
    let mut app = App::new(Box::new(dialog), Theme::light());
    let _ = app.set_focus(Some(fid));
    app.handle(Event::ImePreedit {
        text: "2".into(),
        caret: 1,
    });
    app.perform_a11y(ok, A11yAction::Press, None);
    (app, fid)
}

#[test]
fn a_refusal_ends_the_width_composition_error_on_every_path() {
    for native in [true, false] {
        let (mut app, fid) = composing_width();
        let composing = |app: &App| {
            app.a11y_snapshot()
                .nodes
                .iter()
                .any(|n| n.name == "Width error")
        };
        assert!(composing(&app));
        if native {
            assert!(app.refuse_ime_edit("!", None, false).is_some());
        } else {
            let _ = app.update_root(|r, _| {
                (r.children_mut()[0] as &mut dyn Any)
                    .downcast_mut::<TextField>()
                    .unwrap()
                    .set_value("!");
            });
        }
        assert!(!composing(&app));
        let snapshot = app.a11y_snapshot();
        let field = snapshot.node(fid).unwrap();
        assert_eq!(field.description.as_deref(), Some("Refused."));
    }
}
