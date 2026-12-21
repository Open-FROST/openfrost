//! This module builds the built-in macOS application menu bar descriptors.

use ofw_ui::{Key, Mods};

use crate::events::{key_to_equivalent, mods_to_flags};
use crate::menu::{
    MacMenuItem, MenuAction, StandardAction, CMD_ACTUAL_SIZE, CMD_BIGGER, CMD_COPY, CMD_CUT,
    CMD_HELP, CMD_PASTE, CMD_SELECT_ALL, CMD_SETTINGS, CMD_SMALLER,
};

const CMD: Mods = Mods {
    shift: false,
    ctrl: false,
    alt: false,
    cmd: true,
};
const ALT_CMD: Mods = Mods {
    shift: false,
    ctrl: false,
    alt: true,
    cmd: true,
};
const CTRL_CMD: Mods = Mods {
    shift: false,
    ctrl: true,
    alt: false,
    cmd: true,
};

pub(crate) fn build_default_menu_bar(app_name: &str) -> Vec<MacMenuItem> {
    vec![
        submenu(app_name, app_menu_items(app_name)),
        submenu(
            "File",
            vec![std_item(
                "Close Window",
                Some((Key::Char('w'), CMD)),
                StandardAction::CloseWindow,
            )],
        ),
        submenu("Edit", edit_menu_items()),
        submenu("View", view_menu_items()),
        submenu("Window", window_menu_items()),
        submenu(
            "Help",
            vec![bar_item(&format!("{app_name} Help"), None, CMD_HELP)],
        ),
    ]
}

fn app_menu_items(app_name: &str) -> Vec<MacMenuItem> {
    vec![
        std_item(&format!("About {app_name}"), None, StandardAction::About),
        MacMenuItem::Separator,
        bar_item("Settings…", Some((Key::Char(','), CMD)), CMD_SETTINGS),
        MacMenuItem::Separator,
        std_item(
            &format!("Hide {app_name}"),
            Some((Key::Char('h'), CMD)),
            StandardAction::Hide,
        ),
        std_item(
            "Hide Others",
            Some((Key::Char('h'), ALT_CMD)),
            StandardAction::HideOthers,
        ),
        std_item("Show All", None, StandardAction::ShowAll),
        MacMenuItem::Separator,
        std_item(
            &format!("Quit {app_name}"),
            Some((Key::Char('q'), CMD)),
            StandardAction::Quit,
        ),
    ]
}

fn edit_menu_items() -> Vec<MacMenuItem> {
    vec![
        bar_item("Cut", Some((Key::Char('x'), CMD)), CMD_CUT),
        bar_item("Copy", Some((Key::Char('c'), CMD)), CMD_COPY),
        bar_item("Paste", Some((Key::Char('v'), CMD)), CMD_PASTE),
        bar_item("Select All", Some((Key::Char('a'), CMD)), CMD_SELECT_ALL),
    ]
}

fn view_menu_items() -> Vec<MacMenuItem> {
    vec![
        bar_item("Bigger", Some((Key::Char('+'), CMD)), CMD_BIGGER),
        bar_item("Bigger", Some((Key::Char('='), CMD)), CMD_BIGGER),
        bar_item("Smaller", Some((Key::Char('-'), CMD)), CMD_SMALLER),
        bar_item("Actual Size", Some((Key::Char('0'), CMD)), CMD_ACTUAL_SIZE),
        MacMenuItem::Separator,
        std_item(
            "Enter Full Screen",
            Some((Key::Char('f'), CTRL_CMD)),
            StandardAction::FullScreen,
        ),
    ]
}

fn window_menu_items() -> Vec<MacMenuItem> {
    vec![
        std_item(
            "Minimize",
            Some((Key::Char('m'), CMD)),
            StandardAction::Minimize,
        ),
        std_item("Zoom", None, StandardAction::Zoom),
    ]
}

fn std_item(title: &str, key: Option<(Key, Mods)>, standard: StandardAction) -> MacMenuItem {
    make_item(title, key, MenuAction::Standard(standard))
}

fn bar_item(title: &str, key: Option<(Key, Mods)>, id: u32) -> MacMenuItem {
    make_item(title, key, MenuAction::MenuBar(id))
}

fn make_item(title: &str, key: Option<(Key, Mods)>, action: MenuAction) -> MacMenuItem {
    let (key_equivalent, modifier_mask) =
        match key.and_then(|(k, m)| Some((key_to_equivalent(k)?, m))) {
            Some((eq, mods)) => (eq, mods_to_flags(mods)),
            None => (String::new(), 0),
        };
    MacMenuItem::Action {
        title: title.to_string(),
        key_equivalent,
        modifier_mask,
        enabled: true,
        checked: false,
        action,
    }
}

fn submenu(title: &str, items: Vec<MacMenuItem>) -> MacMenuItem {
    MacMenuItem::Submenu {
        title: title.to_string(),
        items,
    }
}
