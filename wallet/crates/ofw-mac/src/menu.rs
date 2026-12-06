//! This module builds and translates [`MenuSpec`] trees for the native macOS `NSMenu` bar.

use ofw_ui::{Event, Key, MenuEntry, MenuSpec, Mods};

use crate::events::{key_to_equivalent, mods_to_flags};

/// Command id for the About item in the App menu.
pub const CMD_ABOUT: u32 = 1;
/// Command id for the Settings item (`⌘,`) in the App menu.
pub const CMD_SETTINGS: u32 = 2;
/// Command id for the Hide item (`⌘H`) in the App menu.
pub const CMD_HIDE: u32 = 3;
/// Command id for the Hide Others item (`⌥⌘H`) in the App menu.
pub const CMD_HIDE_OTHERS: u32 = 4;
/// Command id for the Show All item in the App menu.
pub const CMD_SHOW_ALL: u32 = 5;
/// Command id for the Quit item (`⌘Q`) in the App menu.
pub const CMD_QUIT: u32 = 6;
/// Command id for the Close Window item (`⌘W`) in the File menu.
pub const CMD_CLOSE_WINDOW: u32 = 7;
/// Command id for the Cut item (`⌘X`) in the Edit menu.
pub const CMD_CUT: u32 = 8;
/// Command id for the Copy item (`⌘C`) in the Edit menu.
pub const CMD_COPY: u32 = 9;
/// Command id for the Paste item (`⌘V`) in the Edit menu.
pub const CMD_PASTE: u32 = 10;
/// Command id for the Select All item (`⌘A`) in the Edit menu.
pub const CMD_SELECT_ALL: u32 = 11;
/// Command id for the Full Screen item (`⌃⌘F`) in the View menu.
pub const CMD_FULL_SCREEN: u32 = 12;
/// Command id for the Minimize item (`⌘M`) in the Window menu.
pub const CMD_MINIMIZE: u32 = 13;
/// Command id for the Zoom item in the Window menu.
pub const CMD_ZOOM: u32 = 14;
/// Command id for the Help item in the Help menu.
pub const CMD_HELP: u32 = 15;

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

/// `StandardAction` names a built-in AppKit application or responder-chain menu selector.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StandardAction {
    /// Invokes `orderFrontStandardAboutPanel:` on `NSApp`.
    About,
    /// Invokes `hide:` on `NSApp`.
    Hide,
    /// Invokes `hideOtherApplications:` on `NSApp`.
    HideOthers,
    /// Invokes `unhideAllApplications:` on `NSApp`.
    ShowAll,
    /// Invokes `terminate:` on `NSApp`.
    Quit,
    /// Invokes `performClose:` on the responder chain.
    CloseWindow,
    /// Invokes `toggleFullScreen:` on the responder chain.
    FullScreen,
    /// Invokes `performMiniaturize:` on the responder chain.
    Minimize,
    /// Invokes `performZoom:` on the responder chain.
    Zoom,
}

/// `MacMenuItem` is the platform-free descriptor used to build an `NSMenuItem`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MacMenuItem {
    /// A menu separator line.
    Separator,
    /// A nested submenu entry with its translated child items.
    Submenu {
        /// This field holds the submenu label.
        title: String,
        /// This list holds the translated child items.
        items: Vec<MacMenuItem>,
    },
    /// An actionable menu item with shortcut, state and optional AppKit selector.
    Action {
        /// This identifier tags the menu item.
        id: u32,
        /// This field holds the visible item label.
        title: String,
        /// This field holds the AppKit `keyEquivalent` string.
        key_equivalent: String,
        /// This field holds the AppKit `NSEventModifierFlags` mask.
        modifier_mask: u64,
        /// This flag controls whether the item accepts clicks.
        enabled: bool,
        /// This flag controls whether the item shows a check mark.
        checked: bool,
        /// This field selects a built-in AppKit action when present.
        standard: Option<StandardAction>,
    },
}

/// `default_menu_bar` builds the standard macOS menu bar [`MenuSpec`] for `app_name`.
pub fn default_menu_bar(app_name: &str) -> MenuSpec {
    MenuSpec {
        items: vec![
            submenu(app_name, app_menu_items(app_name)),
            submenu(
                "File",
                vec![item(
                    CMD_CLOSE_WINDOW,
                    "Close Window",
                    Some((Key::Char('w'), CMD)),
                )],
            ),
            submenu("Edit", edit_menu_items()),
            submenu(
                "View",
                vec![item(
                    CMD_FULL_SCREEN,
                    "Enter Full Screen",
                    Some((Key::Char('f'), CTRL_CMD)),
                )],
            ),
            submenu(
                "Window",
                vec![
                    item(CMD_MINIMIZE, "Minimize", Some((Key::Char('m'), CMD))),
                    item(CMD_ZOOM, "Zoom", None),
                ],
            ),
            submenu(
                "Help",
                vec![item(CMD_HELP, &format!("{app_name} Help"), None)],
            ),
        ],
    }
}

fn app_menu_items(app_name: &str) -> Vec<MenuEntry> {
    vec![
        item(CMD_ABOUT, &format!("About {app_name}"), None),
        MenuEntry::Separator,
        item(CMD_SETTINGS, "Settings…", Some((Key::Char(','), CMD))),
        MenuEntry::Separator,
        item(
            CMD_HIDE,
            &format!("Hide {app_name}"),
            Some((Key::Char('h'), CMD)),
        ),
        item(
            CMD_HIDE_OTHERS,
            "Hide Others",
            Some((Key::Char('h'), ALT_CMD)),
        ),
        item(CMD_SHOW_ALL, "Show All", None),
        MenuEntry::Separator,
        item(
            CMD_QUIT,
            &format!("Quit {app_name}"),
            Some((Key::Char('q'), CMD)),
        ),
    ]
}

fn edit_menu_items() -> Vec<MenuEntry> {
    vec![
        item(CMD_CUT, "Cut", Some((Key::Char('x'), CMD))),
        item(CMD_COPY, "Copy", Some((Key::Char('c'), CMD))),
        item(CMD_PASTE, "Paste", Some((Key::Char('v'), CMD))),
        item(CMD_SELECT_ALL, "Select All", Some((Key::Char('a'), CMD))),
    ]
}

fn item(id: u32, title: &str, key: Option<(Key, Mods)>) -> MenuEntry {
    MenuEntry::Item {
        id,
        title: title.to_string(),
        key,
        enabled: true,
    }
}

fn submenu(title: &str, items: Vec<MenuEntry>) -> MenuEntry {
    MenuEntry::Submenu {
        title: title.to_string(),
        spec: MenuSpec { items },
    }
}

/// `translate_menu_spec` converts a [`MenuSpec`] into [`MacMenuItem`] descriptors.
pub fn translate_menu_spec(spec: &MenuSpec) -> Vec<MacMenuItem> {
    spec.items.iter().map(translate_entry).collect()
}

fn translate_entry(entry: &MenuEntry) -> MacMenuItem {
    match entry {
        MenuEntry::Separator => MacMenuItem::Separator,
        MenuEntry::Submenu { title, spec } => MacMenuItem::Submenu {
            title: title.clone(),
            items: translate_menu_spec(spec),
        },
        MenuEntry::Item {
            id,
            title,
            key,
            enabled,
        } => translate_action(*id, title, *key, *enabled, false),
        MenuEntry::CheckItem {
            id,
            title,
            key,
            enabled,
            checked,
        }
        | MenuEntry::RadioItem {
            id,
            title,
            key,
            enabled,
            checked,
        } => translate_action(*id, title, *key, *enabled, *checked),
    }
}

fn translate_action(
    id: u32,
    title: &str,
    key: Option<(Key, Mods)>,
    enabled: bool,
    checked: bool,
) -> MacMenuItem {
    let (key_equivalent, modifier_mask) =
        match key.and_then(|(k, m)| Some((key_to_equivalent(k)?, m))) {
            Some((eq, mods)) => (eq, mods_to_flags(mods)),
            None => (String::new(), 0),
        };
    MacMenuItem::Action {
        id,
        title: title.to_string(),
        key_equivalent,
        modifier_mask,
        enabled,
        checked,
        standard: standard_action(id),
    }
}

fn standard_action(id: u32) -> Option<StandardAction> {
    match id {
        CMD_ABOUT => Some(StandardAction::About),
        CMD_HIDE => Some(StandardAction::Hide),
        CMD_HIDE_OTHERS => Some(StandardAction::HideOthers),
        CMD_SHOW_ALL => Some(StandardAction::ShowAll),
        CMD_QUIT => Some(StandardAction::Quit),
        CMD_CLOSE_WINDOW => Some(StandardAction::CloseWindow),
        CMD_FULL_SCREEN => Some(StandardAction::FullScreen),
        CMD_MINIMIZE => Some(StandardAction::Minimize),
        CMD_ZOOM => Some(StandardAction::Zoom),
        _ => None,
    }
}

/// `menu_command_event` maps a custom menu command id and optional clipboard text to an [`Event`].
pub fn menu_command_event(command_id: u32, clipboard_text: Option<String>) -> Option<Event> {
    let cmd_key = |c: char| Event::Key {
        key: Key::char(c),
        mods: CMD,
        down: true,
    };
    match command_id {
        CMD_CUT => Some(cmd_key('x')),
        CMD_COPY => Some(cmd_key('c')),
        CMD_SELECT_ALL => Some(cmd_key('a')),
        CMD_SETTINGS => Some(cmd_key(',')),
        CMD_PASTE => match clipboard_text {
            Some(text) if !text.is_empty() => Some(Event::Text(text)),
            _ => Some(cmd_key('v')),
        },
        _ => None,
    }
}
