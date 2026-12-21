//! This module holds semantic [`Relations`] and Unicode-scalar [`TextInfo`] metadata.

use crate::access_id::NodeId;
use crate::geometry::Rect;

/// `Relations` links an accessibility node to stable [`NodeId`] targets.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Relations {
    /// This list names nodes supplying visible labels for this node.
    pub labelled_by: Vec<NodeId>,
    /// This list names nodes supplying supplemental descriptions.
    pub described_by: Vec<NodeId>,
    /// This list names nodes controlled by this node.
    pub controls: Vec<NodeId>,
    /// This list names logical children outside strict parent containment.
    pub owns: Vec<NodeId>,
    /// This optional identifier names the active child inside a focused composite container.
    pub active_descendant: Option<NodeId>,
    /// This list names downstream targets in reading or transaction flow order.
    pub flows_to: Vec<NodeId>,
    /// This list names table column or row header nodes describing this cell.
    pub headers: Vec<NodeId>,
    /// This list names nodes carrying validation error text for this control.
    pub error_message: Vec<NodeId>,
    /// This list names nodes providing extended details such as a linear transaction view.
    pub details: Vec<NodeId>,
}

impl Relations {
    /// `is_empty` reports whether every relation field has no targets.
    pub fn is_empty(&self) -> bool {
        self.labelled_by.is_empty()
            && self.described_by.is_empty()
            && self.controls.is_empty()
            && self.owns.is_empty()
            && self.active_descendant.is_none()
            && self.flows_to.is_empty()
            && self.headers.is_empty()
            && self.error_message.is_empty()
            && self.details.is_empty()
    }

    pub(crate) fn targets(&self) -> Vec<NodeId> {
        let mut all = Vec::new();
        for slice in [
            &self.labelled_by,
            &self.described_by,
            &self.controls,
            &self.owns,
            &self.flows_to,
            &self.headers,
            &self.error_message,
            &self.details,
        ] {
            all.extend_from_slice(slice);
        }
        if let Some(active) = self.active_descendant {
            all.push(active);
        }
        all
    }

    pub(crate) fn remap(&mut self, map: impl Fn(NodeId) -> NodeId) {
        for list in [
            &mut self.labelled_by,
            &mut self.described_by,
            &mut self.controls,
            &mut self.owns,
            &mut self.flows_to,
            &mut self.headers,
            &mut self.error_message,
            &mut self.details,
        ] {
            for id in list.iter_mut() {
                *id = map(*id);
            }
        }
        if let Some(active) = &mut self.active_descendant {
            *active = map(*active);
        }
    }

    pub(crate) fn retain(&mut self, keep: impl Fn(NodeId) -> bool) {
        for list in [
            &mut self.labelled_by,
            &mut self.described_by,
            &mut self.controls,
            &mut self.owns,
            &mut self.flows_to,
            &mut self.headers,
            &mut self.error_message,
            &mut self.details,
        ] {
            list.retain(|id| keep(*id));
        }
        self.active_descendant = self.active_descendant.filter(|id| keep(*id));
    }
}

/// `TextAttributeRun` annotates a Unicode scalar range inside a text node with toolkit attributes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextAttributeRun {
    /// This offset marks the inclusive run start in Unicode scalar values.
    pub start: usize,
    /// This offset marks the exclusive run end in Unicode scalar values.
    pub end: usize,
    /// This flag is true when the run renders in semibold weight.
    pub bold: bool,
    /// This flag is true when the run carries an underline such as active IME preedit text.
    pub underline: bool,
    /// This flag is true when the run marks invalid input.
    pub invalid: bool,
}

/// `TextInfo` exposes editable or navigable text using Unicode scalar offsets throughout.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TextInfo {
    /// This field holds the complete string exposed to assistive tools without visual ellipsis.
    pub value: String,
    /// This pair holds the selected range as Unicode scalar offsets `(start, end)`.
    pub selection: (usize, usize),
    /// This offset gives the caret position in Unicode scalar values.
    pub caret: usize,
    /// This optional pair gives the active IME composition range in Unicode scalar offsets.
    pub marked_range: Option<(usize, usize)>,
    /// This list holds toolkit-supplied formatting runs over Unicode scalar ranges.
    pub attributes: Vec<TextAttributeRun>,
    /// This list holds bounding rectangles in logical points for each Unicode scalar value.
    pub char_bounds: Vec<Rect>,
}

impl TextInfo {
    /// `scalar_len` returns the number of Unicode scalar values in `value`.
    pub fn scalar_len(&self) -> usize {
        self.value.chars().count()
    }

    /// `range_bounds` returns the bounding box covering a Unicode scalar range in logical points.
    pub fn range_bounds(&self, range: (usize, usize)) -> Option<Rect> {
        let (start, end) = range;
        if start > end || end > self.char_bounds.len() {
            return None;
        }
        if start == end {
            return self.caret_rect(start);
        }
        self.char_bounds[start..end]
            .iter()
            .copied()
            .reduce(Rect::union)
    }

    /// `slice` extracts the substring spanning a Unicode scalar range, when valid.
    pub fn slice(&self, range: (usize, usize)) -> Option<&str> {
        let (start, end) = range;
        if start > end {
            return None;
        }
        let start_byte = scalar_to_byte(&self.value, start)?;
        let end_byte = scalar_to_byte(&self.value, end)?;
        self.value.get(start_byte..end_byte)
    }

    fn caret_rect(&self, index: usize) -> Option<Rect> {
        if let Some(cell) = self.char_bounds.get(index) {
            // A combining mark shares its base cell but the caret follows the base.
            let shared = index > 0 && self.char_bounds[index - 1] == *cell;
            let x = if shared { cell.right() } else { cell.x };
            return Some(Rect::new(x, cell.y, 0.0, cell.h));
        }
        let last = self.char_bounds.last()?;
        Some(Rect::new(last.right(), last.y, 0.0, last.h))
    }
}

/// Input methods also read the snapshot. Preserve one scalar per cell and the
/// line breaks used for geometry, even when a custom widget supplies raw text.
pub(crate) fn filter_range_text(node: &mut crate::A11yNode) {
    use crate::A11yValue::{Int, Text};

    let Some(info) = &mut node.text else { return };
    let raw = &info.value;
    if raw.bytes().all(|b| b.is_ascii_graphic() || b == b' ') {
        return;
    }
    let mut safe = ofw_font::display_safe(raw, usize::MAX);
    if safe == *raw {
        return;
    }
    if raw.contains(['\r', '\n']) {
        safe = raw
            .chars()
            .zip(safe.chars())
            .map(|(c, shown)| if matches!(c, '\r' | '\n') { c } else { shown })
            .collect();
    }
    if let Some(Text(text) | Int { text, .. }) = &mut node.value {
        if text.as_str() == raw {
            *text = safe.as_str().into();
        }
    }
    info.value = safe;
}

fn scalar_to_byte(text: &str, scalar_index: usize) -> Option<usize> {
    if scalar_index == 0 {
        return Some(0);
    }
    let mut count = 0usize;
    for (byte_idx, _) in text.char_indices() {
        if count == scalar_index {
            return Some(byte_idx);
        }
        count += 1;
    }
    (count == scalar_index).then_some(text.len())
}
