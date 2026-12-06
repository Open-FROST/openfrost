//! This module defines platform-independent menu specifications and entries.

use crate::event::{Key, Mods};

/// `MenuSpec` describes a menu or submenu independent of how a platform renders the menu.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MenuSpec {
    /// This list holds the menu entries in display order.
    pub items: Vec<MenuEntry>,
}

/// `MenuEntry` is one entry inside a [`MenuSpec`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MenuEntry {
    /// This entry invokes a command when chosen.
    Item {
        /// This identifier names the command when chosen.
        id: u32,
        /// This text gives the visible entry label.
        title: String,
        /// This optional shortcut pairs a key with modifiers.
        key: Option<(Key, Mods)>,
        /// This flag reports whether the entry accepts activation.
        enabled: bool,
    },
    /// This entry toggles a boolean option when chosen.
    CheckItem {
        /// This identifier names the command when toggled.
        id: u32,
        /// This text gives the visible entry label.
        title: String,
        /// This optional shortcut pairs a key with modifiers.
        key: Option<(Key, Mods)>,
        /// This flag reports whether the entry accepts activation.
        enabled: bool,
        /// This flag reports whether the entry shows a check mark.
        checked: bool,
    },
    /// This entry selects one choice inside a mutually exclusive group.
    RadioItem {
        /// This identifier names the command when selected.
        id: u32,
        /// This text gives the visible entry label.
        title: String,
        /// This optional shortcut pairs a key with modifiers.
        key: Option<(Key, Mods)>,
        /// This flag reports whether the entry accepts activation.
        enabled: bool,
        /// This flag reports whether the entry is selected.
        checked: bool,
    },
    /// This entry draws a visual separator between menu groups.
    Separator,
    /// This entry opens a nested submenu.
    Submenu {
        /// This text gives the submenu title.
        title: String,
        /// This specification describes the nested entries.
        spec: MenuSpec,
    },
}
