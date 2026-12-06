//! This module reads glyph outlines from the loca and glyf tables, simple and composite, into an
//! [`Outline`] in font units.

use crate::bytes::Bytes;
use crate::component::{attach, component};
use crate::outline::{Outline, Point, Transform};
use crate::parse::FontError;

const ON_CURVE: u8 = 0x01;
const X_SHORT: u8 = 0x02;
const Y_SHORT: u8 = 0x04;
const REPEAT: u8 = 0x08;
const X_SAME_OR_POSITIVE: u8 = 0x10;
const Y_SAME_OR_POSITIVE: u8 = 0x20;
const MORE_COMPONENTS: u16 = 0x0020;
/// Every glyph starts with its contour count and its bounding box, 10 bytes in all.
const HEADER: usize = 10;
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
        let base = outline.points.len();
        let mut at = HEADER;
        loop {
            budget.components = budget.components.checked_sub(1)?;
            let flags = data.u16(at)?;
            let child = data.u16(at + 2)?;
            let (component, next) = component(data, at + 4, flags)?;
            let start = outline.points.len();
            let transform = parent.after(component.transform);
            self.append(child, transform, depth + 1, budget, outline)?;
            if let Some((target, own)) = component.anchor {
                attach(outline, base + target, start + own, start)?;
            }
            if flags & MORE_COMPONENTS == 0 {
                return Some(());
            }
            at = next;
        }
    }

    /// `x_min` gives the left edge a glyph's header records, in font units.
    pub(crate) fn x_min(&self, id: u16) -> Option<i16> {
        self.data(id)?.i16(2)
    }

    /// `x_bounds` gives the horizontal bounds that a non-empty glyph's header records, in font
    /// units.
    pub(crate) fn x_bounds(&self, id: u16) -> Option<(i16, i16)> {
        let data = self.data(id)?;
        let contours = data.i16(0)?;
        let (x_min, y_min) = (data.i16(2)?, data.i16(4)?);
        let (x_max, y_max) = (data.i16(6)?, data.i16(8)?);
        match contours != 0 && x_min < x_max && y_min < y_max {
            true => Some((x_min, x_max)),
            false => None,
        }
    }
}

struct Budget {
    points: usize,
    components: usize,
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
    // A glyph with no contours may stop after its header.
    if contours == 0 {
        return Some(());
    }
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
        if copies > points - flags.len() {
            return None;
        }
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
