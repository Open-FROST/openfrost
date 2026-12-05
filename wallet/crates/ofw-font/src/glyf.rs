//! This module reads glyph outlines from the loca and glyf tables, simple and composite, into an
//! [`Outline`] in font units.

use crate::bytes::Bytes;
use crate::outline::{Outline, Point, Transform};
use crate::parse::FontError;

const ON_CURVE: u8 = 0x01;
const X_SHORT: u8 = 0x02;
const Y_SHORT: u8 = 0x04;
const REPEAT: u8 = 0x08;
const X_SAME_OR_POSITIVE: u8 = 0x10;
const Y_SAME_OR_POSITIVE: u8 = 0x20;
const ARGS_ARE_WORDS: u16 = 0x0001;
const ARGS_ARE_OFFSETS: u16 = 0x0002;
const ONE_SCALE: u16 = 0x0008;
const MORE_COMPONENTS: u16 = 0x0020;
const TWO_SCALES: u16 = 0x0040;
const TWO_BY_TWO: u16 = 0x0080;
const SCALED_OFFSET: u16 = 0x0800;
/// Every glyph starts with its contour count and its bounding box, 10 bytes in all.
const HEADER: usize = 10;
/// An F2DOT14 number holds 14 fraction bits.
const F2DOT14_ONE: f32 = 16384.0;
/// Composites nest no deeper than this, which also stops a glyph that contains itself.
const MAX_DEPTH: u8 = 8;
/// These bound the work one outline takes, whatever the font says.
const MAX_POINTS: usize = 1 << 16;
const MAX_COMPONENTS: usize = 1 << 10;

/// `Glyphs` finds each glyph's data in glyf through the offsets in loca.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Glyphs<'a> {
    loca: Bytes<'a>,
    glyf: Bytes<'a>,
    long: bool,
    count: u16,
}

impl<'a> Glyphs<'a> {
    pub(crate) fn parse(
        loca: Bytes<'a>,
        glyf: Bytes<'a>,
        long: bool,
        count: u16,
    ) -> Result<Glyphs<'a>, FontError> {
        let width = if long { 4 } else { 2 };
        loca.slice(0, (usize::from(count) + 1) * width)
            .ok_or(FontError::Truncated)?;
        Ok(Glyphs {
            loca,
            glyf,
            long,
            count,
        })
    }

    /// `outline` decodes a glyph. A glyph that is broken, nests too deep or takes too much work
    /// gives an empty outline, so it draws nothing.
    pub(crate) fn outline(&self, id: u16) -> Outline {
        let mut outline = Outline::default();
        let mut budget = Budget {
            points: MAX_POINTS,
            components: MAX_COMPONENTS,
        };
        match self.append(id, Transform::IDENTITY, 0, &mut budget, &mut outline) {
            Some(()) => outline,
            None => Outline::default(),
        }
    }

    fn data(&self, id: u16) -> Option<Bytes<'a>> {
        if id >= self.count {
            return None;
        }
        let index = usize::from(id);
        let (start, end) = match self.long {
            true => (self.loca.u32(4 * index)?, self.loca.u32(4 * index + 4)?),
            false => (
                u32::from(self.loca.u16(2 * index)?) * 2,
                u32::from(self.loca.u16(2 * index + 2)?) * 2,
            ),
        };
        self.glyf
            .slice(start as usize, end.checked_sub(start)? as usize)
    }

    fn append(
        &self,
        id: u16,
        transform: Transform,
        depth: u8,
        budget: &mut Budget,
        outline: &mut Outline,
    ) -> Option<()> {
        let data = self.data(id)?;
        if data.len() == 0 {
            return Some(());
        }
        match usize::try_from(data.i16(0)?) {
            Ok(contours) => simple(data, contours, transform, budget, outline),
            Err(_) => self.composite(data, transform, depth, budget, outline),
        }
    }

    /// `composite` appends each component, moved and scaled into this glyph.
    fn composite(
        &self,
        data: Bytes,
        parent: Transform,
        depth: u8,
        budget: &mut Budget,
        outline: &mut Outline,
    ) -> Option<()> {
        if depth >= MAX_DEPTH {
            return None;
        }
        let mut at = HEADER;
        loop {
            budget.components = budget.components.checked_sub(1)?;
            let flags = data.u16(at)?;
            let child = data.u16(at + 2)?;
            let (local, next) = component(data, at + 4, flags)?;
            self.append(child, parent.after(local), depth + 1, budget, outline)?;
            if flags & MORE_COMPONENTS == 0 {
                return Some(());
            }
            at = next;
        }
    }
}

struct Budget {
    points: usize,
    components: usize,
}

/// `component` reads one component's offset and scale. It gives the component's transform and
/// where the next component starts. A component placed by matching points stays at the
/// origin, because this parser doesn't read point matching.
fn component(data: Bytes, mut at: usize, flags: u16) -> Option<(Transform, usize)> {
    let (dx, dy) = match flags & ARGS_ARE_WORDS != 0 {
        true => (f32::from(data.i16(at)?), f32::from(data.i16(at + 2)?)),
        false => (
            f32::from(data.u8(at)? as i8),
            f32::from(data.u8(at + 1)? as i8),
        ),
    };
    at += if flags & ARGS_ARE_WORDS != 0 { 4 } else { 2 };
    let (dx, dy) = match flags & ARGS_ARE_OFFSETS != 0 {
        true => (dx, dy),
        false => (0.0, 0.0),
    };
    let (a, b, c, d) = if flags & ONE_SCALE != 0 {
        let scale = f2dot14(data, &mut at)?;
        (scale, 0.0, 0.0, scale)
    } else if flags & TWO_SCALES != 0 {
        (f2dot14(data, &mut at)?, 0.0, 0.0, f2dot14(data, &mut at)?)
    } else if flags & TWO_BY_TWO != 0 {
        let a = f2dot14(data, &mut at)?;
        let b = f2dot14(data, &mut at)?;
        (a, b, f2dot14(data, &mut at)?, f2dot14(data, &mut at)?)
    } else {
        (1.0, 0.0, 0.0, 1.0)
    };
    let (e, f) = match flags & SCALED_OFFSET != 0 {
        true => (a * dx + c * dy, b * dx + d * dy),
        false => (dx, dy),
    };
    Some((Transform { a, b, c, d, e, f }, at))
}

fn f2dot14(data: Bytes, at: &mut usize) -> Option<f32> {
    let value = data.i16(*at)?;
    *at += 2;
    Some(f32::from(value) / F2DOT14_ONE)
}

/// `simple` appends a glyph's own contours. Its points are stored as flags, then x deltas,
/// then y deltas, and a flag can repeat or shorten a delta.
fn simple(
    data: Bytes,
    contours: usize,
    transform: Transform,
    budget: &mut Budget,
    outline: &mut Outline,
) -> Option<()> {
    let ends = contour_ends(data, contours)?;
    let points = ends.last().copied().unwrap_or(0);
    budget.points = budget.points.checked_sub(points)?;
    let instructions = usize::from(data.u16(HEADER + 2 * contours)?);
    let mut at = HEADER + 2 * contours + 2 + instructions;
    let flags = read_flags(data, &mut at, points)?;
    let xs = coordinates(data, &mut at, &flags, X_SHORT, X_SAME_OR_POSITIVE)?;
    let ys = coordinates(data, &mut at, &flags, Y_SHORT, Y_SAME_OR_POSITIVE)?;
    let base = outline.points.len();
    for ((&flag, x), y) in flags.iter().zip(xs).zip(ys) {
        let (x, y) = transform.apply(x as f32, y as f32);
        let on = flag & ON_CURVE != 0;
        outline.points.push(Point { x, y, on });
    }
    outline.ends.extend(ends.iter().map(|end| base + end));
    Some(())
}

/// `contour_ends` gives where each contour ends, one past its last point. The ends must rise.
fn contour_ends(data: Bytes, contours: usize) -> Option<Vec<usize>> {
    data.slice(HEADER, 2 * contours)?;
    let mut ends: Vec<usize> = Vec::with_capacity(contours);
    for index in 0..contours {
        let end = usize::from(data.u16(HEADER + 2 * index)?) + 1;
        if ends.last().is_some_and(|&last| end <= last) {
            return None;
        }
        ends.push(end);
    }
    Some(ends)
}

fn read_flags(data: Bytes, at: &mut usize, points: usize) -> Option<Vec<u8>> {
    let mut flags = Vec::with_capacity(points);
    while flags.len() < points {
        let flag = data.u8(*at)?;
        *at += 1;
        let mut copies = 1;
        if flag & REPEAT != 0 {
            copies += usize::from(data.u8(*at)?);
            *at += 1;
        }
        let copies = copies.min(points - flags.len());
        flags.extend(std::iter::repeat_n(flag, copies));
    }
    Some(flags)
}

/// `coordinates` reads one axis. A short delta is one byte, with its sign in a flag, and a flag
/// can also say the coordinate repeats the previous coordinate.
fn coordinates(
    data: Bytes,
    at: &mut usize,
    flags: &[u8],
    short: u8,
    same_or_positive: u8,
) -> Option<Vec<i32>> {
    let mut value: i32 = 0;
    let mut values = Vec::with_capacity(flags.len());
    for &flag in flags {
        let delta = if flag & short != 0 {
            let magnitude = i32::from(data.u8(*at)?);
            *at += 1;
            if flag & same_or_positive != 0 {
                magnitude
            } else {
                -magnitude
            }
        } else if flag & same_or_positive != 0 {
            0
        } else {
            *at += 2;
            i32::from(data.i16(*at - 2)?)
        };
        value = value.checked_add(delta)?;
        values.push(value);
    }
    Some(values)
}
