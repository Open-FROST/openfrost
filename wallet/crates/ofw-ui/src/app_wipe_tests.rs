//! These tests check that the ids of removed secure widgets stay retired only until the bridge
//! releases their nodes, and that late text to a removed secure field is wiped until then.

use std::any::Any;

use super::super::App;
use crate::event::Event;
use crate::geometry::Size;
use crate::theme::Theme;
use crate::widgets::{Button, Dialog, SecureTextField};

const REPLACEMENTS: usize = 40;

fn dialog_app() -> App {
    let mut dlg = Dialog::new(Button::new("BG"), SecureTextField::new(32)).title("PIN");
    let _ = dlg.open_from(None);
    let mut app = App::new(Box::new(dlg), Theme::light());
    app.resize(Size::new(400.0, 300.0), 1.0);
    app
}

/// `replace_field` swaps the dialog's secure field for a fresh one and returns the old field's id.
fn replace_field(app: &mut App) -> crate::access::NodeId {
    let mut old = None;
    let _ = app.update_root(|r, _| {
        let dlg = (r as &mut dyn Any).downcast_mut::<Dialog>().unwrap();
        old = Some(dlg.content().id());
        dlg.set_content(SecureTextField::new(32));
    });
    old.unwrap()
}

#[test]
fn retired_secure_ids_last_until_the_bridge_releases_them() {
    let mut app = dialog_app();
    for _ in 0..REPLACEMENTS {
        let old = replace_field(&mut app);
        let mut late = Event::Text("pin".into());
        let _ = app.deliver_to_mut(old, &mut late);
        assert_eq!(late, Event::Text(String::new()), "late text before release");
        let gone = app.id_map().pending_release();
        app.release_destroyed_a11y(&gone);
    }
    assert!(
        app.retired_secure.is_empty(),
        "{} ids stay retired",
        app.retired_secure.len()
    );
}

fn dlg_mut(r: &mut dyn crate::widget::Widget) -> &mut Dialog {
    (r as &mut dyn Any).downcast_mut::<Dialog>().unwrap()
}

fn release_pending(app: &mut App) {
    let gone = app.id_map().pending_release();
    app.release_destroyed_a11y(&gone);
}

#[test]
fn a_field_reopened_before_the_bridge_drains_leaves_no_retired_id_behind() {
    let mut app = dialog_app();
    for _ in 0..REPLACEMENTS {
        let _ = app.update_root(|r, _| {
            let _ = dlg_mut(r).close();
        });
        let _ = app.update_root(|r, _| {
            let _ = dlg_mut(r).open_from(None);
        });
        release_pending(&mut app);
        let _ = replace_field(&mut app);
        release_pending(&mut app);
    }
    assert!(
        app.retired_secure.is_empty(),
        "{} ids stay retired",
        app.retired_secure.len()
    );
}
