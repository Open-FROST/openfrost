//! These tests check the PNG writer against bytes and checksums built with Python's `zlib`, and
//! against the decoder in macOS's `sips`.

#![forbid(unsafe_code)]

use ofw_raster::{encode_png, fill_rect, Canvas, Color, Rect};

const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

/// This is `two_by_two()` as a PNG, built with Python's `struct` and `zlib`.
const TWO_BY_TWO: [u8; 86] = [
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x02, 0x08, 0x06, 0x00, 0x00, 0x00, 0x72, 0xB6, 0x0D,
    0x24, 0x00, 0x00, 0x00, 0x1D, 0x49, 0x44, 0x41, 0x54, 0x78, 0x01, 0x01, 0x12, 0x00, 0xED, 0xFF,
    0x00, 0x10, 0x2F, 0x3B, 0xFF, 0x8D, 0xD4, 0xDA, 0xFF, 0x00, 0x00, 0x00, 0x00, 0x00, 0xFF, 0xFF,
    0xFF, 0x80, 0x43, 0x5D, 0x08, 0x31, 0x27, 0x42, 0xEB, 0xF8, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45,
    0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
];

/// This is the CRC-32 of the IHDR chunk of any 2×2 RGBA image with 8 bits a sample.
const TWO_BY_TWO_IHDR_CRC: u32 = 0x72B6_0D24;

/// These are `gradient()`'s Adler-32 and its IDAT chunk's CRC-32, from Python's `zlib`.
const GRADIENT_ADLER: u32 = 0x9CD1_1ACC;
const GRADIENT_IDAT_CRC: u32 = 0xF6DE_13F8;

/// This is the most data one stored deflate block holds.
const STORED_BLOCK: usize = 65_535;

fn pixel(canvas: &mut Canvas, x: u32, y: u32, color: Color) {
    fill_rect(canvas, Rect::new(x as f32, y as f32, 1.0, 1.0), color);
}

/// `two_by_two` holds navy, glacier, a transparent pixel and white at half alpha.
fn two_by_two() -> Canvas {
    let mut canvas = Canvas::new(2, 2);
    pixel(&mut canvas, 0, 0, Color::hex(0x102F3B));
    pixel(&mut canvas, 1, 0, Color::hex(0x8DD4DA));
    let white = Color {
        r: 255,
        g: 255,
        b: 255,
        a: 128,
    };
    pixel(&mut canvas, 1, 1, white);
    canvas
}

/// `gradient` is 200×100 and opaque, so its rows hold more data than one stored block.
fn gradient() -> (Canvas, Vec<u8>) {
    let mut canvas = Canvas::new(200, 100);
    let mut rows = Vec::new();
    for y in 0..100u32 {
        rows.push(0);
        for x in 0..200u32 {
            let (r, g, b) = (x as u8, y as u8, (x + y) as u8);
            pixel(&mut canvas, x, y, Color { r, g, b, a: 255 });
            rows.extend([r, g, b, 255]);
        }
    }
    (canvas, rows)
}

fn be32(bytes: &[u8]) -> u32 {
    u32::from_be_bytes(bytes[..4].try_into().unwrap())
}

fn le16(bytes: &[u8]) -> usize {
    usize::from(u16::from_le_bytes([bytes[0], bytes[1]]))
}

/// `chunks` splits a PNG after its signature into (type, data, CRC) triples.
fn chunks(png: &[u8]) -> Vec<(String, &[u8], u32)> {
    let mut found = Vec::new();
    let mut rest = &png[SIGNATURE.len()..];
    while !rest.is_empty() {
        let len = be32(rest) as usize;
        let kind = String::from_utf8(rest[4..8].to_vec()).unwrap();
        found.push((kind, &rest[8..8 + len], be32(&rest[8 + len..])));
        rest = &rest[12 + len..];
    }
    found
}

#[test]
fn a_png_starts_with_the_signature() {
    let png = encode_png(&two_by_two());
    assert_eq!(png[..8], SIGNATURE);
}

#[test]
fn the_ihdr_crc_matches_the_known_value() {
    let png = encode_png(&two_by_two());
    let found = chunks(&png);
    let (kind, data, crc) = &found[0];
    assert_eq!(kind, "IHDR");
    assert_eq!(*data, [0, 0, 0, 2, 0, 0, 0, 2, 8, 6, 0, 0, 0]);
    assert_eq!(*crc, TWO_BY_TWO_IHDR_CRC);
}

#[test]
fn a_small_png_matches_bytes_built_with_python() {
    assert_eq!(encode_png(&two_by_two()), TWO_BY_TWO);
}

#[test]
fn translucent_source_over_round_trips_through_png() {
    let mut canvas = Canvas::new(1, 1);
    canvas.clear(Color {
        r: 255,
        g: 0,
        b: 0,
        a: 128,
    });
    pixel(
        &mut canvas,
        0,
        0,
        Color {
            r: 0,
            g: 0,
            b: 255,
            a: 128,
        },
    );
    assert_eq!(canvas.pixel(0, 0), 0xC040_0080);
    let png = encode_png(&canvas);
    let found = chunks(&png);
    let (_, stream, _) = found.iter().find(|(kind, _, _)| kind == "IDAT").unwrap();
    assert_eq!(&stream[..7], &[0x78, 0x01, 1, 5, 0, 0xFA, 0xFF]);
    assert_eq!(&stream[7..12], &[0, 85, 0, 170, 192]);
    let rgba = &stream[8..12];
    let mut decoded = Canvas::new(1, 1);
    decoded.clear(Color {
        r: rgba[0],
        g: rgba[1],
        b: rgba[2],
        a: rgba[3],
    });
    assert_eq!(decoded.pixels(), canvas.pixels());
}

#[test]
fn a_large_png_splits_its_rows_into_stored_blocks() {
    let (canvas, rows) = gradient();
    let png = encode_png(&canvas);
    let found = chunks(&png);
    let kinds: Vec<&str> = found.iter().map(|(kind, _, _)| kind.as_str()).collect();
    assert_eq!(kinds, ["IHDR", "IDAT", "IEND"]);
    let (_, zlib, crc) = found[1];
    assert_eq!(crc, GRADIENT_IDAT_CRC);
    assert_eq!(zlib[..2], [0x78, 0x01]);
    let mut stream = &zlib[2..];
    let mut inflated = Vec::new();
    for (header, len) in [(0, STORED_BLOCK), (1, rows.len() - STORED_BLOCK)] {
        assert_eq!(stream[0], header, "BFINAL is set on the last block only");
        assert_eq!(le16(&stream[1..]), len);
        assert_eq!(le16(&stream[3..]), !len & 0xFFFF);
        inflated.extend_from_slice(&stream[5..5 + len]);
        stream = &stream[5 + len..];
    }
    assert!(inflated == rows, "the stored blocks hold the rows");
    assert_eq!(stream, GRADIENT_ADLER.to_be_bytes());
}

#[test]
#[should_panic(expected = "at least one pixel")]
fn an_empty_canvas_has_no_png() {
    let _ = encode_png(&Canvas::new(0, 3));
}

/// This test needs macOS. It decodes the PNG with `sips` into a 32-bit BMP and compares the
/// pixels.
#[test]
#[ignore]
fn macos_decodes_the_same_pixels() {
    let dir = std::env::temp_dir().join(format!("ofw-raster-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let png = dir.join("two.png");
    let bmp = dir.join("two.bmp");
    std::fs::write(&png, encode_png(&two_by_two())).unwrap();
    let status = std::process::Command::new("sips")
        .args(["-s", "format", "bmp"])
        .arg(&png)
        .arg("--out")
        .arg(&bmp)
        .stdout(std::process::Stdio::null())
        .status()
        .unwrap();
    assert!(status.success());
    let bytes = std::fs::read(&bmp).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    let field = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
    assert_eq!(field(18), 2, "width");
    assert_eq!(field(22) as i32, -2, "a top-down image 2 pixels high");
    assert_eq!(bytes[28], 32, "bits per pixel");
    let masks = [field(54), field(58), field(62), field(66)];
    assert_eq!(masks, [0x00FF_0000, 0x0000_FF00, 0x0000_00FF, 0xFF00_0000]);
    let start = field(10) as usize;
    let bgra = &bytes[start..start + 16];
    let expected = [
        [0x3B, 0x2F, 0x10, 0xFF],
        [0xDA, 0xD4, 0x8D, 0xFF],
        [0, 0, 0, 0],
        [0xFF, 0xFF, 0xFF, 0x80],
    ];
    assert_eq!(bgra, expected.concat());
}
