//! This module validates and submits numeric column widths for [`super::ColumnWidthDialog`].

use std::cell::{Cell, RefCell};
use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};
use std::rc::Rc;

use crate::access::Announcement;
use crate::widget::{EventCx, Widget};
use crate::widgets::{Button, TextField};

const PREEDIT_MSG: &str = "Finish composing the width before applying.";
const EMPTY_RANGE_MSG: &str = "No whole-point width fits the allowed column range.";

pub(super) type ConfirmFn = Box<dyn FnMut(&dyn Widget, f32, &mut EventCx)>;
pub(super) type CancelFn = Box<dyn FnMut(&dyn Widget, &mut EventCx)>;

pub(super) struct SharedState {
    pub(super) text: RefCell<String>,
    pub(super) error: RefCell<Option<String>>,
    pub(super) invalid: Cell<bool>,
    pub(super) error_fresh: Cell<bool>,
    pub(super) preedit: Cell<bool>,
    pub(super) range: Cell<Option<(u32, u32)>>,
    pub(super) on_confirm: RefCell<Option<ConfirmFn>>,
    pub(super) on_cancel: RefCell<Option<CancelFn>>,
}

impl SharedState {
    pub(super) fn new(initial: u32, range: Option<(u32, u32)>) -> Rc<SharedState> {
        Rc::new(SharedState {
            text: RefCell::new(initial.to_string()),
            error: RefCell::new(None),
            invalid: Cell::new(false),
            error_fresh: Cell::new(false),
            preedit: Cell::new(false),
            range: Cell::new(range),
            on_confirm: RefCell::new(None),
            on_cancel: RefCell::new(None),
        })
    }
}

pub(super) fn parse_width_in(raw: &str, range: Option<(u32, u32)>) -> Result<f32, String> {
    let Some((min_w, max_w)) = range else {
        return Err(EMPTY_RANGE_MSG.to_string());
    };
    let trimmed = raw.trim_matches(|c: char| c.is_ascii_whitespace());
    let msg = || format!("Enter a whole number from {min_w} to {max_w} points.");
    if trimmed.is_empty() || !trimmed.bytes().all(|b| b.is_ascii_digit()) {
        return Err(msg());
    }
    let parsed: u32 = trimmed.parse().map_err(|_| msg())?;
    (min_w..=max_w)
        .contains(&parsed)
        .then_some(parsed as f32)
        .ok_or_else(msg)
}

pub(super) fn build_controls(
    shared: &Rc<SharedState>,
    initial: &str,
) -> (TextField, Button, Button) {
    let (s1, s2, s3) = (shared.clone(), shared.clone(), shared.clone());
    let mut field = TextField::new()
        .with_name("Column width in points")
        .with_value(initial)
        .fill_width()
        .on_change(move |t| {
            *s1.text.borrow_mut() = t.to_string();
            s1.invalid.set(false);
            *s1.error.borrow_mut() = None;
        });
    field.set_clear_invalid_on_edit(true);
    let confirm = Button::new("Apply")
        .primary()
        .on_press(move |btn, cx| submit_width(&s2, btn, cx));
    let cancel = Button::new("Cancel").on_press(move |btn, cx| invoke_cancel(&s3, btn, cx));
    (field, confirm, cancel)
}

pub(super) fn submit_width(shared: &SharedState, caller: &dyn Widget, cx: &mut EventCx) {
    let parsed = if shared.preedit.get() {
        Err(PREEDIT_MSG.to_string())
    } else {
        let raw = shared.text.borrow().clone();
        parse_width_in(&raw, shared.range.get())
    };
    match parsed {
        Ok(width) => {
            shared.invalid.set(false);
            shared.error_fresh.set(false);
            *shared.error.borrow_mut() = None;
            invoke_confirm(shared, caller, width, cx);
        }
        Err(msg) => {
            shared.invalid.set(true);
            shared.error_fresh.set(true);
            *shared.error.borrow_mut() = Some(msg.clone());
            cx.announce(caller, Announcement::polite(msg));
        }
    }
    cx.request_layout(caller);
}

fn invoke_confirm(shared: &SharedState, caller: &dyn Widget, width: f32, cx: &mut EventCx) {
    let cb = shared.on_confirm.borrow_mut().take();
    if let Some(mut cb) = cb {
        let res = catch_unwind(AssertUnwindSafe(|| cb(caller, width, cx)));
        *shared.on_confirm.borrow_mut() = Some(cb);
        if let Err(payload) = res {
            resume_unwind(payload);
        }
    }
}

fn invoke_cancel(shared: &SharedState, caller: &dyn Widget, cx: &mut EventCx) {
    let cb = shared.on_cancel.borrow_mut().take();
    if let Some(mut cb) = cb {
        let res = catch_unwind(AssertUnwindSafe(|| cb(caller, cx)));
        *shared.on_cancel.borrow_mut() = Some(cb);
        if let Err(payload) = res {
            resume_unwind(payload);
        }
    }
    cx.request_layout(caller);
}
