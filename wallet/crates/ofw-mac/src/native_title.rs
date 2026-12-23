//! AppKit draws the visible title and supplies the spoken label to VoiceOver.
use crate::objc::{ns_string, sel, Id, OwnedObj};
use crate::objc_msg::send_void_1_id;

pub(crate) struct NativeTitle {
    pub(crate) visible: OwnedObj,
    spoken: OwnedObj,
}

impl NativeTitle {
    pub(crate) fn new(raw: &str) -> Self {
        let (visible, label) = ofw_ui::presentation_label(raw);
        Self {
            visible: ns_string(&visible),
            spoken: ns_string(&ofw_ui::spoken_text(&label)),
        }
    }

    /// # Safety
    ///
    /// The receiver must be a live window, menu or menu item on the main thread.
    pub(crate) unsafe fn label(&self, receiver: Id) {
        // SAFETY: These AppKit objects copy the NSString accessibility properties.
        unsafe {
            send_void_1_id(
                receiver,
                sel(c"setAccessibilityLabel:"),
                self.spoken.as_ptr(),
            );
            send_void_1_id(
                receiver,
                sel(c"setAccessibilityTitle:"),
                self.spoken.as_ptr(),
            );
        }
    }
}
