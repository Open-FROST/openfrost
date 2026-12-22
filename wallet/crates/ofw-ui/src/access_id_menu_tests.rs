//! Submenu keys must not multiply a long title by the command count.
use super::A11yKey;
use crate::{A11yAction, A11yResult, App, Menu, MenuEntry, MenuSpec, Role, Theme};

fn key_bytes(key: &A11yKey) -> usize {
    match key {
        A11yKey::Widget(name) => name.len(),
        A11yKey::Model { kind, .. } => kind.len(),
        A11yKey::Part { parent, part } => part.len() + key_bytes(parent),
    }
}

fn long_menu() -> Menu {
    let items = (0..128)
        .map(|id| MenuEntry::Item {
            id,
            title: format!("Item {id}"),
            key: None,
            enabled: true,
        })
        .collect();
    let opener = MenuEntry::Submenu {
        title: "x".repeat(65_536),
        spec: MenuSpec { items }.with_submenu_id(1),
    };
    Menu::new(
        "Actions",
        MenuSpec {
            items: vec![opener],
        },
    )
}

#[test]
fn submenu_children_have_compact_keys() {
    const CHILD_KEY_BYTES: usize = 128;
    let mut app = App::new(Box::new(long_menu()), Theme::light());
    let before = app.a11y_snapshot();
    let opener = before.nodes.iter().find(|n| n.actions.expand).unwrap();
    assert!(key_bytes(&app.id_map().reverse[&opener.id]) < 65_536);
    let (result, _) = app.perform_a11y(opener.id, A11yAction::Expand, None);
    assert_eq!(result, A11yResult::Handled);
    let after = app.a11y_snapshot();
    let children = after
        .nodes
        .iter()
        .filter(|n| n.role == Role::MenuItem && n.id != opener.id);
    let sizes: Vec<_> = children
        .map(|n| key_bytes(&app.id_map().reverse[&n.id]))
        .collect();
    assert_eq!(sizes.len(), 128);
    let largest = *sizes.iter().max().unwrap();
    assert!(
        largest <= CHILD_KEY_BYTES,
        "{largest} bytes in one child key"
    );
}
