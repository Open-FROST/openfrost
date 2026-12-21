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
        spec: SubmenuSpec,
    },
}

/// A `SubmenuSpec` pairs a nested menu with the stable identity of its opener.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubmenuSpec {
    /// Sibling openers must have distinct IDs across the lifetime of the menu.
    pub id: u32,
    /// This specification holds the entries of the submenu.
    pub menu: MenuSpec,
}

impl std::ops::Deref for SubmenuSpec {
    type Target = MenuSpec;
    fn deref(&self) -> &MenuSpec {
        &self.menu
    }
}

impl MenuSpec {
    /// Give each submenu a persistent ID from the caller. Keep the ID across edits and reorders.
    pub fn with_submenu_id(self, id: u32) -> SubmenuSpec {
        SubmenuSpec { id, menu: self }
    }
}
