//! Update the mounted widget tree so a preference change retains focus and selection.
use ofw_ui::{Handled, TextSizeAction, Theme};

use crate::app::{active_handles, is_headless, with_state_mut};
use crate::menu::{CMD_ACTUAL_SIZE, CMD_BIGGER, CMD_SMALLER};

pub(crate) fn on_text_scale_changed(save: impl Fn(f32) + 'static) {
    with_state_mut(|s| s.save_text_scale = Some(std::rc::Rc::new(save)));
}

pub(crate) fn text_command(id: u32) -> bool {
    let action = match id {
        CMD_BIGGER => TextSizeAction::Bigger,
        CMD_SMALLER => TextSizeAction::Smaller,
        CMD_ACTUAL_SIZE => TextSizeAction::ActualSize,
        _ => return false,
    };
    update_theme(|theme| theme.with_text_size_action(action));
    true
}

pub(crate) fn update_theme(change: impl FnOnce(Theme) -> Theme) {
    let update = with_state_mut(|s| {
        let old = *s.app.theme();
        let theme = change(old);
        if !s.window_open || theme == old {
            return None;
        }
        let before = s.app.a11y_snapshot();
        s.app.set_theme(theme);
        s.preference_frame_pending = true;
        let step = s.finish_step(&before, Handled::Yes, Vec::new());
        let save = s
            .save_text_scale
            .clone()
            .filter(|_| old.text_scale != theme.text_scale);
        Some((step, save, theme.text_scale))
    })
    .flatten();
    let Some((step, save, scale)) = update else {
        return;
    };
    let _ = crate::app_host::finish_host_step(Some(step));
    if let Some((view, _)) = active_handles().filter(|_| !is_headless()) {
        // SAFETY: The open window still owns its live OFWView on the main thread.
        unsafe { crate::view::request_redraw(view) };
    }
    if let Some(save) = save {
        save(scale);
    }
}
