//! A page: a title and lines of text that already fit the screen, scrolled if there are more
//! than fit at once.

use super::text::{group, inert, wrap_exact, wrap_words};
use zeroize::Zeroize;

/// Characters per line of the body: 22 of the 10-pixel font, leaving a margin on the left and a
/// gutter on the right for the scroll marks.
pub const COLUMNS: usize = 22;
/// Addresses, ids and scripts are shown four characters at a time, as on Frostsnap devices,
/// and as many whole groups to a line as fit.
const GROUP: usize = 4;
const GROUPS_PER_LINE: usize = (COLUMNS + 1) / (GROUP + 1);

/// How a line is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Plain,
    /// What the user checks: names, amounts, codes, words.
    Strong,
    /// Labels and asides.
    Dim,
    Warn,
    Good,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub text: String,
    pub tone: Tone,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Page {
    pub title: String,
    pub lines: Vec<Line>,
}

/// A page may hold a backup's words: they are wiped when it goes.
impl Drop for Page {
    fn drop(&mut self) {
        for line in &mut self.lines {
            line.text.zeroize();
        }
    }
}

impl Page {
    pub fn new(title: &str) -> Self {
        Page {
            title: inert(title),
            lines: vec![],
        }
    }

    /// The signer's own words, wrapped at spaces.
    pub fn say(self, text: &str) -> Self {
        self.prose(text, Tone::Plain)
    }

    pub fn note(self, text: &str) -> Self {
        self.prose(text, Tone::Dim)
    }

    pub fn warn(self, text: &str) -> Self {
        self.prose(text, Tone::Warn)
    }

    pub fn good(self, text: &str) -> Self {
        self.prose(text, Tone::Good)
    }

    /// Text that must be shown exactly, app text above all: made inert and cut into lines
    /// without losing a character.
    pub fn show(mut self, text: &str, tone: Tone) -> Self {
        let lines = wrap_exact(&inert(text), COLUMNS);
        let lines = lines.into_iter().map(|text| Line { text, tone });
        self.lines.extend(lines);
        self
    }

    /// Text to compare character by character, such as an address: made inert, in groups of
    /// four, and never a group split across lines.
    pub fn show_grouped(mut self, text: &str, tone: Tone) -> Self {
        let chars: Vec<char> = inert(text).chars().collect();
        for line in chars.chunks(GROUP * GROUPS_PER_LINE) {
            let text = group(&line.iter().collect::<String>(), GROUP);
            self.lines.push(Line { text, tone });
        }
        self
    }

    pub fn gap(mut self) -> Self {
        self.lines.push(Line {
            text: String::new(),
            tone: Tone::Plain,
        });
        self
    }

    /// The title and every line, one per line: for tests, and for the log.
    pub fn text(&self) -> String {
        let lines = self.lines.iter().map(|line| line.text.as_str());
        std::iter::once(self.title.as_str())
            .chain(lines)
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn prose(mut self, text: &str, tone: Tone) -> Self {
        let lines = wrap_words(&inert(text), COLUMNS);
        self.lines
            .extend(lines.into_iter().map(|text| Line { text, tone }));
        self
    }
}
