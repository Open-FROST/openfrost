//! This module moves a cursor on a grid of choices with the joystick. It wraps at every edge, so
//! any choice is within a few moves.

use crate::input::Button;

/// `step` says where the cursor goes from `cursor` when `button` is pushed, on `len` cells laid
/// out `columns` wide.
pub fn step(cursor: usize, len: usize, columns: usize, button: Button) -> usize {
    if len == 0 {
        return 0;
    }
    let rows = len.div_ceil(columns);
    match button {
        Button::Left => (cursor + len - 1) % len,
        Button::Right => (cursor + 1) % len,
        Button::Up if cursor >= columns => cursor - columns,
        Button::Up => {
            let bottom = (rows - 1) * columns + cursor;
            if bottom < len {
                bottom
            } else {
                bottom.saturating_sub(columns)
            }
        }
        Button::Down if cursor + columns < len => cursor + columns,
        Button::Down => cursor % columns,
        _ => cursor,
    }
}
