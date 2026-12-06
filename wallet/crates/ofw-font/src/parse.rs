//! This module reads a font's table directory and its header tables, and holds the parsed
//! [`Font`].

use std::fmt;
use std::ops::RangeInclusive;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::bytes::Bytes;
use crate::cmap::Cmap;
use crate::directory::Directory;
use crate::glyf::Glyphs;
use crate::kern::Kerning;
use crate::outline::Outline;
use ofw_raster::Path;

const HEAD_LEN: usize = 54;
const HEAD_MAGIC: u32 = 0x5F0F_3CF5;
const HHEA_LEN: usize = 36;
/// Each long horizontal metric holds an advance and a left side bearing, two bytes each. The
/// glyphs past the long metrics have a two-byte left side bearing each.
const LONG_METRIC: usize = 4;
const SHORT_METRIC: usize = 2;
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

pub(crate) fn need<T>(value: Option<T>) -> Result<T, FontError> {
    value.ok_or(FontError::Truncated)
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
    /// `parse` reads a TrueType font. It checks table bounds, required headers and horizontal
    /// metrics up front. Glyph data is checked when decoded, and later reads never panic.
    pub fn parse(bytes: &'a [u8]) -> Result<Font<'a>, FontError> {
        let tables = Directory::read(Bytes::new(bytes))?;
        let (units_per_em, long_loca) = head(tables.require("head")?)?;
        let glyph_count = glyph_count(tables.require("maxp")?)?;
        let hhea = tables.require("hhea")?;
        let long_metrics = long_metrics(hhea, glyph_count)?;
        let metrics = tables.require("hmtx")?;
        let metric_bytes = usize::from(long_metrics) * LONG_METRIC
            + usize::from(glyph_count - long_metrics) * SHORT_METRIC;
        need(metrics.slice(0, metric_bytes))?;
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

    /// `line_metrics` gives the face's ascent, descent and line gap at `px` pixels to the em. A
    /// measure that a broken font gives the wrong sign comes out as zero.
    pub fn line_metrics(&self, px: f32) -> LineMetrics {
        let scale = self.scale(px);
        LineMetrics {
            ascent: (f32::from(self.ascender) * scale).max(0.0),
            descent: (-f32::from(self.descender) * scale).max(0.0),
            line_gap: (f32::from(self.line_gap) * scale).max(0.0),
        }
    }

    pub(crate) fn scale(&self, px: f32) -> f32 {
        px / f32::from(self.units_per_em)
    }

    pub(crate) fn id(&self) -> u64 {
        self.id
    }

    /// `decode` gives a glyph's outline with the pen at the origin. TrueType puts the pen
    /// `lsb` units left of the glyph's xMin, where hmtx gives the left side bearing `lsb`.
    /// In most fonts xMin and lsb are equal, so the shift is usually zero.
    pub(crate) fn decode(&self, id: GlyphId) -> Outline {
        let mut outline = self.glyphs.outline(id.0);
        let x_min = self.glyphs.x_min(id.0);
        if let (Some(x_min), Some(bearing)) = (x_min, self.left_side_bearing(id)) {
            outline.shift(0, f32::from(bearing) - f32::from(x_min), 0.0);
        }
        outline
    }

    /// `ink_centre` gives the horizontal centre of a glyph's ink box, in font units from its pen.
    pub(crate) fn ink_centre(&self, id: GlyphId) -> Option<f32> {
        let (x_min, x_max) = self.glyphs.x_bounds(id.0)?;
        let bearing = f32::from(self.left_side_bearing(id)?);
        Some(bearing + (f32::from(x_max) - f32::from(x_min)) / 2.0)
    }

    fn left_side_bearing(&self, id: GlyphId) -> Option<i16> {
        let long = usize::from(self.long_metrics);
        match usize::from(id.0) {
            index if index < long => self.metrics.i16(index * LONG_METRIC + 2),
            index => self
                .metrics
                .i16(long * LONG_METRIC + (index - long) * SHORT_METRIC),
        }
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
