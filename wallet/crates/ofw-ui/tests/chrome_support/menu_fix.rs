//! Menu specification fixtures shared by `tests/menu.rs` and `tests/chrome_goldens.rs`.

use ofw_ui::{MenuEntry, MenuSpec};

pub fn menu_item(id: u32, title: &str, enabled: bool) -> MenuEntry {
    MenuEntry::Item {
        id,
        title: title.into(),
        key: None,
        enabled,
    }
}

fn check_item(id: u32, title: &str, checked: bool) -> MenuEntry {
    MenuEntry::CheckItem {
        id,
        title: title.into(),
        key: None,
        enabled: true,
        checked,
    }
}

fn radio_item(id: u32, title: &str, checked: bool) -> MenuEntry {
    MenuEntry::RadioItem {
        id,
        title: title.into(),
        key: None,
        enabled: true,
        checked,
    }
}

pub fn sample_menu_spec() -> MenuSpec {
    let sub = MenuSpec {
        items: vec![
            menu_item(10, "PSBT file", true),
            menu_item(11, "QR code", true),
        ],
    };
    MenuSpec {
        items: vec![
            menu_item(1, "Copy address", true),
            MenuEntry::Separator,
            menu_item(2, "Disabled", false),
            check_item(3, "Freeze coin", true),
            radio_item(4, "Sort newest", true),
            MenuEntry::Submenu {
                title: "Export".into(),
                spec: sub.with_submenu_id(1),
            },
        ],
    }
}
