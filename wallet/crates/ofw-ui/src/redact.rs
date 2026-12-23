//! This module holds the debug forms of [`Event`], [`Key`], [`A11yAction`], [`A11yValue`],
//! [`Announcement`], [`A11yEvent`] and [`AppEffect`]. Each form redacts typed text or prints only
//! its byte length, because a debug line can reach a log or a panic message.

use std::fmt;

use crate::access_action::A11yAction;
use crate::access_id::NodeId;
use crate::access_meta::Announcement;
use crate::access_role::A11yValue;
use crate::access_tree::A11yEvent;
use crate::event::{AppEffect, Event, Key, Mods, MouseButton};
use crate::geometry::Point;

const REDACTED: &str = "..";

/// `variant_name` expands to a match that gives the name of the variant `$value` holds, as Rust
/// spells the name. The compiler rejects the match when the list misses a variant of `$kind`.
macro_rules! variant_name {
    ($value:expr, $kind:ident: $($variant:ident),+ $(,)?) => {
        match $value {
            $($kind::$variant { .. } => stringify!($variant),)+
        }
    };
}

/// `Redacted` stands in for text in a debug form.
struct Redacted;

impl fmt::Debug for Redacted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(REDACTED)
    }
}

/// `fmt_struct` prints `name { field: value }` the way a derived `Debug` prints a variant with
/// named fields.
fn fmt_struct(
    f: &mut fmt::Formatter<'_>,
    name: &str,
    fields: &[(&str, &dyn fmt::Debug)],
) -> fmt::Result {
    let mut out = f.debug_struct(name);
    for (field, value) in fields {
        out.field(field, value);
    }
    out.finish()
}

impl fmt::Debug for Event {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Event::MouseDown { .. }
            | Event::MouseUp { .. }
            | Event::MouseMove { .. }
            | Event::Scroll { .. } => fmt_pointer_event(self, f),
            Event::Key { key, mods, down } => {
                fmt_struct(f, "Key", &[("key", key), ("mods", mods), ("down", down)])
            }
            Event::Text(_) => f.debug_tuple("Text").field(&Redacted).finish(),
            Event::Paste(_) => f.debug_tuple("Paste").field(&Redacted).finish(),
            Event::MenuCommand(id) => f.debug_tuple("MenuCommand").field(id).finish(),
            // The caret goes too, because it often gives the length of the text.
            Event::ImePreedit { .. } => f.debug_struct("ImePreedit").finish_non_exhaustive(),
            Event::ImeUnmark => f.write_str("ImeUnmark"),
            Event::ImeCommit(_) => f.debug_tuple("ImeCommit").field(&Redacted).finish(),
            Event::ImePreeditRange { .. } => {
                f.debug_struct("ImePreeditRange").finish_non_exhaustive()
            }
            Event::ImeReplace { range, .. } => {
                fmt_struct(f, "ImeReplace", &[("range", range), ("text", &Redacted)])
            }
            Event::FocusWindow(focused) => f.debug_tuple("FocusWindow").field(focused).finish(),
        }
    }
}

/// `fmt_pointer_event` prints mouse button, move and scroll variants of [`Event`].
fn fmt_pointer_event(ev: &Event, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    match ev {
        Event::MouseDown {
            at,
            button,
            mods,
            clicks,
        } => fmt_button(f, "MouseDown", (at, button, mods), Some(clicks)),
        Event::MouseUp { at, button, mods } => fmt_button(f, "MouseUp", (at, button, mods), None),
        Event::MouseMove { at, mods } => fmt_struct(f, "MouseMove", &[("at", at), ("mods", mods)]),
        Event::Scroll { dx, dy, at } => {
            fmt_struct(f, "Scroll", &[("dx", dx), ("dy", dy), ("at", at)])
        }
        _ => unreachable!(),
    }
}

/// `fmt_button` prints a press or a release the way a derived `Debug` prints it. Only a press
/// has a click count.
fn fmt_button(
    f: &mut fmt::Formatter<'_>,
    name: &str,
    (at, button, mods): (&Point, &MouseButton, &Mods),
    clicks: Option<&u8>,
) -> fmt::Result {
    let mut out = f.debug_struct(name);
    out.field("at", at)
        .field("button", button)
        .field("mods", mods);
    if let Some(clicks) = clicks {
        out.field("clicks", clicks);
    }
    out.finish()
}

impl fmt::Debug for A11yAction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = action_name(self);
        match self {
            A11yAction::InsertText { at, .. } => {
                fmt_struct(f, name, &[("at", at), ("text", &Redacted)])
            }
            A11yAction::ReplaceText { range, .. } => {
                fmt_struct(f, name, &[("range", range), ("text", &Redacted)])
            }
            A11yAction::DeleteText { range } => fmt_struct(f, name, &[("range", range)]),
            A11yAction::ScrollToRow(row) => f.debug_tuple(name).field(row).finish(),
            A11yAction::SetCaret(at) => f.debug_tuple(name).field(at).finish(),
            A11yAction::SetSelection(start, end) => {
                f.debug_tuple(name).field(start).field(end).finish()
            }
            A11yAction::Custom(id) => f.debug_tuple(name).field(id).finish(),
            // Every other action carries no data, so its name is its whole debug form.
            _ => f.write_str(name),
        }
    }
}

/// `action_name` gives the name of the variant that `action` holds.
fn action_name(action: &A11yAction) -> &'static str {
    variant_name!(action, A11yAction:
        Press, Toggle, Focus, Select, SetText, SetValue, Increment, Decrement, Expand, Collapse,
        ShowMenu, ScrollTo, ScrollToRow, Cancel, InsertText, ReplaceText, DeleteText, SetCaret,
        SetSelection, Custom,
    )
}

impl fmt::Debug for A11yValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            A11yValue::Text(_) => f.debug_tuple("Text").field(&Redacted).finish(),
            A11yValue::Int { value, text } => {
                fmt_struct(f, "Int", &[("value", value), ("text", text)])
            }
            A11yValue::Bool(on) => f.debug_tuple("Bool").field(on).finish(),
            A11yValue::Range {
                value,
                min,
                max,
                step,
                text,
            } => fmt_struct(
                f,
                "Range",
                &[
                    ("value", value),
                    ("min", min),
                    ("max", max),
                    ("step", step),
                    ("text", text),
                ],
            ),
        }
    }
}

impl fmt::Debug for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            // A log of key presses could spell out a password. Menu shortcut letters hide too.
            Key::Char(_) => f.debug_tuple("Char").field(&Redacted).finish(),
            named => f.write_str(key_name(*named)),
        }
    }
}

/// `key_name` gives the name of the variant that `key` holds.
fn key_name(key: Key) -> &'static str {
    variant_name!(key, Key:
        Char, Tab, Enter, Escape, Space, Left, Right, Up, Down, Home, End, PageUp, PageDown,
        Backspace, Delete, Menu, F1, F2, F3, F4, F5, F6, F7, F8, F9, F10, F11, F12,
    )
}

impl fmt::Debug for Announcement {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt_struct(
            f,
            "Announcement",
            &[("text_len", &self.text.len()), ("priority", &self.priority)],
        )
    }
}

impl fmt::Debug for AppEffect {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AppEffect::Redraw => f.write_str("Redraw"),
            AppEffect::SetCursor(cursor) => f.debug_tuple("SetCursor").field(cursor).finish(),
            AppEffect::Clipboard(_) => f.debug_tuple("Clipboard").field(&Redacted).finish(),
            AppEffect::Announce(announcement) => {
                f.debug_tuple("Announce").field(announcement).finish()
            }
            AppEffect::ShowMenu { opener, spec, at } => fmt_struct(
                f,
                "ShowMenu",
                &[("opener", opener), ("spec", spec), ("at", at)],
            ),
        }
    }
}

impl fmt::Debug for A11yEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use A11yEvent as E;
        let name = event_name(self);
        match self {
            E::TextChanged { id, range, .. } => fmt_typed(f, name, id, Some(range), "inserted"),
            E::CompositionUpdated { id, range, .. } => fmt_typed(f, name, id, Some(range), "text"),
            E::CompositionCommitted { id, .. } => fmt_typed(f, name, id, None, "text"),
            E::ActiveDescendantChanged { container, active } => {
                fmt_struct(f, name, &[("container", container), ("active", active)])
            }
            E::CaretChanged { id, caret } => fmt_struct(f, name, &[("id", id), ("caret", caret)]),
            E::SelectionTextChanged { id, selection } => {
                fmt_struct(f, name, &[("id", id), ("selection", selection)])
            }
            E::Announcement(announcement) => f.debug_tuple(name).field(announcement).finish(),
            E::FocusChanged(id)
            | E::NameChanged(id)
            | E::ValueChanged(id)
            | E::StateChanged(id)
            | E::SelectionChanged(id)
            | E::Created(id)
            | E::Destroyed(id)
            | E::Reordered(id)
            | E::RowExpanded(id)
            | E::RowCollapsed(id) => f.debug_tuple(name).field(id).finish(),
        }
    }
}

/// `event_name` gives the name of the variant that `event` holds.
fn event_name(event: &A11yEvent) -> &'static str {
    variant_name!(event, A11yEvent:
        FocusChanged, ActiveDescendantChanged, NameChanged, ValueChanged, StateChanged,
        SelectionChanged, Created, Destroyed, Reordered, TextChanged, CaretChanged,
        SelectionTextChanged, CompositionUpdated, CompositionCommitted, RowExpanded, RowCollapsed,
        Announcement,
    )
}

/// `fmt_typed` prints an event that carries typed text in the field `text_field`. It prints `..`
/// in place of the text, and the range only when the event has one.
fn fmt_typed(
    f: &mut fmt::Formatter<'_>,
    name: &str,
    id: &NodeId,
    range: Option<&(usize, usize)>,
    text_field: &str,
) -> fmt::Result {
    let mut out = f.debug_struct(name);
    out.field("id", id);
    if let Some(range) = range {
        out.field("range", range);
    }
    out.field(text_field, &Redacted).finish()
}
