//! This module brackets each `keyDown:`. A `keyDown:` that starts inside another one gets its own
//! pin, and the outer one ends aborted.

use ofw_ui::NodeId;

use crate::text_input::{ImeDriverHost, ImeState};

/// `OuterKeyDown` holds the origin of a `keyDown:` that a nested `keyDown:` interrupted. The
/// nested call keeps it on its own stack, so any depth of nesting needs no field in `ImeState`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct OuterKeyDown {
    origin: Option<NodeId>,
}

impl ImeState {
    /// `enter_key_down` starts a `keyDown:`. It ends every event batch in flight, takes the origin
    /// of any `keyDown:` already in progress and clears key-down tracking for the new one.
    pub(crate) fn enter_key_down(&mut self) -> Option<OuterKeyDown> {
        self.advance_epoch();
        let outer = self.in_key_down.then_some(OuterKeyDown {
            origin: self.key_down_origin,
        });
        self.reset_key_down();
        outer
    }

    /// `leave_key_down` ends a `keyDown:`. An interrupted outer `keyDown:` gets its origin back and
    /// turns aborted. When the `keyDown:` was the outermost one, key-down tracking resets.
    pub(crate) fn leave_key_down(&mut self, outer: Option<OuterKeyDown>) {
        self.reset_key_down();
        if let Some(outer) = outer {
            self.in_key_down = true;
            self.key_down_origin = outer.origin;
            self.abort_key_down();
        }
    }
}

/// `KeyDownBracket` ends a `keyDown:` when it drops. It drops on return and on unwind alike, so a
/// panic caught outside the bracket still hands an interrupted outer `keyDown:` its origin back.
struct KeyDownBracket<'a, H: ImeDriverHost> {
    host: &'a mut H,
    outer: Option<OuterKeyDown>,
}

impl<H: ImeDriverHost> Drop for KeyDownBracket<'_, H> {
    fn drop(&mut self) {
        let outer = self.outer;
        self.host.with_ime(|ime| ime.leave_key_down(outer));
    }
}

/// `drive_ime_key_down` runs one `keyDown:` through `run`. A `keyDown:` that starts while another
/// one runs pins its own focus. When it ends, on return or on unwind, the outer one keeps its
/// origin and turns aborted. The rest of the outer press then delivers nothing. Only the outermost
/// `keyDown:` resets tracking.
pub fn drive_ime_key_down<H: ImeDriverHost>(host: &mut H, run: impl FnOnce(&mut H)) {
    let outer = host.with_ime(ImeState::enter_key_down);
    let bracket = KeyDownBracket { host, outer };
    run(&mut *bracket.host);
}
