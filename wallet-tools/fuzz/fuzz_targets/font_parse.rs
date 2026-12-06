//! This target feeds arbitrary bytes to the font parser, and reads every part of each font that
//! parses, so a panic anywhere in the font code shows up as a crash.

#![no_main]

use libfuzzer_sys::fuzz_target;
use ofw_font::{ellipsize, layout_line, wrap, Font, GlyphCache, GlyphId};

/// This many glyphs reach composites and kerning, and each run stays fast.
const GLYPHS: u16 = 64;
const PX: f32 = 16.0;
const WIDTH: f32 = 40.0;
const TEXT: &str = "AVO e\u{301} é₿◊ \u{10000}";

fuzz_target!(|data: &[u8]| {
    let Ok(font) = Font::parse(data) else {
        return;
    };
    let mut cache = GlyphCache::new();
    for id in (0..font.glyph_count().min(GLYPHS)).map(GlyphId) {
        font.advance(id);
        font.kerning(id, GlyphId(1));
        font.outline(id);
        cache.mask(&font, id, PX);
    }
    layout_line(&font, TEXT, PX);
    ellipsize(&font, TEXT, PX, WIDTH);
    wrap(&font, TEXT, PX, WIDTH);
});
