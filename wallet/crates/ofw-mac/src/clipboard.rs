//! This module reads and writes plain UTF-8 text on macOS `NSPasteboard`.

use std::mem::transmute;

use crate::objc::{
    class, from_ns_string, ns_string, objc_msgSend, sel, send_id_0, AutoreleasePool, Bool, Id, Sel,
};
use crate::objc_msg::{send_id_1_id, send_isize_0};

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

/// `read_text` reads the current plain string from the general macOS pasteboard, if present.
pub fn read_text() -> Option<String> {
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
fn read_from_pasteboard(pb: Id) -> Option<String> {
    if pb.is_null() {
        return None;
    }
    // SAFETY: `pb` is a live `NSPasteboard` and `NSPasteboardTypeString` is an AppKit constant.
    unsafe {
        let raw = send_id_1_id(pb, sel(c"stringForType:"), NSPasteboardTypeString);
        from_ns_string(raw)
    }
}
