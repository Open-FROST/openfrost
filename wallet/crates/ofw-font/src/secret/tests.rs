use ofw_raster::{Mask, PixelFormat, PixelLayout};
use ofw_secret::watch::{self, Wiped};

use super::*;
use crate::{GlyphCache, GlyphId, REGULAR, SEMIBOLD};

const PX: f32 = 26.0;
const ALPHABET_LEN: usize = (LAST - FIRST) as usize + 1;
const SURFACE_SIDE: u32 = 16;
const SURFACE_STRIDE: u32 = SURFACE_SIDE * 4;
const INK: Color = Color::hex(0x102F3B);
/// The small secrets start one pixel in, with the baseline 12 pixels down the 16-pixel surface.
const PEN_X: f32 = 1.0;
const BASELINE_Y: f32 = 12.0;

/// An app draws secret text at the user's font scale, so its sizes can fall anywhere in the range.
/// 39.375 px stands for a size that isn't whole, such as 26.25 px at a scale of 1.5.
const SIZES: [f32; 15] = [
    1.0,
    8.0,
    11.0,
    13.0,
    16.0,
    20.0,
    26.0,
    32.0,
    39.375,
    48.0,
    64.0,
    96.0,
    128.0,
    256.0,
    MAX_SECRET_PX,
];

type Snapshot = Vec<(Mask, i32, i32)>;

fn font() -> Font<'static> {
    Font::parse(REGULAR).unwrap()
}

/// `assert_wiped` checks that one buffer of `len` bytes held glyphs, and that the `Secret`'s own
/// drop left every byte of the buffer zero.
fn assert_wiped(record: &[Wiped], len: usize) {
    assert_eq!(record.len(), 1, "one buffer is wiped");
    let before = record[0].before();
    assert_eq!(before.len(), len);
    assert!(before.iter().any(|&byte| byte != 0), "the run held glyphs");
    assert_eq!(left_zero(&record[0]), Some(len), "the wipe left a byte");
}

/// `left_zero` gives the buffer's length when the `Secret`'s own drop left its length and every
/// byte zero.
fn left_zero(wiped: &Wiped) -> Option<usize> {
    let after = wiped.after();
    let zero = after.len == 0 && after.bytes.iter().all(|&byte| byte == 0);
    zero.then_some(after.bytes.len())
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

/// Destructuring `SecretGlyphCache` and `Glyph` without `..` proves that `glyphs` and each
/// glyph's mask and offsets are the cache's only storage.
fn snapshot(cache: &SecretGlyphCache, px: f32) -> Snapshot {
    let SecretGlyphCache {
        font: _,
        px: cached_px,
        glyphs,
    } = cache;
    assert_eq!(cached_px.to_bits(), px.to_bits());
    assert_eq!(glyphs.len(), ALPHABET_LEN);
    glyphs
        .iter()
        .map(|Glyph { mask, left, top }| (mask.clone(), *left, *top))
        .collect()
}

fn reference_alphabet(font: &Font, px: f32) -> Snapshot {
    let mut plain = GlyphCache::new();
    let mut expected = Vec::with_capacity(ALPHABET_LEN);
    for byte in FIRST..=LAST {
        let id = font.glyph(char::from(byte));
        assert_ne!(id, GlyphId::NOTDEF, "byte {byte:#x} has no glyph");
        let drawn = plain.glyph(font, id, px);
        if byte == b' ' {
            assert!(drawn.mask.alpha.is_empty());
        } else {
            assert!(
                drawn.mask.alpha.iter().any(|&alpha| alpha > 0),
                "byte {byte:#x} has no ink at {px} px"
            );
        }
        expected.push((drawn.mask.clone(), drawn.left, drawn.top));
    }
    assert_eq!(expected.len(), ALPHABET_LEN);
    expected
}

/// `run_len` gives the length of the buffer a run allocates for `text`.
fn run_len(text: &[u8]) -> usize {
    text.len() * GLYPH + WIDTH
}

/// `draw_secret` draws `bytes` and gives the length of the buffer its run wiped on drop.
fn draw_secret(cache: &SecretGlyphCache, surface: &mut Surface, bytes: &[u8]) -> usize {
    let run = cache.layout(&Secret::from_bytes(bytes)).unwrap();
    run.draw(surface, PEN_X, BASELINE_Y, INK);
    run_len(bytes)
}

/// `exercise_secrets` draws every one- and two-byte secret and a few words. It gives the buffer
/// length of each run in the order the runs dropped.
fn exercise_secrets(cache: &SecretGlyphCache) -> Vec<usize> {
    let layout = PixelLayout {
        width: SURFACE_SIDE,
        height: SURFACE_SIDE,
        stride: SURFACE_STRIDE,
        format: PixelFormat::Rgba8888,
    };
    let mut pixels = vec![0; (SURFACE_STRIDE * SURFACE_SIDE) as usize];
    let mut surface = Surface::new(&mut pixels, layout).unwrap();
    let mut lengths = Vec::new();
    for a in FIRST..=LAST {
        lengths.push(draw_secret(cache, &mut surface, &[a]));
        for b in FIRST..=LAST {
            lengths.push(draw_secret(cache, &mut surface, &[a, b]));
        }
    }
    for word in [&b"abandon"[..], b"zoo", b"AV", b"Wave-7!~", b""] {
        lengths.push(draw_secret(cache, &mut surface, word));
    }
    lengths
}

/// `exercise_refusals` checks that layout refuses bad texts. It gives the buffer length of each
/// refused run. A text over the limit is refused before its run allocates, so it adds no length.
fn exercise_refusals(cache: &SecretGlyphCache) -> Vec<usize> {
    let mut lengths = Vec::new();
    for bad in [&b"ab\ncd"[..], b"ab\x7fcd", b"ab\x80cd", b"\xff"] {
        let refused = cache.layout(&Secret::from_bytes(bad)).map(|_| ());
        assert_eq!(refused, Err(SecretTextError::OutsideAlphabet));
        lengths.push(run_len(bad));
    }
    let over = [b'a'; MAX_SECRET_BYTES + 1];
    let refused = cache.layout(&Secret::from_bytes(&over)).map(|_| ());
    assert_eq!(refused, Err(SecretTextError::TooLong));
    lengths
}

#[test]
fn secret_cache_holds_only_the_fixed_alphabet_across_weights_and_sizes() {
    for bytes in [REGULAR, SEMIBOLD] {
        let font = Font::parse(bytes).unwrap();
        for px in SIZES {
            let expected = reference_alphabet(&font, px);
            crate::cache::take_draw_glyph_calls();
            let cache = SecretGlyphCache::new(&font, px).unwrap();
            assert_eq!(crate::cache::take_draw_glyph_calls(), ALPHABET_LEN);
            let before = snapshot(&cache, px);
            assert_eq!(before, expected, "alphabet mismatch at {px} px");
            let mut lengths = exercise_secrets(&cache);
            lengths.extend(exercise_refusals(&cache));
            assert_eq!(crate::cache::take_draw_glyph_calls(), 0, "drew at {px} px");
            let wiped: Vec<_> = watch::take().iter().map(left_zero).collect();
            let expected: Vec<_> = lengths.into_iter().map(Some).collect();
            assert!(
                wiped == expected,
                "a run went unwatched or kept a byte at {px} px"
            );
            assert_eq!(snapshot(&cache, px), before, "cache changed at {px} px");
            let second = SecretGlyphCache::new(&font, px).unwrap();
            assert_eq!(snapshot(&second, px), before, "second differed at {px} px");
        }
    }
}
