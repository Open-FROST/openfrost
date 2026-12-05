//! This module holds the debug forms of [`Event`], [`A11yAction`] and [`A11yValue`]. Each form
//! prints `..` in place of typed text, because a debug line can reach a log or a panic message,
//! and the text can be a password.

use std::fmt;

use crate::access_action::A11yAction;
use crate::access_role::A11yValue;
use crate::event::{Event, Mods, MouseButton};
use crate::geometry::Point;

const REDACTED: &str = "..";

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
            Event::MouseDown {
                at,
                button,
                mods,
                clicks,
            } => fmt_button(f, "MouseDown", (at, button, mods), Some(clicks)),
            Event::MouseUp { at, button, mods } => {
                fmt_button(f, "MouseUp", (at, button, mods), None)
            }
            Event::MouseMove { at, mods } => {
                fmt_struct(f, "MouseMove", &[("at", at), ("mods", mods)])
            }
            Event::Scroll { dx, dy, at } => {
                fmt_struct(f, "Scroll", &[("dx", dx), ("dy", dy), ("at", at)])
            }
            Event::Key { key, mods, down } => {
                fmt_struct(f, "Key", &[("key", key), ("mods", mods), ("down", down)])
            }
            Event::Text(_) => f.debug_tuple("Text").field(&Redacted).finish(),
            // The caret goes too, because it often gives the length of the text.
            Event::ImePreedit { .. } => f.debug_struct("ImePreedit").finish_non_exhaustive(),
            Event::ImeCommit(_) => f.debug_tuple("ImeCommit").field(&Redacted).finish(),
            Event::FocusWindow(focused) => f.debug_tuple("FocusWindow").field(focused).finish(),
        }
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
    match action {
        A11yAction::Press => "Press",
        A11yAction::Toggle => "Toggle",
        A11yAction::Focus => "Focus",
        A11yAction::Select => "Select",
        A11yAction::SetText => "SetText",
        A11yAction::SetValue => "SetValue",
        A11yAction::Increment => "Increment",
        A11yAction::Decrement => "Decrement",
        A11yAction::Expand => "Expand",
        A11yAction::Collapse => "Collapse",
        A11yAction::ShowMenu => "ShowMenu",
        A11yAction::ScrollTo => "ScrollTo",
        A11yAction::Cancel => "Cancel",
        A11yAction::InsertText { .. } => "InsertText",
        A11yAction::ReplaceText { .. } => "ReplaceText",
        A11yAction::DeleteText { .. } => "DeleteText",
        A11yAction::SetCaret(_) => "SetCaret",
        A11yAction::SetSelection(_, _) => "SetSelection",
        A11yAction::Custom(_) => "Custom",
    }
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
