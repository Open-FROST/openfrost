//! This module tracks per-scalar UTF-16 widths for plain fields whose display text sanitized
//! supplementary Unicode scalars into BMP placeholders.

#![forbid(unsafe_code)]

use ofw_ui::{A11ySnapshot, NodeId, TextInfo};

use crate::effects::is_secure_focus;
use crate::text_input_utf16::Utf16Range;

/// `PlainUtf16Widths` caches scalar UTF-16 lengths (`1` or `2`) for one focused plain field when
/// its raw input held a supplementary character sanitized into a 1-unit BMP placeholder.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct PlainUtf16Widths {
    node: Option<NodeId>,
    widths: Vec<u8>,
    committed: Option<Vec<u8>>,
}

impl PlainUtf16Widths {
    pub(crate) fn clear(&mut self) {
        self.node = None;
        self.widths.clear();
        self.committed = None;
    }

    pub(crate) fn record_mark(
        &mut self,
        snapshot: &A11ySnapshot,
        range: Option<(usize, usize)>,
        text: &str,
    ) {
        // An explicit replacement first commits the deletion. A normal mark
        // only covers the old selection, even across several preedit updates.
        let committed = match range {
            Some((start, end)) => self.widths_for(snapshot, None).map(|mut base| {
                base.drain(start..end);
                base
            }),
            None => self
                .committed
                .take()
                .or_else(|| self.widths_for(snapshot, None)),
        };
        self.record_insert(snapshot, range, text);
        self.committed = committed;
        if text.is_empty() {
            self.cancel_mark();
        }
    }

    pub(crate) fn cancel_mark(&mut self) {
        if let Some(widths) = self.committed.take() {
            self.widths = widths;
        }
    }

    pub(crate) fn commit_mark(&mut self) {
        self.committed = None;
    }

    pub(crate) fn record_insert(
        &mut self,
        snapshot: &A11ySnapshot,
        range: Option<(usize, usize)>,
        inserted: &str,
    ) {
        if is_secure_focus(snapshot) {
            self.clear();
            return;
        }
        let Some(node_id) = snapshot.focus else {
            self.clear();
            return;
        };
        let Some(info) = snapshot.node(node_id).and_then(|n| n.text.as_ref()) else {
            self.clear();
            return;
        };
        self.commit_mark();
        let mut base = self.resolve_widths(node_id, info);
        let (start, end) = range.unwrap_or_else(|| active_span(info));
        let start = start.min(base.len());
        let end = end.min(base.len()).max(start);
        let rep: Vec<u8> = inserted.chars().map(|c| c.len_utf16() as u8).collect();
        base.splice(start..end, rep);
        self.node = Some(node_id);
        self.widths = base;
    }

    pub(crate) fn widths_for(
        &self,
        snapshot: &A11ySnapshot,
        marked: Option<&str>,
    ) -> Option<Vec<u8>> {
        if is_secure_focus(snapshot) {
            return None;
        }
        let node_id = snapshot.focus?;
        let info = snapshot.node(node_id)?.text.as_ref()?;
        let mut widths = self.resolve_widths(node_id, info);
        if let (Some(raw_marked), Some((ms, me))) = (marked, info.marked_range) {
            let count = raw_marked.chars().count();
            if ms < me && me <= widths.len() && me - ms == count {
                for (slot, ch) in widths[ms..me].iter_mut().zip(raw_marked.chars()) {
                    *slot = ch.len_utf16() as u8;
                }
            }
        }
        Some(widths)
    }

    fn resolve_widths(&self, node_id: NodeId, info: &TextInfo) -> Vec<u8> {
        let len = info.scalar_len();
        if self.node == Some(node_id) && self.widths.len() == len {
            return self.widths.clone();
        }
        info.value.chars().map(|c| c.len_utf16() as u8).collect()
    }
}

fn active_span(info: &TextInfo) -> (usize, usize) {
    let len = info.scalar_len();
    if let Some((ms, me)) = info.marked_range.filter(|&(s, e)| s < e) {
        return (ms.min(len), me.min(len));
    }
    let (s, e) = (info.selection.0.min(len), info.selection.1.min(len));
    if s < e {
        (s, e)
    } else {
        let caret = info.caret.min(len);
        (caret, caret)
    }
}

pub(crate) fn utf16_offset_to_scalar_widths(widths: &[u8], utf16_offset: usize) -> usize {
    let mut units = 0usize;
    for (idx, &w) in widths.iter().enumerate() {
        let next = units.saturating_add(usize::from(w));
        if utf16_offset < next {
            return idx;
        }
        units = next;
    }
    widths.len()
}

pub(crate) fn utf16_range_to_scalars_widths(widths: &[u8], range: Utf16Range) -> (usize, usize) {
    let start = utf16_offset_to_scalar_widths(widths, range.location);
    if range.length == 0 {
        return (start, start);
    }
    let raw_end = range.location.saturating_add(range.length);
    let mut units = 0usize;
    let mut end = widths.len();
    for (idx, &w) in widths.iter().enumerate() {
        if raw_end <= units {
            end = idx;
            break;
        }
        units = units.saturating_add(usize::from(w));
    }
    (start, end.max(start))
}

pub(crate) fn scalar_range_to_utf16_widths(widths: &[u8], span: (usize, usize)) -> Utf16Range {
    let start: usize = widths.iter().take(span.0).map(|&w| usize::from(w)).sum();
    let end: usize = widths
        .iter()
        .take(span.1.max(span.0))
        .map(|&w| usize::from(w))
        .sum();
    Utf16Range::new(start, end.saturating_sub(start))
}
