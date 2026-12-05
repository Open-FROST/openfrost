//! These tests lay out and draw secret text, check it pixel by pixel against the plain text path,
//! and check what the secret path refuses.

use ofw_font::{
    layout_line, Font, GlyphCache, SecretGlyphCache, SecretTextError, MAX_SECRET_BYTES,
    MAX_SECRET_PX, REGULAR,
};
use ofw_raster::{draw_mask, Canvas, Color, PixelFormat, PixelLayout, Surface};
use ofw_secret::Secret;

/// This is body text at 2x.
const PX: f32 = 26.0;
const WIDTH: u32 = 190;
const HEIGHT: u32 = 40;
/// Padding bytes start as this value, so a test sees any write past a row's pixels.
const PADDING: u8 = 0xA5;
const INK: Color = Color {
    r: 0x10,
    g: 0x2F,
    b: 0x3B,
    a: 230,
};
const PAPER: Color = Color::hex(0xF4E1C8);
/// The pen starts on a fractional pixel, so rounding shows.
const X: f32 = 3.4;
const BASELINE: f32 = 29.6;
const WORDS: &str = "abandon zoo 42 W/x~";

fn font() -> Font<'static> {
    Font::parse(REGULAR).expect("the Regular face parses")
}

/// `plain` draws `text` on a canvas through the plain path, one glyph per character, each glyph
/// on the whole pixel nearest its pen position.
fn plain(text: &str) -> Canvas {
    let font = font();
    let mut canvas = Canvas::new(WIDTH, HEIGHT).unwrap();
    canvas.clear(PAPER);
    let mut cache = GlyphCache::new();
    for placed in layout_line(&font, text, PX).glyphs {
        let glyph = cache.glyph(&font, placed.id, PX);
        let left = (X + placed.x).round() as i32 + glyph.left;
        let top = BASELINE.round() as i32 + glyph.top;
        draw_mask(&mut canvas, &glyph.mask, left, top, INK);
    }
    canvas
}

fn decode(format: PixelFormat, bytes: &[u8]) -> u32 {
    let [b0, b1, b2, b3] = [bytes[0], bytes[1], bytes[2], bytes[3]];
    match format {
        PixelFormat::Rgba8888 => u32::from_be_bytes([b3, b0, b1, b2]),
        PixelFormat::Bgra8888 => u32::from_be_bytes([b3, b2, b1, b0]),
    }
}

#[test]
fn secret_text_on_a_surface_matches_plain_text_on_a_canvas() {
    let expected = plain(WORDS);
    let font = font();
    let cache = SecretGlyphCache::new(&font, PX).unwrap();
    let words = Secret::from_bytes(WORDS.as_bytes());
    let row = WIDTH as usize * 4;
    for format in [PixelFormat::Rgba8888, PixelFormat::Bgra8888] {
        for stride in [row, row + 1, row + 5] {
            let layout = PixelLayout {
                width: WIDTH,
                height: HEIGHT,
                stride: stride as u32,
                format,
            };
            let mut bytes = vec![PADDING; stride * HEIGHT as usize];
            let mut surface = Surface::new(&mut bytes, layout).unwrap();
            surface.clear(PAPER);
            let run = cache.layout(&words).unwrap();
            run.draw(&mut surface, X, BASELINE, INK);
            for (y, line) in (0..).zip(bytes.chunks(stride)) {
                for (x, pixel) in (0..).zip(line[..row].chunks(4)) {
                    let actual = decode(format, pixel);
                    assert_eq!(actual, expected.pixel(x, y), "({x}, {y}) in {layout:?}");
                }
                assert!(line[row..].iter().all(|&byte| byte == PADDING));
            }
        }
    }
}

#[test]
fn a_secret_run_is_as_wide_as_the_plain_line() {
    let font = font();
    let cache = SecretGlyphCache::new(&font, PX).unwrap();
    for text in ["abandon", "zoo", "AV", "Wave-7!~", ""] {
        let run = cache.layout(&Secret::from_bytes(text.as_bytes())).unwrap();
        assert_eq!(run.width(), layout_line(&font, text, PX).width, "{text}");
    }
}

#[test]
fn every_printable_ascii_byte_lays_out() {
    let font = font();
    let cache = SecretGlyphCache::new(&font, PX).unwrap();
    let alphabet: Vec<u8> = (b' '..=b'~').collect();
    assert!(cache.layout(&Secret::from_bytes(&alphabet)).is_ok());
}

#[test]
fn a_byte_outside_the_alphabet_is_refused() {
    let font = font();
    let cache = SecretGlyphCache::new(&font, PX).unwrap();
    let texts: [&[u8]; 7] = [
        "café".as_bytes(),
        "•".as_bytes(),
        b"ab\ncd",
        b"tab\there",
        b"\x7f",
        b"\x00",
        b"\xff",
    ];
    for text in texts {
        let refused = cache.layout(&Secret::from_bytes(text)).map(|_| ());
        assert_eq!(refused, Err(SecretTextError::OutsideAlphabet), "{text:?}");
    }
}

#[test]
fn text_over_the_limit_is_refused() {
    let font = font();
    let cache = SecretGlyphCache::new(&font, PX).unwrap();
    let longest = Secret::from_bytes(&[b'a'; MAX_SECRET_BYTES]);
    assert!(cache.layout(&longest).is_ok());
    let over = Secret::from_bytes(&[b'a'; MAX_SECRET_BYTES + 1]);
    assert_eq!(
        cache.layout(&over).map(|_| ()),
        Err(SecretTextError::TooLong)
    );
}

#[test]
fn a_bad_size_is_refused() {
    let font = font();
    for px in [0.0, -PX, f32::NAN, f32::INFINITY, MAX_SECRET_PX.next_up()] {
        let refused = SecretGlyphCache::new(&font, px).map(|_| ());
        assert_eq!(refused, Err(SecretTextError::Size), "{px} px");
    }
    assert!(SecretGlyphCache::new(&font, MAX_SECRET_PX).is_ok());
}

#[test]
fn debug_never_shows_the_text() {
    let font = font();
    let cache = SecretGlyphCache::new(&font, PX).unwrap();
    let run = cache.layout(&Secret::from_bytes(b"abandon")).unwrap();
    assert_eq!(format!("{run:?}"), "SecretRun(..)");
    assert_eq!(format!("{run:#?}"), "SecretRun(..)");
    let shown = format!("{cache:?}");
    assert!(shown.starts_with("SecretGlyphCache"), "{shown}");
    assert!(!shown.contains("abandon"), "{shown}");
    let refused = cache.layout(&Secret::from_bytes(b"aband\non")).unwrap_err();
    assert_eq!(format!("{refused:?}"), "OutsideAlphabet");
}

#[test]
fn a_drawn_run_lands_inside_the_clip_only() {
    let font = font();
    let cache = SecretGlyphCache::new(&font, PX).unwrap();
    let mut canvas = Canvas::new(WIDTH, HEIGHT).unwrap();
    canvas.push_clip(ofw_raster::Rect::new(0.0, 0.0, 20.0, 40.0));
    let run = cache.layout(&Secret::from_bytes(b"mmmmmm")).unwrap();
    run.draw(&mut canvas, X, BASELINE, INK);
    let inked = |x: u32| (0..HEIGHT).any(|y| canvas.pixel(x, y) != 0);
    assert!((0..20).any(inked));
    assert!(!(20..WIDTH).any(inked));
}

#[test]
fn a_position_that_isnt_a_number_draws_nothing() {
    let font = font();
    let cache = SecretGlyphCache::new(&font, PX).unwrap();
    let run = cache.layout(&Secret::from_bytes(b"abandon")).unwrap();
    for (x, baseline) in [(f32::NAN, BASELINE), (X, f32::INFINITY)] {
        let mut canvas = Canvas::new(WIDTH, HEIGHT).unwrap();
        run.draw(&mut canvas, x, baseline, INK);
        assert!(canvas.pixels().iter().all(|&pixel| pixel == 0));
    }
}

/// The secret path must never reach the plain path's string helpers, which build `String`s that
/// nothing wipes.
#[test]
fn the_secret_path_never_names_a_string_helper() {
    let source = include_str!("../src/secret.rs");
    let code = source.split("#[cfg(test)]\nmod tests").next().unwrap();
    for name in [
        "ellipsize",
        "wrap(",
        "display_safe",
        "layout_line(",
        "String",
        "format!",
        "to_string",
        "to_owned",
        "to_vec",
        "Vec<",
    ] {
        assert!(!code.contains(name), "secret.rs names {name}");
    }
}
