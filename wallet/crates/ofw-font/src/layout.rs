//! This module places glyphs along a line, left to right with kerning. It also fits text to a
//! width by cutting with an ellipsis or wrapping at spaces.
//!
//! Layout maps each character to one glyph and doesn't shape text, so a script that needs
//! shaping shows each character separately. A size outside `f32::MIN_POSITIVE..=16384.0` lays out
//! with a scale of zero, so positions and widths stay finite. A glyph with zero advance and ink
//! centres its ink over the advance box of the last glyph with a nonzero advance. That mark takes
//! no kerning, leaves the pen in place, and becomes the previous glyph. A mark between two
//! letters therefore blocks their pair kerning. Layout places marks horizontally only, without
//! vertical mark attachment, so a mark above a capital can touch the top of the capital.
//! Precomposed letters such as É draw their accent above the capital.

use crate::parse::{Font, GlyphId};

const ELLIPSIS: char = '…';
/// This size is eight times the glyph cache's 2048 px side cap, far beyond any text on a screen.
/// With at most 65,535 units per glyph at 16 units per em, positions stay finite for any text
/// that fits in memory.
const MAX_LAYOUT_PX: f32 = 16384.0;

/// `PositionedGlyph` is one glyph of a laid-out line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PositionedGlyph {
    /// This is the glyph to draw.
    pub id: GlyphId,
    /// This is the glyph's pen position on the baseline, in pixels from the start of the line.
    /// For a zero-advance mark with ink after a base glyph, `x` centres the mark's ink over the
    /// base's advance box.
    pub x: f32,
    /// This is the byte offset in the text of the character the glyph shows.
    pub index: usize,
}

/// `Line` is a line of text laid out at one size.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Line {
    /// These are the glyphs, one per character, from left to right.
    pub glyphs: Vec<PositionedGlyph>,
    /// This is the line's advance width in pixels.
    pub width: f32,
}

/// `Base` is the position and advance of the glyph that a following mark centres over. It stays
/// out of `Copy` for the same reason as `Pen`.
#[derive(Clone)]
struct Base {
    x: f32,
    advance: f32,
}

/// `Pen` moves along a line a character at a time, kerns pairs, and centres zero-advance marks
/// with ink over the preceding base glyph. Plain text and secret text both place glyphs with a
/// pen, so both put each glyph in the same place. `Pen` stays out of `Copy` because the secret path
/// holds a pen over secret text. Only the plain path clones a pen. The secret path never clones a
/// pen or puts one on the heap. The compiler may still keep pen state in registers or stack slots.
#[derive(Clone)]
pub(crate) struct Pen<'f, 'a> {
    font: &'f Font<'a>,
    scale: f32,
    previous: Option<GlyphId>,
    base: Option<Base>,
    /// This is the pen position, which is the width of the line so far.
    pub(crate) x: f32,
}

impl<'f, 'a> Pen<'f, 'a> {
    pub(crate) fn new(font: &'f Font<'a>, px: f32) -> Pen<'f, 'a> {
        let scale = match (f32::MIN_POSITIVE..=MAX_LAYOUT_PX).contains(&px) {
            true => font.scale(px),
            false => 0.0,
        };
        Pen {
            font,
            scale,
            previous: None,
            base: None,
            x: 0.0,
        }
    }

    /// `place` places a character's glyph, and gives the glyph and its pen position.
    pub(crate) fn place(&mut self, c: char) -> (GlyphId, f32) {
        let id = self.font.glyph(c);
        let advance = self.font.advance(id);
        if advance == 0.0 {
            if let (Some(base), Some(centre)) = (self.base.as_ref(), self.font.ink_centre(id)) {
                let x = base.x + base.advance / 2.0 - centre * self.scale;
                self.previous = Some(id);
                return (id, x);
            }
        }
        if let Some(previous) = self.previous {
            self.x += self.font.kerning(previous, id) * self.scale;
        }
        let x = self.x;
        let pixel_advance = advance * self.scale;
        self.x += pixel_advance;
        if advance != 0.0 {
            self.base = Some(Base {
                x,
                advance: pixel_advance,
            });
        }
        self.previous = Some(id);
        (id, x)
    }

    /// `width_with` gives the line's width with one more character.
    fn width_with(&self, c: char) -> f32 {
        let mut next = self.clone();
        next.place(c);
        next.x
    }
}

/// `fits` says whether a width fits a limit. A width or a limit that isn't a number never fits.
fn fits(width: f32, limit: f32) -> bool {
    width <= limit
}

/// `layout_line` places every character of `text` on one line at `px` pixels to the em. A
/// zero-advance glyph with ink after a base glyph centres its ink over the base's advance box,
/// without kerning or moving the pen. That mark becomes the previous glyph, so a mark between two
/// letters blocks their pair kerning. A size outside `f32::MIN_POSITIVE..=16384.0` lays out with
/// a scale of zero, so positions and the width stay finite. `layout_line` shows text in character
/// order without filtering, so untrusted text goes through [`display_safe`](crate::display_safe)
/// first.
pub fn layout_line(font: &Font, text: &str, px: f32) -> Line {
    let mut pen = Pen::new(font, px);
    let glyphs = text.char_indices().map(|(index, c)| {
        let (id, x) = pen.place(c);
        PositionedGlyph { id, x, index }
    });
    let glyphs = glyphs.collect();
    Line {
        glyphs,
        width: pen.x,
    }
}

/// `ellipsize` gives `text` unchanged when `text` fits `max_width` pixels. Otherwise it gives the
/// longest prefix that fits with "…" after the prefix and doesn't end in a space. It gives an
/// empty string when even "…" exceeds the width. It stops reading at the first character that
/// pushes the line past the width. Later negative kerning therefore never brings an overflowing
/// text back within the limit. A size outside `f32::MIN_POSITIVE..=16384.0` lays out with a scale
/// of zero. The returned text always fits.
pub fn ellipsize(font: &Font, text: &str, px: f32, max_width: f32) -> String {
    let mut pen = Pen::new(font, px);
    let mut cut = None;
    let mut previous: Option<char> = None;
    for (index, c) in text.char_indices() {
        let word_end = previous.is_none_or(|previous| !previous.is_whitespace());
        if word_end && fits(pen.width_with(ELLIPSIS), max_width) {
            cut = Some(index);
        }
        pen.place(c);
        if !fits(pen.x, max_width) {
            return match cut {
                Some(cut) => format!("{}{ELLIPSIS}", &text[..cut]),
                None => String::new(),
            };
        }
        previous = Some(c);
    }
    text.to_string()
}

/// `wrap` breaks `text` into lines no wider than `width` pixels. It breaks lines at spaces, and
/// inside a word only when the word is wider than a whole line. Each newline starts a new line,
/// and a line never starts or ends with a space. Empty paragraphs produce empty lines. `wrap`
/// splits an overflowing word at the first overflowing prefix, and keeps at least one character
/// per fragment even when that character exceeds `width`. `wrap` never splits a word before a
/// zero-advance glyph, so a mark in a split word stays with its base. A size outside
/// `f32::MIN_POSITIVE..=16384.0` lays out with a scale of zero.
pub fn wrap(font: &Font, text: &str, px: f32, width: f32) -> Vec<String> {
    let start = Pen::new(font, px);
    let mut wrapper = Wrapper {
        pen: start.clone(),
        start,
        width,
        line: String::new(),
        lines: Vec::new(),
    };
    for paragraph in text.split('\n') {
        for word in paragraph.split(' ').filter(|word| !word.is_empty()) {
            wrapper.word(word);
        }
        wrapper.end_line();
    }
    wrapper.lines
}

/// `Wrapper` fills lines a word at a time.
struct Wrapper<'f, 'a> {
    start: Pen<'f, 'a>,
    pen: Pen<'f, 'a>,
    width: f32,
    line: String,
    lines: Vec<String>,
}

impl Wrapper<'_, '_> {
    /// `word` adds a word after a space, or starts a new line with the word when the line has
    /// no room left.
    fn word(&mut self, word: &str) {
        if !self.line.is_empty() {
            let mut trial = self.pen.clone();
            for c in std::iter::once(' ').chain(word.chars()) {
                trial.place(c);
            }
            if fits(trial.x, self.width) {
                self.line.push(' ');
                self.line.push_str(word);
                self.pen = trial;
                return;
            }
            self.end_line();
        }
        let mut trial = self.start.clone();
        for c in word.chars() {
            trial.place(c);
        }
        if fits(trial.x, self.width) {
            self.line.push_str(word);
            self.pen = trial;
        } else {
            word.chars().for_each(|c| self.character(c));
        }
    }

    /// `character` adds one character, and starts a new line first when a nonzero-advance glyph
    /// would overflow a non-empty line.
    fn character(&mut self, c: char) {
        let font = self.pen.font;
        let zero_advance = font.advance(font.glyph(c)) == 0.0;
        if !zero_advance && !fits(self.pen.width_with(c), self.width) && !self.line.is_empty() {
            self.end_line();
        }
        self.pen.place(c);
        self.line.push(c);
    }

    fn end_line(&mut self) {
        self.lines.push(std::mem::take(&mut self.line));
        self.pen = self.start.clone();
    }
}

#[cfg(test)]
mod tests {
    use std::marker::PhantomData;

    use super::Pen;

    #[test]
    fn pen_is_not_copy() {
        trait NotCopy {
            const IS_COPY: bool = false;
        }
        impl<T> NotCopy for T {}

        struct Probe<T>(PhantomData<T>);
        impl<T: Copy> Probe<T> {
            const IS_COPY: bool = true;
        }

        const { assert!(Probe::<u32>::IS_COPY) };
        const { assert!(!Probe::<Pen<'_, '_>>::IS_COPY) };
    }
}
