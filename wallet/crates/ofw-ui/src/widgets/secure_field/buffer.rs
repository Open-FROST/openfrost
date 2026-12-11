//! This module stores UTF-8 secret text in place inside a fixed-capacity [`ofw_secret::Secret`].

use ofw_secret::Secret;

/// `SecureBuffer` edits UTF-8 text in place without reallocating or copying bytes into plain
/// buffers. Deleted tail bytes are wiped immediately.
pub(super) struct SecureBuffer {
    buf: Secret,
    used: usize,
    pub(super) anchor: usize,
    pub(super) caret: usize,
}

impl SecureBuffer {
    pub(super) fn new(capacity: usize) -> SecureBuffer {
        SecureBuffer {
            buf: Secret::zeroed(capacity),
            used: 0,
            anchor: 0,
            caret: 0,
        }
    }

    pub(super) fn capacity(&self) -> usize {
        self.buf.capacity()
    }

    pub(super) fn len(&self) -> usize {
        self.used
    }

    pub(super) fn is_empty(&self) -> bool {
        self.used == 0
    }

    pub(super) fn as_bytes(&self) -> &[u8] {
        &self.buf.as_bytes()[..self.used]
    }

    pub(super) fn as_str(&self) -> &str {
        std::str::from_utf8(self.as_bytes()).unwrap_or("")
    }

    pub(super) fn char_count(&self) -> usize {
        self.as_str().chars().count()
    }

    pub(super) fn selection(&self) -> (usize, usize) {
        if self.anchor <= self.caret {
            (self.anchor, self.caret)
        } else {
            (self.caret, self.anchor)
        }
    }

    pub(super) fn clear(&mut self) {
        ofw_secret::wipe(self.buf.as_mut_bytes());
        self.used = 0;
        self.anchor = 0;
        self.caret = 0;
    }

    pub(super) fn set_caret(&mut self, pos: usize, extend: bool) {
        let clamped = pos.min(self.char_count());
        self.caret = clamped;
        if !extend {
            self.anchor = clamped;
        }
    }

    pub(super) fn set_selection(&mut self, start: usize, end: usize) {
        let count = self.char_count();
        self.anchor = start.min(count);
        self.caret = end.min(count);
    }

    pub(super) fn insert_at_selection(&mut self, text: &str) -> bool {
        let (start, end) = self.selection();
        self.splice_scalars(start, end, text)
    }

    pub(super) fn delete_backward(&mut self) -> bool {
        let (start, end) = self.selection();
        if start < end {
            return self.splice_scalars(start, end, "");
        }
        if start == 0 {
            return false;
        }
        self.splice_scalars(start - 1, start, "")
    }

    pub(super) fn delete_forward(&mut self) -> bool {
        let (start, end) = self.selection();
        if start < end {
            return self.splice_scalars(start, end, "");
        }
        if end >= self.char_count() {
            return false;
        }
        self.splice_scalars(end, end + 1, "")
    }

    fn splice_scalars(&mut self, start: usize, end: usize, insert: &str) -> bool {
        let (start_b, end_b) = {
            let s = self.as_str();
            (scalar_to_byte(s, start), scalar_to_byte(s, end))
        };
        let avail = self
            .capacity()
            .saturating_sub(self.used - (end_b - start_b));
        let fit_b = utf8_prefix_bytes(insert, avail);
        let insert_slice = &insert.as_bytes()[..fit_b];
        let added_chars = insert[..fit_b].chars().count();
        // Refuse an un-fittable non-empty replacement atomically rather than deleting selection.
        if fit_b == 0 && (start_b == end_b || !insert.is_empty()) {
            return false;
        }
        let old_used = self.used;
        let tail_len = old_used - end_b;
        let new_end_b = start_b + fit_b;
        let new_used = new_end_b + tail_len;
        let bytes = self.buf.as_mut_bytes();
        bytes.copy_within(end_b..old_used, new_end_b);
        bytes[start_b..new_end_b].copy_from_slice(insert_slice);
        if new_used < old_used {
            ofw_secret::wipe(&mut bytes[new_used..old_used]);
        }
        self.used = new_used;
        self.anchor = start + added_chars;
        self.caret = self.anchor;
        true
    }
}

#[cfg(test)]
impl Drop for SecureBuffer {
    fn drop(&mut self) {
        ofw_secret::watch::watch(&mut self.buf);
    }
}

fn scalar_to_byte(text: &str, scalar_index: usize) -> usize {
    text.char_indices()
        .nth(scalar_index)
        .map_or(text.len(), |(b, _)| b)
}

fn utf8_prefix_bytes(text: &str, max_bytes: usize) -> usize {
    let mut cut = 0;
    for (idx, ch) in text.char_indices() {
        let next = idx + ch.len_utf8();
        if next > max_bytes {
            break;
        }
        cut = next;
    }
    cut
}
