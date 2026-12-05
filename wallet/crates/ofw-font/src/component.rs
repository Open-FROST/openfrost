//! This module reads how each component of a composite glyph sits in the composite. A
//! component is moved by an offset or by matching two points, and can be scaled.

use crate::bytes::Bytes;
use crate::outline::{Outline, Transform};

const ARGS_ARE_WORDS: u16 = 0x0001;
const ARGS_ARE_OFFSETS: u16 = 0x0002;
const ONE_SCALE: u16 = 0x0008;
const TWO_SCALES: u16 = 0x0040;
const TWO_BY_TWO: u16 = 0x0080;
const SCALED_OFFSET: u16 = 0x0800;
const UNSCALED_OFFSET: u16 = 0x1000;
/// An F2DOT14 number holds 14 fraction bits.
const F2DOT14_ONE: f32 = 16384.0;

/// `Component` says how one component sits in its composite.
pub(crate) struct Component {
    pub(crate) transform: Transform,
    /// A component placed by points names a point of the composite so far and a point of its
    /// own, and moves so that the two points meet.
    pub(crate) anchor: Option<(usize, usize)>,
}

/// `component` reads one component's offset or anchor points, and its scale. It gives the
/// component and where the next component starts.
pub(crate) fn component(data: Bytes, mut at: usize, flags: u16) -> Option<(Component, usize)> {
    let words = flags & ARGS_ARE_WORDS != 0;
    let (first, second) = match words {
        true => (data.u16(at)?, data.u16(at + 2)?),
        false => (u16::from(data.u8(at)?), u16::from(data.u8(at + 1)?)),
    };
    at += if words { 4 } else { 2 };
    let (dx, dy, anchor) = match (flags & ARGS_ARE_OFFSETS != 0, words) {
        (true, true) => (f32::from(first as i16), f32::from(second as i16), None),
        (true, false) => (
            f32::from(first as u8 as i8),
            f32::from(second as u8 as i8),
            None,
        ),
        (false, _) => (0.0, 0.0, Some((usize::from(first), usize::from(second)))),
    };
    let (xx, yx, xy, yy) = matrix(data, &mut at, flags)?;
    // FreeType scales offsets by matrix row lengths without rotating or shearing them.
    // Conflicting offset flags use the unscaled default recommended by OpenType.
    let (e, f) = match flags & (SCALED_OFFSET | UNSCALED_OFFSET) == SCALED_OFFSET {
        true => (xx.hypot(xy) * dx, yx.hypot(yy) * dy),
        false => (dx, dy),
    };
    let transform = Transform {
        a: xx,
        b: yx,
        c: xy,
        d: yy,
        e,
        f,
    };
    Some((Component { transform, anchor }, at))
}

/// `matrix` reads a component's scale, as one scale, two scales or a 2×2 matrix.
fn matrix(data: Bytes, at: &mut usize, flags: u16) -> Option<(f32, f32, f32, f32)> {
    if flags & ONE_SCALE != 0 {
        let scale = f2dot14(data, at)?;
        Some((scale, 0.0, 0.0, scale))
    } else if flags & TWO_SCALES != 0 {
        Some((f2dot14(data, at)?, 0.0, 0.0, f2dot14(data, at)?))
    } else if flags & TWO_BY_TWO != 0 {
        let (a, b) = (f2dot14(data, at)?, f2dot14(data, at)?);
        Some((a, b, f2dot14(data, at)?, f2dot14(data, at)?))
    } else {
        Some((1.0, 0.0, 0.0, 1.0))
    }
}

/// `attach` moves the points from `start` on, so that point `own` lands on point `target`.
/// The target must come before the moved points. An anchor on a phantom point, past a glyph's
/// own points, isn't read, so it fails and the composite draws nothing.
pub(crate) fn attach(outline: &mut Outline, target: usize, own: usize, start: usize) -> Option<()> {
    if target >= start {
        return None;
    }
    let (goal, here) = (outline.points.get(target)?, outline.points.get(own)?);
    let (dx, dy) = (goal.x - here.x, goal.y - here.y);
    outline.shift(start, dx, dy);
    Some(())
}

fn f2dot14(data: Bytes, at: &mut usize) -> Option<f32> {
    let value = data.i16(*at)?;
    *at += 2;
    Some(f32::from(value) / F2DOT14_ONE)
}
