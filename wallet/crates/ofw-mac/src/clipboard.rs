//! This module reads and writes plain UTF-8 text on macOS `NSPasteboard`.

use std::mem::transmute;

use crate::objc::{
    class, from_ns_string, ns_string, objc_msgSend, sel, send_id_0, AutoreleasePool, Bool, Id, Sel,
};
use crate::objc_msg::{send_id_1_id, send_isize_0};
use crate::secure_keys::PasteReadFailed;

#[link(name = "AppKit", kind = "framework")]
extern "C" {
    static NSPasteboardTypeString: Id;
}

/// `write_text` replaces the general macOS pasteboard contents with `text`.
pub fn write_text(text: &str) {
    let _pool = AutoreleasePool::new();
    // SAFETY: `NSPasteboard.generalPasteboard` returns the shared system pasteboard.
    let pb = unsafe { send_id_0(class(c"NSPasteboard"), sel(c"generalPasteboard")) };
    write_to_pasteboard(pb, text);
}

/// `read_text` reads the current plain string from the general macOS pasteboard, if present. It
/// fails when the pasteboard is missing or its string cannot be converted.
pub fn read_text() -> Result<Option<String>, PasteReadFailed> {
    let _pool = AutoreleasePool::new();
    // SAFETY: `NSPasteboard.generalPasteboard` returns the shared system pasteboard.
    let pb = unsafe { send_id_0(class(c"NSPasteboard"), sel(c"generalPasteboard")) };
    read_from_pasteboard(pb)
}

/// Invariant: `pb` is null or a live `NSPasteboard` instance.
fn write_to_pasteboard(pb: Id, text: &str) {
    if pb.is_null() {
        return;
    }
    let ns_text = ns_string(text);
    // SAFETY: `pb` is a live `NSPasteboard`, `ns_text` is a valid `NSString` and
    // `NSPasteboardTypeString` is an AppKit framework constant.
    unsafe {
        let _ = send_isize_0(pb, sel(c"clearContents"));
        let set_str: extern "C" fn(Id, Sel, Id, Id) -> Bool = transmute(objc_msgSend as *const ());
        let _ = set_str(
            pb,
            sel(c"setString:forType:"),
            ns_text.as_ptr(),
            NSPasteboardTypeString,
        );
    }
}

/// Invariant: `pb` is null or a live `NSPasteboard` instance.
fn read_from_pasteboard(pb: Id) -> Result<Option<String>, PasteReadFailed> {
    if pb.is_null() {
        return Err(PasteReadFailed);
    }
    // SAFETY: `pb` is a live `NSPasteboard` and `NSPasteboardTypeString` is an AppKit constant.
    let raw = unsafe { send_id_1_id(pb, sel(c"stringForType:"), NSPasteboardTypeString) };
    if raw.is_null() {
        return Ok(None);
    }
    // SAFETY: `raw` is the live `NSString` the pasteboard returned.
    unsafe { from_ns_string(raw) }
        .map(Some)
        .ok_or(PasteReadFailed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::objc::send_void_0;

    #[test]
    fn pasteboard_read_tells_no_text_from_text_it_cannot_read() {
        let _pool = AutoreleasePool::new();
        // SAFETY: `NSPasteboard` answers `pasteboardWithUniqueName` with a private pasteboard, so
        // the test leaves the user's pasteboard alone.
        let pb = unsafe { send_id_0(class(c"NSPasteboard"), sel(c"pasteboardWithUniqueName")) };
        assert!(!pb.is_null());
        assert_eq!(read_from_pasteboard(pb), Ok(None));
        write_to_pasteboard(pb, "x");
        assert_eq!(read_from_pasteboard(pb), Ok(Some("x".into())));
        // UTF-8 needs up to three bytes per UTF-16 unit, so six million units pass the copy cap.
        write_to_pasteboard(pb, &"a".repeat(6 * 1024 * 1024));
        assert_eq!(read_from_pasteboard(pb), Err(PasteReadFailed));
        // SAFETY: `pb` is the live private pasteboard made above, released once here.
        unsafe { send_void_0(pb, sel(c"releaseGlobally")) };
    }
}
