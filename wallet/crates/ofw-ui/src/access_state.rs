//! This module defines the 18-bit [`States`] bitset for accessibility nodes.

use std::ops::{BitAnd, BitAndAssign, BitOr, BitOrAssign};

/// `States` is a bitset covering all 18 accessibility node states.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct States(u32);

const STATE_NAMES: &[(States, &str)] = &[
    (States::FOCUSABLE, "focusable"),
    (States::FOCUSED, "focused"),
    (States::SELECTED, "selected"),
    (States::CURRENT, "current"),
    (States::CHECKED, "checked"),
    (States::MIXED, "mixed"),
    (States::EXPANDED, "expanded"),
    (States::COLLAPSED, "collapsed"),
    (States::DISABLED, "disabled"),
    (States::READ_ONLY, "read_only"),
    (States::REQUIRED, "required"),
    (States::EDITABLE, "editable"),
    (States::INVALID, "invalid"),
    (States::BUSY, "busy"),
    (States::PRESSED, "pressed"),
    (States::MODAL, "modal"),
    (States::MULTISELECTABLE, "multiselectable"),
    (States::INACCESSIBLE, "inaccessible"),
];

impl States {
    /// This empty bitset has no state flags set.
    pub const EMPTY: States = States(0);
    /// The node can receive keyboard focus.
    pub const FOCUSABLE: States = States(1 << 0);
    /// The node currently holds keyboard focus.
    pub const FOCUSED: States = States(1 << 1);
    /// The node is selected within a list, table or group.
    pub const SELECTED: States = States(1 << 2);
    /// The node marks the active destination inside a navigation landmark.
    pub const CURRENT: States = States(1 << 3);
    /// A checkable control is checked.
    pub const CHECKED: States = States(1 << 4);
    /// A tri-state control is partially checked.
    pub const MIXED: States = States(1 << 5);
    /// A collapsible row or control is expanded.
    pub const EXPANDED: States = States(1 << 6);
    /// A collapsible row or control is collapsed.
    pub const COLLAPSED: States = States(1 << 7);
    /// The control rejects user interaction.
    pub const DISABLED: States = States(1 << 8);
    /// The control exposes its value without accepting edits.
    pub const READ_ONLY: States = States(1 << 9);
    /// The input requires a value before submission.
    pub const REQUIRED: States = States(1 << 10);
    /// The node accepts text editing.
    pub const EDITABLE: States = States(1 << 11);
    /// The current value failed validation.
    pub const INVALID: States = States(1 << 12);
    /// The node is awaiting background work.
    pub const BUSY: States = States(1 << 13);
    /// A toggle button is pressed.
    pub const PRESSED: States = States(1 << 14);
    /// A dialog blocks background interaction while open. Until Task 7b, publish a modal node from
    /// a widget whose subtree holds only the modal's content, never from a host that also holds
    /// the background pane.
    pub const MODAL: States = States(1 << 15);
    /// A table or list allows selecting more than one item.
    pub const MULTISELECTABLE: States = States(1 << 16);
    /// This bit hides background content from assistive tools while a modal dialog stays open.
    pub const INACCESSIBLE: States = States(1 << 17);

    /// `is_empty` reports whether no state bits are set.
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// `contains` reports whether every bit in `other` is set.
    pub const fn contains(self, other: States) -> bool {
        (self.0 & other.0) == other.0
    }

    /// `insert` sets every bit in `other`.
    pub fn insert(&mut self, other: States) {
        self.0 |= other.0;
    }

    /// `remove` clears every bit in `other`.
    pub fn remove(&mut self, other: States) {
        self.0 &= !other.0;
    }

    /// `set` inserts or removes `flag` according to `enabled`.
    pub fn set(&mut self, flag: States, enabled: bool) {
        if enabled {
            self.insert(flag);
        } else {
            self.remove(flag);
        }
    }

    /// `names` returns the canonical schema names for every active state bit.
    pub fn names(self) -> Vec<&'static str> {
        STATE_NAMES
            .iter()
            .filter_map(|&(flag, name)| self.contains(flag).then_some(name))
            .collect()
    }
}

impl BitOr for States {
    type Output = States;
    fn bitor(self, rhs: States) -> States {
        States(self.0 | rhs.0)
    }
}

impl BitOrAssign for States {
    fn bitor_assign(&mut self, rhs: States) {
        self.0 |= rhs.0;
    }
}

impl BitAnd for States {
    type Output = States;
    fn bitand(self, rhs: States) -> States {
        States(self.0 & rhs.0)
    }
}

impl BitAndAssign for States {
    fn bitand_assign(&mut self, rhs: States) {
        self.0 &= rhs.0;
    }
}
