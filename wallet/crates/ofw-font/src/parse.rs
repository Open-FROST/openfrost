//! This module reads a font's table directory and its header tables, and holds the parsed
//! [`Font`].

use std::fmt;
use std::ops::RangeInclusive;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::bytes::Bytes;
use crate::cmap::Cmap;
use crate::glyf::Glyphs;
use crate::kern::Kerning;
use crate::outline::Outline;
use crate::raster::Path;

const TRUETYPE: u32 = 0x0001_0000;
const APPLE_TRUETYPE: u32 = u32::from_be_bytes(*b"true");
const CFF: u32 = u32::from_be_bytes(*b"OTTO");
const COLLECTION: u32 = u32::from_be_bytes(*b"ttcf");
const DIRECTORY: usize = 12;
const RECORD: usize = 16;
const HEAD_LEN: usize = 54;
const HEAD_MAGIC: u32 = 0x5F0F_3CF5;
const HHEA_LEN: usize = 36;
/// Each long horizontal metric holds an advance and a left side bearing, two bytes each.
const LONG_METRIC: usize = 4;
/// OpenType allows 16 to 16384 font units to the em.
const UNITS_PER_EM: RangeInclusive<u16> = 16..=16384;

/// Each parsed font takes the next number, so a glyph cache keeps faces apart.
static NEXT_FONT: AtomicU64 = AtomicU64::new(0);

/// `FontError` says why a font can't be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontError {
    /// The data ends before a table or a field that the font promises.
    Truncated,
    /// The font lacks a table this parser needs, named by its tag.
    MissingTable(&'static str),
    /// A field holds a value outside its allowed range.
    Invalid(&'static str),
    /// The font uses a format this parser doesn't read, such as CFF outlines.
    Unsupported(&'static str),
}

impl fmt::Display for FontError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FontError::Truncated => write!(f, "the font ends before the data it promises"),
            FontError::MissingTable(tag) => write!(f, "the font has no {tag} table"),
            FontError::Invalid(field) => write!(f, "the font's {field} is invalid"),
            FontError::Unsupported(what) => write!(f, "the parser doesn't read {what}"),
        }
    }
}

impl std::error::Error for FontError {}

fn need<T>(value: Option<T>) -> Result<T, FontError> {
    value.ok_or(FontError::Truncated)
}

/// `Directory` finds a font's tables by their tags.
struct Directory<'a> {
    data: Bytes<'a>,
    count: usize,
}

impl<'a> Directory<'a> {
    /// `read` checks the font's version and that every table lies within the data.
    fn read(data: Bytes<'a>) -> Result<Directory<'a>, FontError> {
        match need(data.u32(0))? {
            TRUETYPE | APPLE_TRUETYPE => {}
            CFF => return Err(FontError::Unsupported("CFF outlines")),
            COLLECTION => return Err(FontError::Unsupported("font collections")),
            _ => return Err(FontError::Invalid("sfnt version")),
        }
        let count = usize::from(need(data.u16(4))?);
        let directory = Directory { data, count };
        for index in 0..count {
            directory.record(index)?;
        }
        Ok(directory)
    }

    /// `record` gives the tag and the data of one table.
    fn record(&self, index: usize) -> Result<(&'a [u8], Bytes<'a>), FontError> {
        let at = DIRECTORY + index * RECORD;
        let tag = need(self.data.slice(at, 4))?.raw();
        let offset = need(self.data.u32(at + 8))? as usize;
        let len = need(self.data.u32(at + 12))? as usize;
        Ok((tag, need(self.data.slice(offset, len))?))
    }

    fn find(&self, tag: &str) -> Option<Bytes<'a>> {
        (0..self.count).find_map(|index| match self.record(index) {
            Ok((found, table)) if found == tag.as_bytes() => Some(table),
            _ => None,
        })
    }

    fn require(&self, tag: &'static str) -> Result<Bytes<'a>, FontError> {
        self.find(tag).ok_or(FontError::MissingTable(tag))
    }
}

/// `GlyphId` names one glyph of a font, by its index in the font.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct GlyphId(pub u16);

impl GlyphId {
    /// This is the glyph a font shows for a character it lacks, often a box.
    pub const NOTDEF: GlyphId = GlyphId(0);
}

/// `LineMetrics` gives a face's vertical measures at one size, in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LineMetrics {
    /// This is how far the face reaches above the baseline.
    pub ascent: f32,
    /// This is how far the face reaches below the baseline, as a positive number.
    pub descent: f32,
    /// This is the space the face asks for between one line's descent and the next line's
    /// ascent.
    pub line_gap: f32,
}

impl LineMetrics {
    /// `height` gives the distance between two baselines.
    pub fn height(&self) -> f32 {
        self.ascent + self.descent + self.line_gap
    }
}

/// `Font` is a TrueType face read from bytes that it borrows. The wallet's own faces live as
/// long as the program, so they are `Font<'static>`.
#[derive(Clone)]
pub struct Font<'a> {
    id: u64,
    units_per_em: u16,
    glyph_count: u16,
    ascender: i16,
    descender: i16,
    line_gap: i16,
    long_metrics: u16,
    metrics: Bytes<'a>,
    cmap: Cmap<'a>,
    glyphs: Glyphs<'a>,
    kerning: Kerning<'a>,
}

impl<'a> Font<'a> {
    /// `parse` reads a TrueType font. It checks the tables it needs up front, so a truncated or
    /// broken font gives an error here and later reads never panic.
    pub fn parse(bytes: &'a [u8]) -> Result<Font<'a>, FontError> {
        let tables = Directory::read(Bytes::new(bytes))?;
        let (units_per_em, long_loca) = head(tables.require("head")?)?;
        let glyph_count = glyph_count(tables.require("maxp")?)?;
        let hhea = tables.require("hhea")?;
        let long_metrics = long_metrics(hhea, glyph_count)?;
        let metrics = tables.require("hmtx")?;
        let metrics = need(metrics.slice(0, usize::from(long_metrics) * LONG_METRIC))?;
        let (loca, glyf) = (tables.require("loca")?, tables.require("glyf")?);
        Ok(Font {
            id: NEXT_FONT.fetch_add(1, Ordering::Relaxed),
            units_per_em,
            glyph_count,
            ascender: need(hhea.i16(4))?,
            descender: need(hhea.i16(6))?,
            line_gap: need(hhea.i16(8))?,
            long_metrics,
            metrics,
            cmap: Cmap::parse(tables.require("cmap")?)?,
            glyphs: Glyphs::parse(loca, glyf, long_loca, glyph_count)?,
            kerning: Kerning::parse(tables.find("GPOS"), tables.find("kern")),
        })
    }

    /// `glyph` gives the glyph for a character, or [`GlyphId::NOTDEF`] when the font has no glyph
    /// for the character.
    pub fn glyph(&self, c: char) -> GlyphId {
        match self.cmap.lookup(u32::from(c)).map(u16::try_from) {
            Some(Ok(id)) if id < self.glyph_count => GlyphId(id),
            _ => GlyphId::NOTDEF,
        }
    }

    /// `advance` gives how far the pen moves after a glyph, in font units. A glyph past the
    /// long metrics takes the last long metric's advance, as TrueType specifies.
    pub fn advance(&self, id: GlyphId) -> f32 {
        if id.0 >= self.glyph_count {
            return 0.0;
        }
        let index = usize::from(id.0.min(self.long_metrics - 1));
        self.metrics.u16(index * LONG_METRIC).map_or(0.0, f32::from)
    }

    /// `kerning` gives the change to the space between two glyphs, in font units. It's negative
    /// when the pair moves closer together.
    pub fn kerning(&self, left: GlyphId, right: GlyphId) -> f32 {
        self.kerning.between(left.0, right.0) as f32
    }

    /// `outline` gives a glyph's outline in font units, with the pen at the origin and y
    /// pointing down from the baseline, as on a canvas. Scaling it by `px / units_per_em` gives
    /// the glyph at `px` pixels to the em.
    pub fn outline(&self, id: GlyphId) -> Path {
        self.decode(id).to_path(|x, y| (x, -y))
    }

    /// `units_per_em` gives the number of font units in one em, which sets the outlines' scale.
    pub fn units_per_em(&self) -> u16 {
        self.units_per_em
    }

    /// `glyph_count` gives the number of glyphs in the font.
    pub fn glyph_count(&self) -> u16 {
        self.glyph_count
    }

    /// `line_metrics` gives the face's ascent, descent and line gap at `px` pixels to the em.
    pub fn line_metrics(&self, px: f32) -> LineMetrics {
        let scale = self.scale(px);
        LineMetrics {
            ascent: f32::from(self.ascender) * scale,
            descent: -f32::from(self.descender) * scale,
            line_gap: f32::from(self.line_gap) * scale,
        }
    }

    pub(crate) fn scale(&self, px: f32) -> f32 {
        px / f32::from(self.units_per_em)
    }

    pub(crate) fn id(&self) -> u64 {
        self.id
    }

    pub(crate) fn decode(&self, id: GlyphId) -> Outline {
        self.glyphs.outline(id.0)
    }
}

impl fmt::Debug for Font<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Font")
            .field("units_per_em", &self.units_per_em)
            .field("glyph_count", &self.glyph_count)
            .finish_non_exhaustive()
    }
}

/// `head` gives the units per em, and whether loca holds long offsets.
fn head(table: Bytes) -> Result<(u16, bool), FontError> {
    need(table.slice(0, HEAD_LEN))?;
    if table.u32(12) != Some(HEAD_MAGIC) {
        return Err(FontError::Invalid("head magic number"));
    }
    let units_per_em = need(table.u16(18))?;
    if !UNITS_PER_EM.contains(&units_per_em) {
        return Err(FontError::Invalid("units per em"));
    }
    match need(table.i16(50))? {
        0 => Ok((units_per_em, false)),
        1 => Ok((units_per_em, true)),
        _ => Err(FontError::Invalid("loca format")),
    }
}

fn glyph_count(maxp: Bytes) -> Result<u16, FontError> {
    match need(maxp.u16(4))? {
        0 => Err(FontError::Invalid("glyph count")),
        count => Ok(count),
    }
}

/// `long_metrics` gives how many glyphs have an advance of their own in hmtx.
fn long_metrics(hhea: Bytes, glyph_count: u16) -> Result<u16, FontError> {
    need(hhea.slice(0, HHEA_LEN))?;
    match need(hhea.u16(34))? {
        count if (1..=glyph_count).contains(&count) => Ok(count),
        _ => Err(FontError::Invalid("number of horizontal metrics")),
    }
}
