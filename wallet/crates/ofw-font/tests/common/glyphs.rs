//! This module builds the glyphs of the tiny test fonts, one for each case the tests draw.

use super::*;

/// The crowd glyph holds this many points, all at the origin, so two crowds pass the limit.
const CROWD_POINTS: u16 = 65_000;
/// The zigzag runs 3000 edges up and down 2000 px at 100 px to the em, about 6 million pixels
/// of edge in all.
const ZIGZAG_POINTS: u16 = 3000;
const ZIGZAG_RISE: i16 = 20_000;
const ON_CURVE: u8 = 0x01;
const SAME_REPEATED: u8 = 0x39;
const ON_REPEATED: u8 = 0x09;
const NO_CONTOURS: u16 = 0xFFFF;
const MORE: u16 = 0x0020;
const WORD_OFFSETS: u16 = 0x0003;

/// `rectangle` is a simple glyph from the origin to `(width, height)`, with four on-curve points.
fn rectangle(width: u16, height: u16) -> Vec<u8> {
    let mut glyph = words(&[1, 0, 0, width, height, 3, 0]);
    glyph.extend([ON_CURVE; 4]);
    glyph.extend(words(&[0, width, 0, neg(-(width as i16))]));
    glyph.extend(words(&[0, 0, height, 0]));
    glyph
}

/// `round` is four off-curve points on a diamond, which TrueType draws as a rounded shape
/// through the midpoints of the diamond's sides.
fn round() -> Vec<u8> {
    let mut glyph = words(&[1, 0, 0, 500, 500, 3, 0]);
    glyph.extend([0; 4]);
    glyph.extend(words(&[250, 250, neg(-250), neg(-250)]));
    glyph.extend(words(&[0, 250, 250, neg(-250)]));
    glyph
}

/// `crowd` is one contour of [`CROWD_POINTS`] points, written as repeated flags that keep every
/// point at the origin.
fn crowd() -> Vec<u8> {
    let mut glyph = words(&[1, 0, 0, 0, 0, CROWD_POINTS - 1, 0]);
    for start in (0..CROWD_POINTS).step_by(256) {
        glyph.extend([SAME_REPEATED, ((CROWD_POINTS - start).min(256) - 1) as u8]);
    }
    glyph
}

/// `zigzag` is one contour of [`ZIGZAG_POINTS`] points that runs up and down between (0, 0)
/// and (10, [`ZIGZAG_RISE`]).
fn zigzag() -> Vec<u8> {
    let mut glyph = words(&[1, 0, 0, 10, ZIGZAG_RISE as u16, ZIGZAG_POINTS - 1, 0]);
    for start in (0..ZIGZAG_POINTS).step_by(256) {
        glyph.extend([ON_REPEATED, ((ZIGZAG_POINTS - start).min(256) - 1) as u8]);
    }
    let step = |i: u16, size: i16| match i {
        0 => 0,
        _ if i % 2 == 1 => size as u16,
        _ => neg(-size),
    };
    glyph.extend(words(
        &(0..ZIGZAG_POINTS).map(|i| step(i, 10)).collect::<Vec<_>>(),
    ));
    glyph.extend(words(
        &(0..ZIGZAG_POINTS)
            .map(|i| step(i, ZIGZAG_RISE))
            .collect::<Vec<_>>(),
    ));
    glyph
}

/// `composite` joins components, each a glyph moved by a whole-unit offset.
fn composite(parts: &[u16]) -> Vec<u8> {
    let mut glyph = words(&[NO_CONTOURS, 0, 0, 0, 0]);
    for (index, &part) in parts.iter().enumerate() {
        let more = if index + 1 < parts.len() { MORE } else { 0 };
        glyph.extend(words(&[WORD_OFFSETS | more, part, 0, 0]));
    }
    glyph
}

/// `glyphs` gives every test glyph, in glyph id order.
pub(super) fn glyphs() -> Vec<Vec<u8>> {
    let crowd_id = CROWD.0;
    let square_id = SQUARE.0;
    vec![
        Vec::new(),
        rectangle(500, 500),
        rectangle(500, 500),
        // Word offsets that move the square 600 units right.
        words(&[
            NO_CONTOURS,
            MOVED_X,
            0,
            1100,
            500,
            WORD_OFFSETS,
            1,
            MOVED_X,
            0,
        ]),
        words(&[NO_CONTOURS, 0, 0, 0, 0, WORD_OFFSETS, 4, 0, 0]),
        round(),
        // Byte offsets of (10, 0) and one scale of 0.5.
        words(&[NO_CONTOURS, 0, 0, 0, 0, 0x000A, 1, 0x0A00, 0x2000]),
        // Two scales keep the width and halve the height.
        words(&[NO_CONTOURS, 0, 0, 0, 0, 0x0043, 1, 0, 0, 0x4000, 0x2000]),
        // A 2×2 matrix shears x by half of y. The offset scales independently on each axis.
        words(&[
            NO_CONTOURS,
            0,
            0,
            0,
            0,
            0x0883,
            1,
            0,
            200,
            0x4000,
            0,
            0x2000,
            0x4000,
        ]),
        rectangle(10, 30_000),
        crowd(),
        composite(&[crowd_id, square_id]),
        composite(&[crowd_id, crowd_id, square_id]),
        composite(&vec![square_id; usize::from(TOO_MANY_COMPONENTS)]),
        zigzag(),
        rectangle(500, 500),
        // The second square's point 0 sits on the first square's point 2, at (500, 500).
        words(&[
            NO_CONTOURS,
            0,
            0,
            0,
            0,
            WORD_OFFSETS | MORE,
            1,
            0,
            0,
            0,
            1,
            0x0200,
        ]),
        // A glyph of no contours, with only its header.
        words(&[0, 0, 0, 0, 0]),
        composite(&[HOLLOW.0, square_id]),
    ]
}
