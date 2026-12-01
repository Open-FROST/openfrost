//! A page is a title and lines of text that already fit the screen. A page scrolls if it has more
//! lines than fit at once.

use super::text::{group, inert, wrap_exact, wrap_words};
use zeroize::Zeroize;

/// This is how many characters fit on a line of the body. 22 characters of the 10-pixel font leave
/// a margin on the left and a gutter on the right for the scroll marks.
pub const COLUMNS: usize = 22;
/// Addresses, ids and scripts are shown four characters at a time, as on Frostsnap devices,
/// with as many whole groups to a line as fit.
const GROUP: usize = 4;
const GROUPS_PER_LINE: usize = (COLUMNS + 1) / (GROUP + 1);

/// `Tone` says how a line is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    /// The line is plain text, in white.
    Plain,
    /// The line is something the user checks, such as a name, an amount, a code or a word.
    Strong,
    /// The line is a label or an aside.
    Dim,
    /// The line is a warning, in red.
    Warn,
    /// The line is good news, in green.
    Good,
}

/// A `Line` is one line of a page, already short enough for the screen.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// This is the line's text.
    pub text: String,
    /// This is how the line is drawn.
    pub tone: Tone,
}

/// A `Page` is what one screen says, with a title and its lines.
#[derive(Clone, Debug, PartialEq)]
pub struct Page {
    /// This is the title, which the title bar shows.
    pub title: String,
    /// These are the body's lines, which scroll when there are more than fit.
    pub lines: Vec<Line>,
}

/// A page may hold a backup's words, so they are wiped when it goes.
impl Drop for Page {
    fn drop(&mut self) {
        for line in &mut self.lines {
            line.text.zeroize();
        }
    }
}

impl Page {
    /// `new` starts an empty page with `title`, made inert.
    pub fn new(title: &str) -> Self {
        Page {
            title: inert(title),
            lines: vec![],
        }
    }

    /// `say` adds the signer's own words, wrapped at spaces.
    pub fn say(self, text: &str) -> Self {
        self.prose(text, Tone::Plain)
    }

    /// `note` adds the signer's own words as a dim label or aside, wrapped at spaces.
    pub fn note(self, text: &str) -> Self {
        self.prose(text, Tone::Dim)
    }

    /// `warn` adds the signer's own words as a warning, wrapped at spaces.
    pub fn warn(self, text: &str) -> Self {
        self.prose(text, Tone::Warn)
    }

    /// `good` adds the signer's own words as good news, wrapped at spaces.
    pub fn good(self, text: &str) -> Self {
        self.prose(text, Tone::Good)
    }

    /// `show` adds text that must be shown exactly, app text above all. The text is made inert and
    /// cut into lines without losing a character.
    pub fn show(mut self, text: &str, tone: Tone) -> Self {
        let lines = wrap_exact(&inert(text), COLUMNS);
        let lines = lines.into_iter().map(|text| Line { text, tone });
        self.lines.extend(lines);
        self
    }

    /// `show_grouped` adds text to compare character by character, such as an address. The text is
    /// made inert and shown in groups of four, and no group is split across lines.
    pub fn show_grouped(mut self, text: &str, tone: Tone) -> Self {
        let chars: Vec<char> = inert(text).chars().collect();
        for line in chars.chunks(GROUP * GROUPS_PER_LINE) {
            let text = group(&line.iter().collect::<String>(), GROUP);
            self.lines.push(Line { text, tone });
        }
        self
    }

    /// `gap` adds an empty line.
    pub fn gap(mut self) -> Self {
        self.lines.push(Line {
            text: String::new(),
            tone: Tone::Plain,
        });
        self
    }

    /// `text` returns the title and every line, one per line, for tests and for the log.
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
