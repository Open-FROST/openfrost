//! This module translates [`MenuSpec`] context menus and built-in macOS menu bar commands.

use std::ffi::CStr;

use ofw_ui::{Event, Key, MenuEntry, MenuSpec, Mods};

use crate::events::{key_to_equivalent, mods_to_flags};
use crate::menu_bar::build_default_menu_bar;
use crate::wipe::WipeString;

/// This constant identifies the Settings item (`⌘,`) in the App menu.
pub const CMD_SETTINGS: u32 = 2;
/// This constant identifies the Cut item (`⌘X`) in the Edit menu.
pub const CMD_CUT: u32 = 8;
/// This constant identifies the Copy item (`⌘C`) in the Edit menu.
pub const CMD_COPY: u32 = 9;
/// This constant identifies the Paste item (`⌘V`) in the Edit menu.
pub const CMD_PASTE: u32 = 10;
/// This constant identifies the Select All item (`⌘A`) in the Edit menu.
pub const CMD_SELECT_ALL: u32 = 11;
/// This constant identifies the Help item in the Help menu.
pub const CMD_HELP: u32 = 15;
/// This constant identifies the Bigger item (`⌘+` or `⌘=`) in the View menu.
pub const CMD_BIGGER: u32 = 16;
/// This constant identifies the Smaller item (`⌘−`) in the View menu.
pub const CMD_SMALLER: u32 = 17;
/// This constant identifies the Actual Size item (`⌘0`) in the View menu.
pub const CMD_ACTUAL_SIZE: u32 = 18;

const CMD: Mods = Mods {
    shift: false,
    ctrl: false,
    alt: false,
    cmd: true,
};

/// `StandardAction` names a built-in AppKit application or responder-chain menu selector.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StandardAction {
    /// This action invokes `orderFrontStandardAboutPanel:` on `NSApp`.
    About,
    /// This action invokes `hide:` on `NSApp`.
    Hide,
    /// This action invokes `hideOtherApplications:` on `NSApp`.
    HideOthers,
    /// This action invokes `unhideAllApplications:` on `NSApp`.
    ShowAll,
    /// This action invokes `terminate:` on `NSApp`.
    Quit,
    /// This action invokes `performClose:` on the responder chain.
    CloseWindow,
    /// This action invokes `toggleFullScreen:` on the responder chain.
    FullScreen,
    /// This action invokes `performMiniaturize:` on the responder chain.
    Minimize,
    /// This action invokes `performZoom:` on the responder chain.
    Zoom,
}

impl StandardAction {
    /// `ALL` lists every standard action, so the menu target can answer each one's selector.
    pub const ALL: [StandardAction; 9] = [
        StandardAction::About,
        StandardAction::Hide,
        StandardAction::HideOthers,
        StandardAction::ShowAll,
        StandardAction::Quit,
        StandardAction::CloseWindow,
        StandardAction::FullScreen,
        StandardAction::Minimize,
        StandardAction::Zoom,
    ];

    /// `selector` names the AppKit selector this action invokes.
    pub fn selector(self) -> &'static CStr {
        match self {
            StandardAction::About => c"orderFrontStandardAboutPanel:",
            StandardAction::Hide => c"hide:",
            StandardAction::HideOthers => c"hideOtherApplications:",
            StandardAction::ShowAll => c"unhideAllApplications:",
            StandardAction::Quit => c"terminate:",
            StandardAction::CloseWindow => c"performClose:",
            StandardAction::FullScreen => c"toggleFullScreen:",
            StandardAction::Minimize => c"performMiniaturize:",
            StandardAction::Zoom => c"performZoom:",
        }
    }

    /// `targets_app` reports whether `NSApp` receives this action; the others go along the
    /// responder chain, as a nil-targeted menu item's action does.
    pub fn targets_app(self) -> bool {
        matches!(
            self,
            StandardAction::About
                | StandardAction::Hide
                | StandardAction::HideOthers
                | StandardAction::ShowAll
                | StandardAction::Quit
        )
    }
}

/// `MenuAction` separates native AppKit selectors, menu-bar commands and caller context ids.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuAction {
    /// This variant invokes a built-in AppKit selector on `NSApp` or the responder chain.
    Standard(StandardAction),
    /// The host handles text size directly and routes widget commands via [`menu_command_event`].
    MenuBar(u32),
    /// This variant delivers [`Event::MenuCommand`] for an entry in a caller's [`MenuSpec`].
    Context(u32),
}

/// `MacMenuItem` is the platform-free descriptor used to build an `NSMenuItem`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MacMenuItem {
    /// This variant draws a menu separator line.
    Separator,
    /// This variant holds a nested submenu entry and its translated child items.
    Submenu {
        /// This field holds the submenu label.
        title: String,
        /// This list holds the translated child items.
        items: Vec<MacMenuItem>,
    },
    /// This variant holds an actionable menu item with shortcut, state and action kind.
    Action {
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
        /// This field names the action triggered when the item is chosen.
        action: MenuAction,
    },
}

/// `default_menu_bar` builds the standard macOS menu bar items for `app_name`.
pub fn default_menu_bar(app_name: &str) -> Vec<MacMenuItem> {
    build_default_menu_bar(app_name)
}

/// `translate_menu_spec` converts a caller's [`MenuSpec`] into context [`MacMenuItem`]s.
pub fn translate_menu_spec(spec: &MenuSpec) -> Vec<MacMenuItem> {
    spec.items.iter().map(translate_entry).collect()
}

/// `has_popup_items` reports whether `items` holds any entry other than separators.
pub fn has_popup_items(items: &[MacMenuItem]) -> bool {
    items
        .iter()
        .any(|item| !matches!(item, MacMenuItem::Separator))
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
        } => translate_context_action(*id, title, *key, *enabled, false),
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
        } => translate_context_action(*id, title, *key, *enabled, *checked),
    }
}

fn translate_context_action(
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
        title: title.to_string(),
        key_equivalent,
        modifier_mask,
        enabled,
        checked,
        action: MenuAction::Context(id),
    }
}

/// `is_edit_menu_command` reports whether `command_id` is Cut, Copy, Paste or Select All.
pub fn is_edit_menu_command(command_id: u32) -> bool {
    matches!(command_id, CMD_CUT | CMD_COPY | CMD_PASTE | CMD_SELECT_ALL)
}

/// `edit_shortcut_command` maps `⌘X`, `⌘C`, `⌘V` and `⌘A` key presses to Edit menu command ids.
pub fn edit_shortcut_command(ev: Option<&Event>) -> Option<u32> {
    let Some(Event::Key {
        key: Key::Char(ch),
        mods,
        down: true,
    }) = ev
    else {
        return None;
    };
    if *mods != CMD {
        return None;
    }
    match *ch {
        'x' => Some(CMD_CUT),
        'c' => Some(CMD_COPY),
        'v' => Some(CMD_PASTE),
        'a' => Some(CMD_SELECT_ALL),
        _ => None,
    }
}

/// `is_paste_shortcut` reports whether `ev` is the standard `⌘V` paste key press.
pub fn is_paste_shortcut(ev: Option<&Event>) -> bool {
    edit_shortcut_command(ev) == Some(CMD_PASTE)
}

/// `menu_command_event` maps a built-in menu bar command and pasteboard text to an [`Event`]. It
/// wipes pasteboard text that a command other than a non-empty paste leaves unused.
pub fn menu_command_event(command_id: u32, clipboard_text: Option<String>) -> Option<Event> {
    let mut clip = clipboard_text.map(WipeString::new);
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
        CMD_PASTE => clip
            .as_mut()
            .filter(|text| !text.is_empty())
            .map(|text| Event::Paste(text.take())),
        _ => None,
    }
}

/// `menu_action_event` maps a chosen [`MenuAction`] and optional pasteboard text to an [`Event`],
/// wiping pasteboard text the action leaves unused.
pub fn menu_action_event(action: MenuAction, clipboard_text: Option<String>) -> Option<Event> {
    let mut clip = clipboard_text.map(WipeString::new);
    match action {
        MenuAction::Standard(_) => None,
        MenuAction::MenuBar(id) => menu_command_event(id, clip.as_mut().map(WipeString::take)),
        MenuAction::Context(id) => Some(Event::MenuCommand(id)),
    }
}
