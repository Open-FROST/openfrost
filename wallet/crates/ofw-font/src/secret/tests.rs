use ofw_raster::{PixelFormat, PixelLayout};
use ofw_secret::watch::{self, Wiped};

use super::*;
use crate::REGULAR;

const PX: f32 = 26.0;

fn font() -> Font<'static> {
    Font::parse(REGULAR).unwrap()
}

/// `assert_wiped` checks that one buffer of `len` bytes held glyphs, and that the `Secret`'s own
/// drop left every byte of the buffer zero.
fn assert_wiped(record: &[Wiped], len: usize) {
    assert_eq!(record.len(), 1, "one buffer is wiped");
    let before = record[0].before();
    let after = record[0].after();
    assert_eq!((before.len(), after.bytes.len()), (len, len));
    assert!(before.iter().any(|&byte| byte != 0), "the run held glyphs");
    assert_eq!(after.len, 0);
    let zero = after.bytes.iter().all(|&byte| byte == 0);
    assert!(zero, "the wipe left a byte");
}

#[test]
fn dropping_a_run_wipes_its_glyphs() {
    let font = font();
    let cache = SecretGlyphCache::new(&font, PX).unwrap();
    watch::take();
    let run = cache.layout(&Secret::from_bytes(b"abandon")).unwrap();
    drop(run);
    assert_wiped(&watch::take(), 7 * GLYPH + WIDTH);
}

#[test]
fn a_refused_layout_wipes_the_glyphs_placed_before_the_refusal() {
    let font = font();
    let cache = SecretGlyphCache::new(&font, PX).unwrap();
    watch::take();
    let refused = cache.layout(&Secret::from_bytes(b"abc\x01def")).map(|_| ());
    assert_eq!(refused, Err(SecretTextError::OutsideAlphabet));
    let record = watch::take();
    assert_wiped(&record, 7 * GLYPH + WIDTH);
    assert_eq!(record[0].before()[..GLYPH], [b'a' - FIRST, 0, 0, 0, 0]);
}

#[test]
fn the_cache_is_the_same_after_drawing_two_different_secrets() {
    let font = font();
    let cache = SecretGlyphCache::new(&font, PX).unwrap();
    let contents = |cache: &SecretGlyphCache| {
        let glyphs = cache.glyphs.iter();
        glyphs
            .map(|glyph| (glyph.mask.clone(), glyph.left, glyph.top))
            .collect::<Vec<_>>()
    };
    let fresh = contents(&cache);
    assert_eq!(fresh.len(), usize::from(LAST - FIRST) + 1);
    assert!(fresh[1..].iter().all(|(mask, ..)| !mask.alpha.is_empty()));
    let layout = PixelLayout {
        width: 200,
        height: 40,
        stride: 800,
        format: PixelFormat::Rgba8888,
    };
    for secret in [&b"abandon"[..], b"zoo 42"] {
        let mut pixels = vec![0; 800 * 40];
        let mut surface = Surface::new(&mut pixels, layout).unwrap();
        let run = cache.layout(&Secret::from_bytes(secret)).unwrap();
        run.draw(&mut surface, 0.0, 30.0, Color::hex(0x102F3B));
        assert!(pixels.iter().any(|&byte| byte != 0), "the run drew nothing");
        assert_eq!(contents(&cache), fresh);
    }
}
