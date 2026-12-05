//! These tests audit the horizontal metrics assumptions made for the bundled faces.

mod common;

use common::review::*;
use ofw_font::{Font, GlyphId, REGULAR, SEMIBOLD};

fn glyph_offset(bytes: &[u8], id: u16) -> usize {
    let loca = table(bytes, b"loca");
    let offset = match u16_at(bytes, table(bytes, b"head") + 50) {
        0 => 2 * usize::from(u16_at(bytes, loca + 2 * usize::from(id))),
        _ => u32_at(bytes, loca + 4 * usize::from(id)),
    };
    table(bytes, b"glyf") + offset
}

fn bearing(bytes: &[u8], id: u16) -> i16 {
    let count = usize::from(u16_at(bytes, table(bytes, b"hhea") + 34));
    let id = usize::from(id);
    let offset = if id < count {
        4 * id + 2
    } else {
        4 * count + 2 * (id - count)
    };
    u16_at(bytes, table(bytes, b"hmtx") + offset) as i16
}

#[test]
fn plex_component_metrics_preserve_the_horizontal_pen() {
    for (bytes, expected) in [(REGULAR, (454, 3, 32)), (SEMIBOLD, (455, 3, 28))] {
        let font = Font::parse(bytes).unwrap();
        let (mut components, mut moved_y, mut different_bearings) = (0, 0, 0);
        for id in 0..font.glyph_count() {
            let start = glyph_offset(bytes, id);
            if start == glyph_offset(bytes, id + 1) || (u16_at(bytes, start) as i16) >= 0 {
                continue;
            }
            let mut at = start + 10;
            loop {
                let flags = u16_at(bytes, at);
                let child = u16_at(bytes, at + 2);
                assert_ne!(flags & 2, 0);
                let (x, y) = if flags & 1 != 0 {
                    (u16_at(bytes, at + 4) as i16, u16_at(bytes, at + 6) as i16)
                } else {
                    (
                        i16::from(bytes[at + 4] as i8),
                        i16::from(bytes[at + 5] as i8),
                    )
                };
                if flags & 0x0200 != 0 {
                    components += 1;
                    moved_y += usize::from(y != 0);
                    different_bearings += usize::from(bearing(bytes, id) != bearing(bytes, child));
                    assert_eq!(x, 0);
                    assert_eq!(flags & 0x00C8, 0);
                    assert_eq!(font.advance(GlyphId(id)), font.advance(GlyphId(child)));
                    for glyph in [id, child] {
                        let x_min = u16_at(bytes, glyph_offset(bytes, glyph) + 2) as i16;
                        assert_eq!(bearing(bytes, glyph), x_min);
                    }
                }
                at += 4 + if flags & 1 != 0 { 4 } else { 2 };
                at += if flags & 8 != 0 {
                    2
                } else if flags & 64 != 0 {
                    4
                } else if flags & 128 != 0 {
                    8
                } else {
                    0
                };
                if flags & 32 == 0 {
                    break;
                }
            }
        }
        assert_eq!((components, moved_y, different_bearings), expected);
    }
}
