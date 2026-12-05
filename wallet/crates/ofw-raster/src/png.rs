//! This module writes PNGs. It stores unfiltered RGBA rows in a zlib stream of stored deflate
//! blocks, so it needs no compressor, and it computes its own CRC-32 and Adler-32. Those are
//! checksums, not cryptography.

use crate::canvas::Canvas;

const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

/// IHDR's fields after the size specify 8 bits a sample, colour type 6 (RGBA), deflate, the
/// adaptive filters (each row says "none") and no interlace.
const IHDR_FORMAT: [u8; 5] = [8, 6, 0, 0, 0];

/// Each row starts with its filter type, and 0 means the row is stored unchanged.
const FILTER_NONE: u8 = 0;

/// This zlib header means deflate with a 32 KiB window and no preset dictionary. Its check bits
/// make the pair a multiple of 31.
const ZLIB_HEADER: [u8; 2] = [0x78, 0x01];

/// This is the most data one stored deflate block holds.
const STORED_BLOCK: usize = 65_535;

/// This is the largest chunk PNG allows.
const CHUNK_LIMIT: usize = 0x7FFF_FFFF;

/// This is the reflected form of the CRC-32 polynomial PNG and zlib share.
const CRC_POLYNOMIAL: u32 = 0xEDB8_8320;
const CRC_TABLE: [u32; 256] = crc_table();

/// Adler-32 sums modulo this prime.
const ADLER_MODULUS: u32 = 65_521;

/// Adler-32's sums fit in a `u32` for this many bytes before they need the modulus.
const ADLER_RUN: usize = 5_552;

/// `encode_png` writes the canvas as an RGBA PNG with straight alpha, 8 bits a sample.
///
/// # Panics
///
/// It panics when the canvas is empty or wider or higher than PNG allows (2³¹ − 1 pixels).
pub fn encode_png(canvas: &Canvas) -> Vec<u8> {
    let limit = CHUNK_LIMIT as u32;
    let (width, height) = (canvas.width, canvas.height);
    assert!(width > 0 && height > 0, "a PNG needs at least one pixel");
    assert!(
        width <= limit && height <= limit,
        "a PNG is at most 2^31 - 1 pixels a side"
    );
    let mut header = Vec::with_capacity(13);
    header.extend(width.to_be_bytes());
    header.extend(height.to_be_bytes());
    header.extend(IHDR_FORMAT);
    let zlib = zlib_stored(&rows(canvas));
    let mut png = SIGNATURE.to_vec();
    chunk(&mut png, b"IHDR", &header);
    for part in zlib.chunks(CHUNK_LIMIT) {
        chunk(&mut png, b"IDAT", part);
    }
    chunk(&mut png, b"IEND", &[]);
    png
}

/// `rows` gives the image data, each row a filter byte and then straight RGBA pixels.
fn rows(canvas: &Canvas) -> Vec<u8> {
    let width = canvas.width as usize;
    let mut data = Vec::with_capacity(canvas.pixels().len() * 4 + canvas.height as usize);
    for row in canvas.pixels().chunks(width) {
        data.push(FILTER_NONE);
        for &pixel in row {
            data.extend(unpremultiply(pixel));
        }
    }
    data
}

/// `unpremultiply` turns a packed premultiplied pixel into straight RGBA bytes, rounded.
fn unpremultiply(pixel: u32) -> [u8; 4] {
    let alpha = pixel >> 24;
    match alpha {
        0 => return [0; 4],
        255 => return [(pixel >> 16) as u8, (pixel >> 8) as u8, pixel as u8, 255],
        _ => {}
    }
    let channel = |shift: u32| {
        let premultiplied = (pixel >> shift) & 0xFF;
        ((premultiplied * 255 + alpha / 2) / alpha).min(255) as u8
    };
    [channel(16), channel(8), channel(0), alpha as u8]
}

/// `zlib_stored` wraps `data` in a zlib stream of one or more stored deflate blocks.
fn zlib_stored(data: &[u8]) -> Vec<u8> {
    let blocks = data.len() / STORED_BLOCK + 1;
    let mut out = Vec::with_capacity(data.len() + blocks * 5 + 6);
    out.extend(ZLIB_HEADER);
    let mut rest = data;
    loop {
        let (block, tail) = rest.split_at(rest.len().min(STORED_BLOCK));
        let last = tail.is_empty();
        let len = block.len() as u16;
        // BFINAL is bit 0, and BTYPE 00 marks a stored block, which starts on the next byte.
        out.push(u8::from(last));
        out.extend(len.to_le_bytes());
        out.extend((!len).to_le_bytes());
        out.extend_from_slice(block);
        if last {
            break;
        }
        rest = tail;
    }
    out.extend(adler32(data).to_be_bytes());
    out
}

/// `chunk` appends a chunk: its length, type, data and the CRC-32 of its type and data.
fn chunk(png: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    png.extend((data.len() as u32).to_be_bytes());
    png.extend(kind);
    png.extend_from_slice(data);
    let crc = crc32(crc32(!0, kind), data);
    png.extend((!crc).to_be_bytes());
}

/// `crc32` runs the CRC-32 register `crc` over `data`. A CRC starts at `!0` and ends inverted.
fn crc32(mut crc: u32, data: &[u8]) -> u32 {
    for &byte in data {
        crc = CRC_TABLE[((crc ^ u32::from(byte)) & 0xFF) as usize] ^ (crc >> 8);
    }
    crc
}

const fn crc_table() -> [u32; 256] {
    let mut table = [0; 256];
    let mut n = 0;
    while n < 256 {
        let mut c = n as u32;
        let mut bit = 0;
        while bit < 8 {
            c = if c & 1 == 1 {
                CRC_POLYNOMIAL ^ (c >> 1)
            } else {
                c >> 1
            };
            bit += 1;
        }
        table[n] = c;
        n += 1;
    }
    table
}

/// `adler32` gives zlib's Adler-32 checksum of `data`.
fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for run in data.chunks(ADLER_RUN) {
        for &byte in run {
            a += u32::from(byte);
            b += a;
        }
        (a, b) = (a % ADLER_MODULUS, b % ADLER_MODULUS);
    }
    (b << 16) | a
}

#[cfg(test)]
mod tests {
    use super::*;

    /// These check values come from the CRC catalogue and from zlib.
    #[test]
    fn the_checksums_match_known_values() {
        assert_eq!(!crc32(!0, b"123456789"), 0xCBF4_3926);
        assert_eq!(adler32(b"Wikipedia"), 0x11E6_0398);
        assert_eq!(adler32(&[]), 1);
        assert_eq!(adler32(&[0xFF; 100_000]), ADLER_LONG);
    }

    /// This is Python's `zlib.adler32` of 100,000 bytes of 0xFF, which takes the modulus
    /// several times.
    const ADLER_LONG: u32 = 0x149A_302C;

    #[test]
    fn an_empty_stream_still_holds_one_final_block() {
        assert_eq!(
            zlib_stored(&[]),
            [0x78, 0x01, 1, 0, 0, 0xFF, 0xFF, 0, 0, 0, 1]
        );
    }

    /// Data that fills its blocks exactly ends on a full final block and never adds an empty
    /// block.
    #[test]
    fn data_that_fills_whole_blocks_ends_on_a_full_block() {
        for blocks in [1, 2] {
            let data = vec![7; STORED_BLOCK * blocks];
            let stream = zlib_stored(&data);
            assert_eq!(stream.len(), 2 + blocks * (5 + STORED_BLOCK) + 4);
            for block in 0..blocks {
                let header = &stream[2 + block * (5 + STORED_BLOCK)..][..5];
                let last = u8::from(block + 1 == blocks);
                assert_eq!(header, [last, 0xFF, 0xFF, 0, 0]);
            }
        }
    }

    #[test]
    fn unpremultiply_rounds_and_keeps_transparent_black() {
        assert_eq!(unpremultiply(0x8080_8080), [255, 255, 255, 128]);
        assert_eq!(unpremultiply(0x8040_0000), [128, 0, 0, 128]);
        assert_eq!(unpremultiply(0x0000_0000), [0, 0, 0, 0]);
        assert_eq!(unpremultiply(0x10FF_FFFF), [255, 255, 255, 16]);
    }
}
