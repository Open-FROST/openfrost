//! These tests audit the horizontal metrics and GPOS kerning of the bundled Inter faces with an
//! independent byte reader.

mod common;

use common::review::*;
use ofw_font::{REGULAR, SEMIBOLD};

const ARGS_ARE_WORDS: u16 = 0x0001;
const ARGS_ARE_XY_VALUES: u16 = 0x0002;
const ANY_SCALE: u16 = 0x00C8;
const MORE_COMPONENTS: u16 = 0x0020;
const USE_MY_METRICS: u16 = 0x0200;
const PAIR_ADJUSTMENT: u16 = 2;
const EXTENSION: u16 = 9;
const EXTENSION_FORMAT: u16 = 1;
const USE_MARK_FILTERING_SET: u16 = 0x0010;
const X_ADVANCE_ONLY: u16 = 0x0004;
const MAX_LOOKUP_INDICES: usize = 256;

fn has_table(bytes: &[u8], tag: &[u8; 4]) -> bool {
    let end = 12 + 16 * usize::from(u16_at(bytes, 4));
    (12..end).step_by(16).any(|at| &bytes[at..at + 4] == tag)
}

fn glyph_range(bytes: &[u8], id: u16) -> (usize, usize) {
    let loca = table(bytes, b"loca");
    let glyf = table(bytes, b"glyf");
    let index = usize::from(id);
    let (start, end) = match u16_at(bytes, table(bytes, b"head") + 50) {
        0 => (
            2 * usize::from(u16_at(bytes, loca + 2 * index)),
            2 * usize::from(u16_at(bytes, loca + 2 * index + 2)),
        ),
        format => {
            assert_eq!(format, 1);
            (
                u32_at(bytes, loca + 4 * index),
                u32_at(bytes, loca + 4 * index + 4),
            )
        }
    };
    (glyf + start, glyf + end)
}

fn metric(bytes: &[u8], id: u16) -> (u16, i16) {
    let long = usize::from(u16_at(bytes, table(bytes, b"hhea") + 34));
    let hmtx = table(bytes, b"hmtx");
    let index = usize::from(id);
    let advance = u16_at(bytes, hmtx + 4 * index.min(long - 1));
    let bearing_at = match index < long {
        true => 4 * index + 2,
        false => 4 * long + 2 * (index - long),
    };
    (advance, u16_at(bytes, hmtx + bearing_at) as i16)
}

fn component_offset(bytes: &[u8], at: usize, flags: u16) -> (i16, i16, usize) {
    if flags & ARGS_ARE_WORDS != 0 {
        (u16_at(bytes, at) as i16, u16_at(bytes, at + 2) as i16, 4)
    } else {
        (
            i16::from(bytes[at] as i8),
            i16::from(bytes[at + 1] as i8),
            2,
        )
    }
}

fn audit_composite(bytes: &[u8], id: u16, start: usize) -> (usize, usize, usize) {
    let (own_advance, own_bearing) = metric(bytes, id);
    let (mut components, mut moved_y, mut different_bearings) = (0, 0, 0);
    let mut at = start + 10;
    loop {
        let flags = u16_at(bytes, at);
        let child = u16_at(bytes, at + 2);
        assert_ne!(flags & ARGS_ARE_XY_VALUES, 0);
        assert_eq!(flags & ANY_SCALE, 0);
        let (x, y, step) = component_offset(bytes, at + 4, flags);
        if flags & USE_MY_METRICS != 0 {
            let (child_advance, child_bearing) = metric(bytes, child);
            components += 1;
            moved_y += usize::from(y != 0);
            different_bearings += usize::from(own_bearing != child_bearing);
            assert_eq!(x, 0);
            assert_eq!(own_advance, child_advance);
        }
        if flags & MORE_COMPONENTS == 0 {
            return (components, moved_y, different_bearings);
        }
        at += 4 + step;
    }
}

#[test]
fn inter_component_metrics_preserve_the_horizontal_pen() {
    let cases = [(REGULAR, (1475, 157, 142)), (SEMIBOLD, (1472, 156, 137))];
    for (bytes, expected) in cases {
        let glyph_count = u16_at(bytes, table(bytes, b"maxp") + 4);
        let mut totals = (0, 0, 0);
        for id in 0..glyph_count {
            let (start, end) = glyph_range(bytes, id);
            let x_min = if start == end {
                0
            } else {
                u16_at(bytes, start + 2) as i16
            };
            assert_eq!(metric(bytes, id).1, x_min);
            if start < end && (u16_at(bytes, start) as i16) < 0 {
                let (c, y, b) = audit_composite(bytes, id, start);
                totals = (totals.0 + c, totals.1 + y, totals.2 + b);
            }
        }
        assert_eq!(totals, expected);
    }
}

fn audit_kern_features(bytes: &[u8], features: usize) {
    let count = usize::from(u16_at(bytes, features));
    let mut kern_records = 0;
    let mut total_indices = 0;
    for record in 0..count {
        let at = features + 2 + 6 * record;
        if &bytes[at..at + 4] != b"kern" {
            continue;
        }
        kern_records += 1;
        let feature = features + usize::from(u16_at(bytes, at + 4));
        let len = usize::from(u16_at(bytes, feature + 2));
        total_indices += len;
        let mut indices: Vec<u16> = (0..len)
            .map(|i| u16_at(bytes, feature + 4 + 2 * i))
            .collect();
        indices.sort_unstable();
        indices.dedup();
        assert_eq!(indices, [1, 2, 3]);
    }
    assert_eq!(kern_records, 2);
    assert!(total_indices <= MAX_LOOKUP_INDICES);
}

fn audit_pair_lookup(bytes: &[u8], lookups: usize, index: u16) -> (bool, usize) {
    assert!(index < u16_at(bytes, lookups));
    let lookup = lookups + usize::from(u16_at(bytes, lookups + 2 + 2 * usize::from(index)));
    let kind = u16_at(bytes, lookup);
    assert!(matches!(kind, PAIR_ADJUSTMENT | EXTENSION));
    let flag = u16_at(bytes, lookup + 2);
    assert_eq!(
        flag & !USE_MARK_FILTERING_SET,
        0,
        "lookup {index} flag {flag:#06x}"
    );
    let count = usize::from(u16_at(bytes, lookup + 4));
    for i in 0..count {
        let subtable = lookup + usize::from(u16_at(bytes, lookup + 6 + 2 * i));
        let pair = if kind == EXTENSION {
            assert_eq!(u16_at(bytes, subtable), EXTENSION_FORMAT);
            assert_eq!(u16_at(bytes, subtable + 2), PAIR_ADJUSTMENT);
            subtable + u32_at(bytes, subtable + 4)
        } else {
            subtable
        };
        assert!(matches!(u16_at(bytes, pair), 1 | 2));
        assert_eq!(u16_at(bytes, pair + 4), X_ADVANCE_ONLY);
        assert_eq!(u16_at(bytes, pair + 6), 0);
    }
    (kind == EXTENSION, count)
}

#[test]
fn inter_gpos_kerning_fits_the_parser_limits() {
    for bytes in [REGULAR, SEMIBOLD] {
        assert!(!has_table(bytes, b"kern"));
        let gpos = table(bytes, b"GPOS");
        assert_eq!(u16_at(bytes, gpos), 1);
        let features = gpos + usize::from(u16_at(bytes, gpos + 6));
        let lookups = gpos + usize::from(u16_at(bytes, gpos + 8));
        audit_kern_features(bytes, features);
        let mut extensions = 0;
        let mut subtables = 0;
        for index in [1, 2, 3] {
            let (is_extension, count) = audit_pair_lookup(bytes, lookups, index);
            assert_eq!(is_extension, index == 1);
            extensions += usize::from(is_extension);
            subtables += count;
        }
        assert_eq!((extensions, subtables), (1, 5));
    }
}
