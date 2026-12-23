//! This module publishes the identifiers of an input or output in the `Linear details` of
//! [`super::TxDiagram`]: an outpoint, an address or a script, each as read-only text a screen reader
//! moves through by character and by word. An identifier longer than one node holds splits into
//! parts, and the last part says how much the parts leave out, so no identifier looks complete
//! when it is not.

use ofw_font::display_safe;

use super::model::MAX_SCRIPT_CHARS;
use super::side_box::SideBox;
use crate::access::{A11yBuilder, A11yKey, A11yNode, A11yValue, Role, States, TextInfo};
use crate::access_escape::complete_prefix;
use crate::geometry::Rect;

/// `MAX_IDENTIFIER_PARTS` caps the nodes one identifier takes. Four parts of hex digits hold
/// 131,072 bytes, more than the 100,000-byte data-carrier outputs Bitcoin Core 30 relays.
pub(super) const MAX_IDENTIFIER_PARTS: usize = 4;

// A part ends after an even number of digits, so a hex script splits between bytes.
const _: () = assert!(MAX_SCRIPT_CHARS.is_multiple_of(2));

/// `Identifier` is one identifier of an entry, as `Linear details` publishes it.
pub(super) struct Identifier<'a> {
    pub(super) name: &'static str,
    pub(super) raw: &'a str,
    /// The cap on the primary line, absent for an identifier the box does not paint.
    pub(super) paint_limit: Option<usize>,
    /// This flag is set when the identifier is hex, so what the parts leave out counts in bytes.
    pub(super) hex: bool,
}

/// `split` cuts `raw` into parts of at most `MAX_SCRIPT_CHARS` characters, each made safe to show,
/// and counts the characters past the last part.
fn split(raw: &str) -> (Vec<String>, usize) {
    // Sanitize across boundaries. Leave room for a lookahead mark and for
    // display_safe's overflow ellipsis, neither of which can enter the last part.
    const LOOKAHEAD: usize = 2;
    let safe = display_safe(raw, MAX_SCRIPT_CHARS * MAX_IDENTIFIER_PARTS + LOOKAHEAD);
    let mut rest = safe.as_str();
    let mut parts = Vec::new();
    while !rest.is_empty() && parts.len() < MAX_IDENTIFIER_PARTS {
        let part = complete_prefix(rest, MAX_SCRIPT_CHARS);
        if part.is_empty() {
            // No node can hold this sequence. The last node reports the
            // omitted suffix, even when the very first sequence is too long.
            if parts.is_empty() {
                parts.push(String::new());
            }
            break;
        }
        parts.push(part.to_string());
        rest = &rest[part.len()..];
    }
    let hidden = if rest.is_empty() {
        0
    } else {
        raw.chars().count() - parts.iter().map(|p| p.chars().count()).sum::<usize>()
    };
    (parts, hidden)
}

/// `emit_identifier` publishes `id` beneath the entry keyed `key`, one read-only text node a part.
/// The first part of a painted identifier takes the box's primary line `line`. Every other part
/// takes an empty rect at the line's start, so it holds no pointer hit over painted text.
pub(super) fn emit_identifier(
    key: &A11yKey,
    id: &Identifier<'_>,
    item: &SideBox,
    b: &mut A11yBuilder,
) {
    let line = item.rows(b.origin()).primary;
    let (parts, hidden) = split(id.raw);
    let count = parts.len();
    for (i, text) in parts.into_iter().enumerate() {
        let left_out = if i + 1 == count { hidden } else { 0 };
        let name = part_name(id, i + 1, count, left_out);
        let limit = id.paint_limit.filter(|_| i == 0);
        let (bounds, char_bounds) = part_bounds(item, line, limit, &text, count > 1 || hidden > 0);
        let node_id = b.id_for_key(key.clone().part(id.name).part(i.to_string()));
        let mut node = A11yNode::new(node_id, Role::Text, name, bounds);
        node.states.insert(States::READ_ONLY);
        node.value = Some(A11yValue::Text(text.clone().into()));
        node.text = Some(TextInfo {
            value: text,
            char_bounds,
            ..TextInfo::default()
        });
        b.add_leaf(node);
    }
}

fn part_bounds(
    item: &SideBox,
    line: Rect,
    limit: Option<usize>,
    text: &str,
    has_more: bool,
) -> (Rect, Vec<Rect>) {
    let empty = Rect::new(line.x, line.y, 0.0, 0.0);
    let Some(cap) = limit.filter(|&cap| cap > 0) else {
        return (empty, Vec::new());
    };
    let len = text.chars().count();
    let shown = if len > cap || has_more {
        complete_prefix(text, cap - 1).chars().count()
    } else {
        len
    };
    let cells = item.bounds(line, len, shown);
    (if cells.is_empty() { empty } else { line }, cells)
}

/// `part_name` names part `k` of `count`, and says on that part how much the parts leave out.
fn part_name(id: &Identifier<'_>, k: usize, count: usize, left_out: usize) -> String {
    let mut name = if count == 1 {
        id.name.to_string()
    } else {
        format!("{}, part {k} of {count}", id.name)
    };
    if left_out > 0 {
        let (n, unit) = if id.hex {
            (left_out.div_ceil(2), "byte")
        } else {
            (left_out, "character")
        };
        let plural = if n == 1 { "" } else { "s" };
        name.push_str(&format!(", {n} more {unit}{plural} not shown"));
    }
    name
}

#[cfg(test)]
mod tests {
    use super::super::model::empty_side_lines;
    use super::{part_bounds, Rect, SideBox};
    use crate::{Fonts, LayoutCx, Point, Theme};

    #[test]
    fn zero_paint_limit_exposes_no_identifier_cells() {
        let (theme, fonts) = (Theme::light(), Fonts::bundled());
        let cx = LayoutCx::new(&theme, &fonts, 1.0);
        let rect = Rect::new(0.0, 0.0, 200.0, 80.0);
        let mut lines = empty_side_lines(true);
        lines.primary = "ab".into();
        let item = SideBox::new(&cx, rect, lines);
        let line = item.rows(Point::ZERO).primary;
        for has_more in [false, true] {
            let (bounds, cells) = part_bounds(&item, line, Some(0), "ab", has_more);
            assert!(bounds.is_empty() && cells.is_empty());
        }
        let (bounds, cells) = part_bounds(&item, line, Some(2), "ab", false);
        assert_eq!(bounds, line);
        assert_eq!(cells.len(), 2);
    }
}
