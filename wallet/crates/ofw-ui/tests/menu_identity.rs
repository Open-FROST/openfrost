#![forbid(unsafe_code)]

//! A saved opener must keep its own enabled command across a reorder.

use std::any::Any;

use ofw_ui::{A11yAction, A11yResult, App, Menu, MenuEntry, MenuSpec, Size, Theme};

fn submenu(opener: u32, enabled: u32) -> MenuEntry {
    let items = [1, 2].map(|id| MenuEntry::Item {
        id,
        title: format!("Run {id}"),
        key: None,
        enabled: enabled == id,
    });
    MenuEntry::Submenu {
        title: "More".into(),
        spec: MenuSpec {
            items: items.into(),
        }
        .with_submenu_id(opener),
    }
}

#[test]
fn saved_opener_follows_the_same_submenu_with_identical_command_trees() {
    let mut items = vec![submenu(10, 1), submenu(20, 2)];
    let menu = Menu::new(
        "Menu",
        MenuSpec {
            items: items.clone(),
        },
    );
    let mut app = App::new(Box::new(menu), Theme::light());
    app.resize(Size::new(640.0, 240.0), 1.0);
    let before = app.a11y_snapshot();
    let saved = before.nodes.iter().find(|n| n.actions.expand).unwrap().id;
    items.reverse();
    let _ = app.update_root(|root, _| {
        let menu = (root as &mut dyn Any).downcast_mut::<Menu>().unwrap();
        menu.set_spec(MenuSpec { items });
    });
    assert_eq!(
        app.perform_a11y(saved, A11yAction::Expand, None).0,
        A11yResult::Handled
    );
    let after = app.a11y_snapshot();
    let active = after
        .nodes
        .iter()
        .find(|n| n.actions.press && n.name.starts_with("Run"))
        .unwrap();
    assert_eq!(active.name, "Run 1");
}
