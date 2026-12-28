//! The sample editor keeps the marked document separate until the input method commits it.
use ofw_ui::{wipe_string, Event, TextInfo};

#[derive(Default)]
pub struct Mark(Option<TextInfo>);

impl Drop for Mark {
    fn drop(&mut self) {
        if let Some(info) = &mut self.0 {
            wipe_string(&mut info.value);
        }
    }
}

impl Mark {
    pub fn document(&self, committed: &str) -> TextInfo {
        self.0.clone().unwrap_or_else(|| {
            let caret = committed.chars().count();
            TextInfo {
                value: committed.into(),
                selection: (caret, caret),
                caret,
                ..TextInfo::default()
            }
        })
    }

    pub fn edit(&mut self, committed: &mut String, ev: &Event) -> bool {
        let (range, text, selection) = match ev {
            Event::ImePreedit { text, caret } => (None, text, Some((*caret, *caret))),
            Event::ImePreeditRange {
                text,
                range,
                selection,
            } => (*range, text, Some(*selection)),
            Event::ImeUnmark => return self.accept(committed),
            Event::ImeCommit(text) => (None, text, None),
            Event::ImeReplace { text, range } => (Some(*range), text, None),
            _ => return false,
        };
        if selection.is_some() && text.is_empty() {
            *self = Self::default();
            return true;
        }
        let (value, start) = self.replaced(committed, range, text);
        if let Some(span) = selection {
            self.update(value, start, text.chars().count(), span);
        } else {
            *self = Self::default();
            wipe_string(committed);
            *committed = value;
        }
        true
    }

    fn accept(&mut self, committed: &mut String) -> bool {
        let Some(doc) = self.0.take() else {
            return false;
        };
        wipe_string(committed);
        *committed = doc.value;
        true
    }

    fn replaced(
        &self,
        committed: &str,
        range: Option<(usize, usize)>,
        text: &str,
    ) -> (String, usize) {
        let mark = self.0.as_ref();
        let source = mark.map_or(committed, |m| &m.value);
        let len = source.chars().count();
        let (a, b) = range.or_else(|| mark?.marked_range).unwrap_or((len, len));
        let start = a.min(len);
        (splice(source, start, b.max(start), text), start)
    }

    fn update(&mut self, value: String, start: usize, count: usize, span: (usize, usize)) {
        let selection = (start + span.0.min(count), start + span.1.min(count));
        *self = Self(Some(TextInfo {
            value,
            selection,
            caret: selection.1,
            marked_range: Some((start, start + count)),
            ..TextInfo::default()
        }));
    }
}

fn splice(source: &str, start: usize, end: usize, text: &str) -> String {
    let left = source.chars().take(start);
    let right = source.chars().skip(end);
    left.chain(text.chars()).chain(right).collect()
}
