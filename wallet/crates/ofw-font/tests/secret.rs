//! These tests lay out and draw secret text, check it pixel by pixel against the plain text path,
//! and check what the secret path refuses.

#![forbid(unsafe_code)]

use ofw_font::{
    layout_line, Font, GlyphCache, SecretGlyphCache, SecretTextError, MAX_SECRET_BYTES,
    MAX_SECRET_PX, REGULAR, SEMIBOLD,
};
use ofw_raster::{draw_mask, Canvas, Color, PixelFormat, PixelLayout, Rect, Surface};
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
fn plain(font: &Font, text: &str) -> Canvas {
    let mut canvas = Canvas::new(WIDTH, HEIGHT).unwrap();
    canvas.clear(PAPER);
    let mut cache = GlyphCache::new();
    for placed in layout_line(font, text, PX).glyphs {
        let glyph = cache.glyph(font, placed.id, PX);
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

/// `secret` draws `text` through the secret path on a surface with `layout` and [`PADDING`]
/// padding bytes. It returns the surface's bytes.
fn secret(cache: &SecretGlyphCache, text: &[u8], layout: PixelLayout) -> Vec<u8> {
    let mut bytes = vec![PADDING; (layout.stride * layout.height) as usize];
    let mut surface = Surface::new(&mut bytes, layout).unwrap();
    surface.clear(PAPER);
    let run = cache.layout(&Secret::from_bytes(text)).unwrap();
    run.draw(&mut surface, X, BASELINE, INK);
    bytes
}

/// `assert_matches` checks every pixel of `bytes` against `canvas`, and every padding byte
/// against [`PADDING`].
fn assert_matches(bytes: &[u8], layout: PixelLayout, canvas: &Canvas, text: &str) {
    let row = WIDTH as usize * 4;
    for (y, line) in (0..).zip(bytes.chunks(layout.stride as usize)) {
        for (x, pixel) in (0..).zip(line[..row].chunks(4)) {
            let actual = decode(layout.format, pixel);
            assert_eq!(
                actual,
                canvas.pixel(x, y),
                "{text:?} at ({x}, {y}) in {layout:?}"
            );
        }
        assert!(line[row..].iter().all(|&byte| byte == PADDING));
    }
}

fn layout(stride: usize, format: PixelFormat) -> PixelLayout {
    PixelLayout {
        width: WIDTH,
        height: HEIGHT,
        stride: stride as u32,
        format,
    }
}

#[test]
fn secret_text_on_a_surface_matches_plain_text_on_a_canvas() {
    let row = WIDTH as usize * 4;
    for bytes in [REGULAR, SEMIBOLD] {
        let font = Font::parse(bytes).unwrap();
        let expected = plain(&font, WORDS);
        let cache = SecretGlyphCache::new(&font, PX).unwrap();
        for format in [PixelFormat::Rgba8888, PixelFormat::Bgra8888] {
            for stride in [row, row + 1, row + 5] {
                let layout = layout(stride, format);
                let drawn = secret(&cache, WORDS.as_bytes(), layout);
                assert_matches(&drawn, layout, &expected, WORDS);
            }
        }
    }
}

/// Each byte of the alphabet draws alone, so a byte that picked another byte's glyph shows.
#[test]
fn every_byte_of_the_alphabet_draws_its_own_glyph() {
    let font = font();
    let cache = SecretGlyphCache::new(&font, PX).unwrap();
    let layout = layout(WIDTH as usize * 4, PixelFormat::Rgba8888);
    for byte in b' '..=b'~' {
        let text = char::from(byte).to_string();
        let bytes = secret(&cache, &[byte], layout);
        assert_matches(&bytes, layout, &plain(&font, &text), &text);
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
    let texts: [&[u8]; 8] = [
        "café".as_bytes(),
        "•".as_bytes(),
        b"ab\ncd",
        b"tab\there",
        b"\x1f",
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
    let layout = layout(WIDTH as usize * 4, PixelFormat::Rgba8888);
    let mut bytes = vec![0; (layout.stride * HEIGHT) as usize];
    let mut surface = Surface::new(&mut bytes, layout).unwrap();
    surface.push_clip(Rect::new(0.0, 0.0, 20.0, 40.0));
    let run = cache.layout(&Secret::from_bytes(b"mmmmmm")).unwrap();
    run.draw(&mut surface, X, BASELINE, INK);
    let inked = |x: usize| {
        bytes
            .chunks(layout.stride as usize)
            .any(|row| row[x * 4 + 3] != 0)
    };
    assert!((0..20).any(inked));
    assert!(!(20..WIDTH as usize).any(inked));
}

#[test]
fn a_position_that_isnt_a_number_draws_nothing() {
    let font = font();
    let cache = SecretGlyphCache::new(&font, PX).unwrap();
    // Descenders land on positive rows if a NaN baseline turns into zero.
    let run = cache.layout(&Secret::from_bytes(b"abandon gyp")).unwrap();
    let layout = layout(WIDTH as usize * 4, PixelFormat::Rgba8888);
    let positions = [
        (f32::NAN, BASELINE),
        (X, f32::NAN),
        (f32::INFINITY, BASELINE),
        (X, f32::INFINITY),
        (f32::NEG_INFINITY, BASELINE),
        (X, f32::NEG_INFINITY),
    ];
    for (x, baseline) in positions {
        let mut bytes = vec![0; (layout.stride * HEIGHT) as usize];
        run.draw(
            &mut Surface::new(&mut bytes, layout).unwrap(),
            x,
            baseline,
            INK,
        );
        assert!(bytes.iter().all(|&byte| byte == 0), "({x}, {baseline})");
    }
}

#[test]
fn huge_finite_positions_draw_nothing_without_panicking() {
    let font = font();
    let cache = SecretGlyphCache::new(&font, PX).unwrap();
    let run = cache.layout(&Secret::from_bytes(b"abandon gyp")).unwrap();
    let layout = layout(WIDTH as usize * 4, PixelFormat::Rgba8888);
    for (x, baseline) in [(-3e9_f32, -3e9_f32), (3e9_f32, 3e9_f32)] {
        let mut bytes = vec![0; (layout.stride * HEIGHT) as usize];
        run.draw(
            &mut Surface::new(&mut bytes, layout).unwrap(),
            x,
            baseline,
            INK,
        );
        assert!(bytes.iter().all(|&byte| byte == 0), "({x}, {baseline})");
    }
}

#[test]
fn an_empty_run_draws_nothing() {
    let font = font();
    let cache = SecretGlyphCache::new(&font, PX).unwrap();
    let run = cache.layout(&Secret::from_bytes(b"")).unwrap();
    assert_eq!(run.width(), 0.0);
    let layout = layout(WIDTH as usize * 4, PixelFormat::Rgba8888);
    let mut bytes = vec![0; (layout.stride * HEIGHT) as usize];
    run.draw(
        &mut Surface::new(&mut bytes, layout).unwrap(),
        X,
        BASELINE,
        INK,
    );
    assert!(bytes.iter().all(|&byte| byte == 0));
}

#[test]
fn secret_text_errors_explain_themselves_without_leaking_input() {
    let font = font();
    let bad_size = SecretGlyphCache::new(&font, 999.0).unwrap_err().to_string();
    assert_eq!(
        bad_size,
        "the size is outside the secret glyph cache's range"
    );
    assert!(!bad_size.contains("999"));

    let cache = SecretGlyphCache::new(&font, PX).unwrap();
    let long_input = Secret::from_bytes(&[b'z'; MAX_SECRET_BYTES + 1]);
    let too_long = cache.layout(&long_input).unwrap_err().to_string();
    assert_eq!(too_long, "the secret text is too long for one run");
    assert!(!too_long.contains("zzz"));
    assert!(!too_long.contains(&(MAX_SECRET_BYTES + 1).to_string()));

    let bad_input = Secret::from_bytes(b"abandon\x1fzoo");
    let outside = cache.layout(&bad_input).unwrap_err().to_string();
    assert_eq!(outside, "the secret text holds a byte outside its alphabet");
    assert!(!outside.contains("abandon"));
    assert!(!outside.contains("zoo"));
    assert!(!outside.contains('\x1f'));
}
