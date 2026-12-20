//! This module publishes the identifiers of an input or output in the `Linear details` of
//! [`super::TxDiagram`]: an outpoint, an address or a script, each as read-only text a screen reader
//! moves through by character and by word. An identifier longer than one node holds splits into
//! parts, and the last part says how much the parts leave out, so no identifier looks complete
//! when it is not.

use ofw_font::display_safe;

use super::model::MAX_SCRIPT_CHARS;
use super::side_box::SideBox;
use crate::access::{A11yBuilder, A11yKey, A11yNode, A11yValue, Role, States, TextInfo};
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
/// and counts the characters past the last part. The flag reports a skipped blank prefix. In
/// that case none of the published parts appear on the capped line.
fn split(raw: &str) -> (Vec<String>, usize, bool) {
    let mut skipped = false;
    let mut chars = raw.chars();
    let mut parts = Vec::new();
    while parts.len() < MAX_IDENTIFIER_PARTS {
        let part: String = chars.by_ref().take(MAX_SCRIPT_CHARS).collect();
        if part.is_empty() {
            break;
        }
        // Leading blank parts spend no nodes. Check after sanitizing because even a newline
        // has a visible replacement. Keep whitespace inside a nonblank identifier.
        let safe = display_safe(&part, MAX_SCRIPT_CHARS);
        if parts.is_empty() && safe.trim().is_empty() {
            skipped = true;
            continue;
        }
        parts.push(safe);
    }
    (parts, chars.count(), skipped)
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
    let (parts, hidden, skipped) = split(id.raw);
    let count = parts.len();
    for (i, text) in parts.into_iter().enumerate() {
        let left_out = if i + 1 == count { hidden } else { 0 };
        let name = part_name(id, i + 1, count, left_out);
        let limit = id.paint_limit.filter(|_| i == 0 && !skipped);
        let (bounds, char_bounds) = part_bounds(item, line, limit, &text, count);
        let node_id = b.id_for_key(key.clone().part(id.name).part(i.to_string()));
        let mut node = A11yNode::new(node_id, Role::Text, name, bounds);
        node.states.insert(States::READ_ONLY);
        node.value = Some(A11yValue::Text(text.clone()));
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
    count: usize,
) -> (Rect, Vec<Rect>) {
    let Some(cap) = limit else {
        return (Rect::new(line.x, line.y, 0.0, 0.0), Vec::new());
    };
    let len = text.chars().count();
    let shown = if len > cap || count > 1 { cap - 1 } else { len };
    (line, item.bounds(line, len, shown))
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
