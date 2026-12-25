#![forbid(unsafe_code)]

//! A dialog that another modal covers, a popup menu or a second dialog, offers no fallback
//! heading stop. Modal isolation made its heading inaccessible, and an inaccessible node exposes
//! no action. Once the covering modal closes, the dialog offers its heading again.

use std::any::Any;

use ofw_ui::{
    App, Button, Dialog, Event, Key, Label, MenuEntry, MenuLayer, MenuSpec, Mods, Point, Role,
    Size, States, Theme, Widget,
};

/// `assert_heading` validates the snapshot and checks whether the heading titled `title` is a
/// focus stop with a focus action, as `offered` says.
fn assert_heading(app: &App, title: &str, offered: bool, when: &str) {
    let snap = app.a11y_snapshot();
    if let Err(err) = snap.validate() {
        panic!("{when}: the snapshot is invalid: {err:?}");
    }
    let node = snap
        .nodes
        .iter()
        .find(|n| n.role == Role::Heading && n.name == title);
    let node = node.unwrap_or_else(|| panic!("{when}: no heading {title}"));
    let focusable = node.states.contains(States::FOCUSABLE);
    assert_eq!(focusable, offered, "{when}: {title} heading focusable");
    assert_eq!(
        node.actions.focus, offered,
        "{when}: {title} heading focus action"
    );
}

/// `quiet_dialog` opens a dialog titled `title` over `background`, with a body that holds no stop.
fn quiet_dialog(background: impl Widget + 'static, title: &str) -> Dialog {
    let mut dlg = Dialog::new(background, Label::new("Nothing to review")).title(title);
    let _ = dlg.open_from(None);
    dlg
}

#[test]
fn a_dialog_under_a_popup_menu_offers_its_heading_only_once_the_menu_closes() {
    let mut layer = MenuLayer::new(quiet_dialog(Button::new("O"), "Review"));
    let spec = MenuSpec {
        items: vec![MenuEntry::Item {
            id: 1,
            title: "Copy".into(),
            key: None,
            enabled: true,
        }],
    };
    let _ = layer.open_at("Top", spec, Point::new(8.0, 8.0), None);
    let mut app = App::new(Box::new(layer), Theme::light());
    app.resize(Size::new(500.0, 300.0), 1.0);
    assert_heading(&app, "Review", false, "under the popup");
    let _ = app.handle(Event::Key {
        key: Key::Escape,
        mods: Mods::NONE,
        down: true,
    });
    assert_heading(&app, "Review", true, "popup closed");
    assert_focused_heading(&app);
}

#[test]
fn a_dialog_under_a_second_dialog_offers_its_heading_only_once_that_dialog_closes() {
    let lower = quiet_dialog(Button::new("O"), "Lower");
    let mut app = App::new(Box::new(quiet_dialog(lower, "Upper")), Theme::light());
    app.resize(Size::new(500.0, 300.0), 1.0);
    assert_heading(&app, "Upper", true, "both open");
    assert_heading(&app, "Lower", false, "both open");
    let _ = app.update_root(|r, _| {
        let _ = (r as &mut dyn Any)
            .downcast_mut::<Dialog>()
            .unwrap()
            .close();
    });
    assert_heading(&app, "Lower", true, "upper closed");
    assert_focused_heading(&app);
}

#[test]
fn opening_behind_another_dialog_defers_heading_focus_until_uncover() {
    let heading = ofw_ui::NodeId::next();
    let opener = Button::new("Open");
    let id = opener.id();
    let lower = Dialog::new(opener, Label::new("Nothing")).heading_id(heading);
    let mut upper = Dialog::new(lower, Label::new("Upper"));
    let _ = upper.open_from(Some(id));
    let mut app = App::new(Box::new(upper), Theme::light());
    let _ = app.update_root(|root, _| {
        let upper = (root as &mut dyn Any).downcast_mut::<Dialog>().unwrap();
        let bg = upper.background_mut() as &mut dyn Any;
        let _ = bg.downcast_mut::<Dialog>().unwrap().open_from(None);
    });
    let _ = app.update_root(|root, _| {
        let _ = (root as &mut dyn Any)
            .downcast_mut::<Dialog>()
            .unwrap()
            .close();
    });
    assert_heading(&app, "Dialog", true, "upper closed");
    assert_eq!(app.focus(), Some(heading));
    assert_eq!(app.a11y_snapshot().focus, Some(heading));
}

fn assert_focused_heading(app: &App) {
    let snap = app.a11y_snapshot();
    let heading = snap.nodes.iter().find(|n| n.role == Role::Heading).unwrap();
    assert_eq!(app.focus(), Some(heading.id));
    assert_eq!(snap.focus, Some(heading.id));
}
