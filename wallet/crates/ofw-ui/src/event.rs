//! This module defines input events, keyboard keys, menus and application effects.

use crate::access::{Announcement, NodeId};
use crate::geometry::Point;
pub use crate::menu_spec::{MenuEntry, MenuSpec};

#[path = "event_wipe.rs"]
mod wipe;

pub use self::wipe::wipe_string;

/// `MouseButton` identifies a pointer button.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MouseButton {
    /// This button is the primary pointer button.
    Left,
    /// This button is the secondary pointer button.
    Right,
    /// This button is the middle pointer button.
    Middle,
}

/// `Mods` records the modifier keys held during an input event.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Mods {
    /// This flag is true when Shift is held.
    pub shift: bool,
    /// This flag is true when Control is held.
    pub ctrl: bool,
    /// This flag is true when Option or Alt is held.
    pub alt: bool,
    /// This flag is true when Command or Super is held.
    pub cmd: bool,
}

impl Mods {
    /// This modifier set has every key released.
    pub const NONE: Mods = Mods {
        shift: false,
        ctrl: false,
        alt: false,
        cmd: false,
    };

    /// `any` reports whether at least one modifier key is held.
    pub const fn any(self) -> bool {
        self.shift || self.ctrl || self.alt || self.cmd
    }
}

/// `Key` names a logical keyboard key independent of platform scan codes. Its debug form prints
/// `Char(..)` in place of a character.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Key {
    /// This variant carries a lowercase ASCII letter, digit or punctuation symbol.
    Char(char),
    /// This key moves focus forward or backward when paired with Shift.
    Tab,
    /// This key activates a focused button or confirms a prompt.
    Enter,
    /// This key cancels the active menu or dialog.
    Escape,
    /// This key toggles check boxes or activates focused buttons.
    Space,
    /// This key moves selection or the caret left.
    Left,
    /// This key moves selection or the caret right.
    Right,
    /// This key moves selection upward.
    Up,
    /// This key moves selection downward.
    Down,
    /// This key jumps to the start of a line or list.
    Home,
    /// This key jumps to the end of a line or list.
    End,
    /// This key scrolls a list or table backward by one page.
    PageUp,
    /// This key scrolls a list or table forward by one page.
    PageDown,
    /// This key deletes the character before the caret.
    Backspace,
    /// This key deletes the character after the caret.
    Delete,
    /// This key opens the context menu for the focused item.
    Menu,
    /// This key is function key F1.
    F1,
    /// This key is function key F2.
    F2,
    /// This key is function key F3.
    F3,
    /// This key is function key F4.
    F4,
    /// This key is function key F5.
    F5,
    /// This key is function key F6.
    F6,
    /// This key is function key F7.
    F7,
    /// This key is function key F8.
    F8,
    /// This key is function key F9.
    F9,
    /// This key is function key F10.
    F10,
    /// This key is function key F11.
    F11,
    /// This key is function key F12.
    F12,
}

impl Key {
    /// `char` builds a character key, folding ASCII uppercase letters to lowercase.
    pub const fn char(c: char) -> Key {
        Key::Char(c.to_ascii_lowercase())
    }
}

/// `Event` is one platform-independent input event delivered to [`crate::App::handle`]. Its debug
/// form prints `..` in place of typed, pasted and composed text.
#[derive(Clone, PartialEq)]
pub enum Event {
    /// A pointer button was pressed at a point in logical coordinates.
    MouseDown {
        /// This field holds the pointer position in logical points.
        at: Point,
        /// This field names the pressed button.
        button: MouseButton,
        /// This field holds the active modifiers.
        mods: Mods,
        /// This field gives the click count for single, double or triple clicks.
        clicks: u8,
    },
    /// A pointer button was released at a point in logical coordinates.
    MouseUp {
        /// This field holds the pointer position in logical points.
        at: Point,
        /// This field names the released button.
        button: MouseButton,
        /// This field holds the active modifiers.
        mods: Mods,
    },
    /// The pointer moved to a point in logical coordinates.
    MouseMove {
        /// This field holds the pointer position in logical points.
        at: Point,
        /// This field holds the active modifiers.
        mods: Mods,
    },
    /// A scroll gesture occurred at a point in logical coordinates.
    Scroll {
        /// This field holds the horizontal scroll delta in logical points.
        dx: f32,
        /// This field holds the vertical scroll delta in logical points.
        dy: f32,
        /// This field holds the pointer position in logical points.
        at: Point,
    },
    /// A keyboard key was pressed or released.
    Key {
        /// This field names the logical key.
        key: Key,
        /// This field holds the active modifiers.
        mods: Mods,
        /// This flag is true on press and false on release.
        down: bool,
    },
    /// Plain typed text arrived from the keyboard.
    Text(String),
    /// Plain text arrived from a paste command.
    Paste(String),
    /// A caller-defined context menu item was chosen by identifier.
    MenuCommand(u32),
    /// An input method updated its active composition string.
    ImePreedit {
        /// This field holds the provisional composition string.
        text: String,
        /// This field holds the caret offset in Unicode scalar values inside `text`.
        caret: usize,
    },
    /// A provisional edit with a replacement range or a selection inside the mark.
    ImePreeditRange {
        /// Scalar offsets in the composed document. None updates the current mark or selection.
        range: Option<(usize, usize)>,
        /// The provisional replacement.
        text: String,
        /// The selected scalar range relative to the start of the new mark.
        selection: (usize, usize),
    },
    /// An input method committed its finished text.
    ImeCommit(String),
    /// Accept the published provisional document and keep its selection.
    ImeUnmark,
    /// An input method replaced a character range in the focused text field.
    ImeReplace {
        /// This pair gives the replaced Unicode scalar `(start, end)` range in the field's text.
        range: (usize, usize),
        /// This string holds the replacement text.
        text: String,
    },
    /// The host window gained or lost keyboard focus.
    FocusWindow(bool),
}

/// `Handled` reports whether a widget consumed an input event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handled {
    /// The widget handled the event and stopped further routing.
    Yes,
    /// The widget declined the event so routing can continue.
    No,
}

impl Handled {
    /// `is_handled` returns true when the event was consumed.
    pub const fn is_handled(self) -> bool {
        matches!(self, Handled::Yes)
    }
}

/// `Cursor` names the pointer shape the host window should display.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Cursor {
    /// This cursor shows the standard arrow pointer.
    #[default]
    Default,
    /// This cursor shows a hand pointer for clickable actions.
    Pointer,
    /// This cursor shows an I-beam pointer for editable text.
    Text,
    /// This cursor shows a horizontal resize pointer for table column borders.
    ResizeCol,
    /// This cursor shows a blocked pointer for unavailable actions.
    NotAllowed,
}

/// `AppEffect` is an instruction returned from [`crate::App`] to the platform shell. Its debug form
/// prints `..` in place of clipboard text.
#[derive(Clone, PartialEq)]
pub enum AppEffect {
    /// The window should paint a fresh frame.
    Redraw,
    /// The window should switch the pointer shape.
    SetCursor(Cursor),
    /// The platform should place this text on the system clipboard.
    Clipboard(String),
    /// The accessibility bridge should speak this live announcement.
    Announce(Announcement),
    /// The shell should display a context menu at a window point for an optional opener widget.
    ShowMenu {
        /// This optional identifier names the widget that opened the menu, by its live id. The
        /// app sets it to the widget that opened or queued the menu, whatever a widget supplied.
        /// The shell sends the menu's commands there through [`crate::App::deliver_to_opener`].
        opener: Option<NodeId>,
        /// This specification describes the menu entries to display.
        spec: MenuSpec,
        /// This point gives the menu anchor in logical window coordinates.
        at: Point,
    },
}
