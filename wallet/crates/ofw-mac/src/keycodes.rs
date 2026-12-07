//! This module holds macOS virtual key code constants and lookup tables.

use ofw_ui::Key;

/// This virtual key code matches `kVK_Return`.
pub const VK_RETURN: u16 = 0x24;
/// This virtual key code matches `kVK_Tab`.
pub const VK_TAB: u16 = 0x30;
/// This virtual key code matches `kVK_Space`.
pub const VK_SPACE: u16 = 0x31;
/// This virtual key code matches `kVK_Delete` (the Backspace key on Mac keyboards).
pub const VK_BACKSPACE: u16 = 0x33;
/// This virtual key code matches `kVK_Escape`.
pub const VK_ESCAPE: u16 = 0x35;
/// This virtual key code matches `kVK_ANSI_KeypadEnter`.
pub const VK_KEYPAD_ENTER: u16 = 0x4C;
/// This virtual key code matches `kVK_ContextualMenu`.
pub const VK_MENU: u16 = 0x6E;
/// This virtual key code matches `kVK_Home`.
pub const VK_HOME: u16 = 0x73;
/// This virtual key code matches `kVK_PageUp`.
pub const VK_PAGE_UP: u16 = 0x74;
/// This virtual key code matches `kVK_ForwardDelete`.
pub const VK_FORWARD_DELETE: u16 = 0x75;
/// This virtual key code matches `kVK_End`.
pub const VK_END: u16 = 0x77;
/// This virtual key code matches `kVK_PageDown`.
pub const VK_PAGE_DOWN: u16 = 0x79;
/// This virtual key code matches `kVK_LeftArrow`.
pub const VK_LEFT: u16 = 0x7B;
/// This virtual key code matches `kVK_RightArrow`.
pub const VK_RIGHT: u16 = 0x7C;
/// This virtual key code matches `kVK_DownArrow`.
pub const VK_DOWN: u16 = 0x7D;
/// This virtual key code matches `kVK_UpArrow`.
pub const VK_UP: u16 = 0x7E;
/// This virtual key code matches `kVK_F1`.
pub const VK_F1: u16 = 0x7A;
/// This virtual key code matches `kVK_F2`.
pub const VK_F2: u16 = 0x78;
/// This virtual key code matches `kVK_F3`.
pub const VK_F3: u16 = 0x63;
/// This virtual key code matches `kVK_F4`.
pub const VK_F4: u16 = 0x76;
/// This virtual key code matches `kVK_F5`.
pub const VK_F5: u16 = 0x60;
/// This virtual key code matches `kVK_F6`.
pub const VK_F6: u16 = 0x61;
/// This virtual key code matches `kVK_F7`.
pub const VK_F7: u16 = 0x62;
/// This virtual key code matches `kVK_F8`.
pub const VK_F8: u16 = 0x64;
/// This virtual key code matches `kVK_F9`.
pub const VK_F9: u16 = 0x65;
/// This virtual key code matches `kVK_F10`.
pub const VK_F10: u16 = 0x6D;
/// This virtual key code matches `kVK_F11`.
pub const VK_F11: u16 = 0x67;
/// This virtual key code matches `kVK_F12`.
pub const VK_F12: u16 = 0x6F;

pub(crate) const SPECIAL_KEYS: &[(u16, Key)] = &[
    (VK_RETURN, Key::Enter),
    (VK_KEYPAD_ENTER, Key::Enter),
    (VK_TAB, Key::Tab),
    (VK_SPACE, Key::Space),
    (VK_BACKSPACE, Key::Backspace),
    (VK_ESCAPE, Key::Escape),
    (VK_FORWARD_DELETE, Key::Delete),
    (VK_LEFT, Key::Left),
    (VK_RIGHT, Key::Right),
    (VK_UP, Key::Up),
    (VK_DOWN, Key::Down),
    (VK_HOME, Key::Home),
    (VK_END, Key::End),
    (VK_PAGE_UP, Key::PageUp),
    (VK_PAGE_DOWN, Key::PageDown),
    (VK_MENU, Key::Menu),
    (VK_F1, Key::F1),
    (VK_F2, Key::F2),
    (VK_F3, Key::F3),
    (VK_F4, Key::F4),
    (VK_F5, Key::F5),
    (VK_F6, Key::F6),
    (VK_F7, Key::F7),
    (VK_F8, Key::F8),
    (VK_F9, Key::F9),
    (VK_F10, Key::F10),
    (VK_F11, Key::F11),
    (VK_F12, Key::F12),
];

pub(crate) const ANSI_CHARS: &[(u16, char)] = &[
    (0x00, 'a'),
    (0x01, 's'),
    (0x02, 'd'),
    (0x03, 'f'),
    (0x04, 'h'),
    (0x05, 'g'),
    (0x06, 'z'),
    (0x07, 'x'),
    (0x08, 'c'),
    (0x09, 'v'),
    (0x0B, 'b'),
    (0x0C, 'q'),
    (0x0D, 'w'),
    (0x0E, 'e'),
    (0x0F, 'r'),
    (0x10, 'y'),
    (0x11, 't'),
    (0x12, '1'),
    (0x13, '2'),
    (0x14, '3'),
    (0x15, '4'),
    (0x16, '6'),
    (0x17, '5'),
    (0x18, '='),
    (0x19, '9'),
    (0x1A, '7'),
    (0x1B, '-'),
    (0x1C, '8'),
    (0x1D, '0'),
    (0x1E, ']'),
    (0x1F, 'o'),
    (0x20, 'u'),
    (0x21, '['),
    (0x22, 'i'),
    (0x23, 'p'),
    (0x25, 'l'),
    (0x26, 'j'),
    (0x27, '\''),
    (0x28, 'k'),
    (0x29, ';'),
    (0x2A, '\\'),
    (0x2B, ','),
    (0x2C, '/'),
    (0x2D, 'n'),
    (0x2E, 'm'),
    (0x2F, '.'),
    (0x32, '`'),
    (0x41, '.'),
    (0x43, '*'),
    (0x45, '+'),
    (0x4B, '/'),
    (0x4E, '-'),
    (0x51, '='),
    (0x52, '0'),
    (0x53, '1'),
    (0x54, '2'),
    (0x55, '3'),
    (0x56, '4'),
    (0x57, '5'),
    (0x58, '6'),
    (0x59, '7'),
    (0x5B, '8'),
    (0x5C, '9'),
];

pub(crate) const KEY_EQUIVALENTS: &[(Key, &str)] = &[
    (Key::Tab, "\t"),
    (Key::Enter, "\r"),
    (Key::Escape, "\u{1b}"),
    (Key::Space, " "),
    (Key::Backspace, "\u{08}"),
    (Key::Delete, "\u{F728}"),
    (Key::Up, "\u{F700}"),
    (Key::Down, "\u{F701}"),
    (Key::Left, "\u{F702}"),
    (Key::Right, "\u{F703}"),
    (Key::Home, "\u{F729}"),
    (Key::End, "\u{F72B}"),
    (Key::PageUp, "\u{F72C}"),
    (Key::PageDown, "\u{F72D}"),
    (Key::F1, "\u{F704}"),
    (Key::F2, "\u{F705}"),
    (Key::F3, "\u{F706}"),
    (Key::F4, "\u{F707}"),
    (Key::F5, "\u{F708}"),
    (Key::F6, "\u{F709}"),
    (Key::F7, "\u{F70A}"),
    (Key::F8, "\u{F70B}"),
    (Key::F9, "\u{F70C}"),
    (Key::F10, "\u{F70D}"),
    (Key::F11, "\u{F70E}"),
    (Key::F12, "\u{F70F}"),
];
