//! This module maps characters to glyphs through the font's cmap table. Format 4 covers the
//! Basic Multilingual Plane, and format 12 covers every plane.

use crate::bytes::Bytes;
use crate::parse::FontError;

const ENCODING_RECORD: usize = 8;
const UNICODE: u16 = 0;
const WINDOWS: u16 = 3;
const WINDOWS_BMP: u16 = 1;
const WINDOWS_FULL: u16 = 10;
/// Format 4's arrays start after a 14-byte header.
const SEGMENTS: usize = 14;
/// Format 12's groups start after a 16-byte header, and each holds three u32 values.
const GROUPS: usize = 16;
const GROUP: usize = 12;

/// `Cmap` is the one Unicode subtable a font is read through.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Cmap<'a> {
    /// Format 4 maps segments of the Basic Multilingual Plane.
    Segments { table: Bytes<'a>, count: usize },
    /// Format 12 maps sorted groups of characters from every plane.
    Groups(Bytes<'a>),
}

impl<'a> Cmap<'a> {
    /// `parse` picks a Unicode subtable. It prefers format 12, because format 12 covers every
    /// plane, and it skips a subtable that runs past the end of the table.
    pub(crate) fn parse(table: Bytes<'a>) -> Result<Cmap<'a>, FontError> {
        let count = usize::from(table.u16(2).ok_or(FontError::Truncated)?);
        let mut best = None;
        for index in 0..count {
            match unicode_subtable(table, index) {
                Some(groups @ Cmap::Groups(_)) => return Ok(groups),
                Some(segments) => best = best.or(Some(segments)),
                None => {}
            }
        }
        best.ok_or(FontError::Unsupported(
            "a cmap without a Unicode subtable in format 4 or 12",
        ))
    }

    /// `lookup` gives the glyph index the subtable holds for a character.
    pub(crate) fn lookup(self, c: u32) -> Option<u32> {
        match self {
            Cmap::Segments { table, count } => segment_lookup(table, count, u16::try_from(c).ok()?),
            Cmap::Groups(groups) => group_lookup(groups, c),
        }
    }
}

fn unicode_subtable(table: Bytes, index: usize) -> Option<Cmap> {
    let at = 4 + index * ENCODING_RECORD;
    let (platform, encoding) = (table.u16(at)?, table.u16(at + 2)?);
    let windows_unicode = platform == WINDOWS && matches!(encoding, WINDOWS_BMP | WINDOWS_FULL);
    if platform != UNICODE && !windows_unicode {
        return None;
    }
    let subtable = table.tail(table.u32(at + 4)? as usize)?;
    match subtable.u16(0)? {
        4 => {
            let count = usize::from(subtable.u16(6)?) / 2;
            subtable.slice(SEGMENTS, (4 * count + 1) * 2)?;
            Some(Cmap::Segments {
                table: subtable,
                count,
            })
        }
        12 => {
            let count = subtable.u32(12)? as usize;
            Some(Cmap::Groups(
                subtable.slice(GROUPS, count.checked_mul(GROUP)?)?,
            ))
        }
        _ => None,
    }
}

/// `segment_lookup` reads format 4. The segments hold the end codes, a pad, the start codes, the
/// deltas and the range offsets, in that order. A range offset points into the glyph array
/// from its own position.
fn segment_lookup(table: Bytes, count: usize, c: u16) -> Option<u32> {
    let starts = SEGMENTS + 2 * count + 2;
    let (deltas, offsets) = (starts + 2 * count, starts + 4 * count);
    let index = first_segment_ending_after(table, count, c)?;
    let start = table.u16(starts + 2 * index)?;
    if c < start {
        return None;
    }
    let delta = table.u16(deltas + 2 * index)?;
    let offset_at = offsets + 2 * index;
    let offset = usize::from(table.u16(offset_at)?);
    let glyph = match offset {
        0 => c,
        _ => match table.u16(offset_at + offset + 2 * usize::from(c - start))? {
            0 => return None,
            glyph => glyph,
        },
    };
    Some(u32::from(glyph.wrapping_add(delta)))
}

/// `first_segment_ending_after` finds the first segment whose end code is at least `c`.
fn first_segment_ending_after(table: Bytes, count: usize, c: u16) -> Option<usize> {
    let (mut low, mut high) = (0, count);
    while low < high {
        let middle = low + (high - low) / 2;
        match table.u16(SEGMENTS + 2 * middle)? < c {
            true => low = middle + 1,
            false => high = middle,
        }
    }
    (low < count).then_some(low)
}

/// `group_lookup` reads format 12, where each group maps a run of characters to a run of
/// glyphs.
fn group_lookup(groups: Bytes, c: u32) -> Option<u32> {
    let (mut low, mut high) = (0, groups.len() / GROUP);
    while low < high {
        let middle = low + (high - low) / 2;
        let at = middle * GROUP;
        let (start, end) = (groups.u32(at)?, groups.u32(at + 4)?);
        if c < start {
            high = middle;
        } else if c > end {
            low = middle + 1;
        } else {
            return groups.u32(at + 8)?.checked_add(c - start);
        }
    }
    None
}
