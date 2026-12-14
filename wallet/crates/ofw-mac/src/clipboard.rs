//! This module reads and writes plain UTF-8 text on macOS `NSPasteboard`.

use std::mem::transmute;

use crate::objc::{
    class, from_ns_string, ns_string, objc_msgSend, sel, send_id_0, AutoreleasePool, Bool, Id, Sel,
};
use crate::objc_msg::{send_id_1_id, send_isize_0};
use crate::secure_keys::PasteReadFailed;
use crate::wipe::WipeString;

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
/// fails when the pasteboard is missing, when it advertises a string that never arrives, as on a
/// provider timeout, when its string cannot be converted, or when its owner changes mid-read.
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

/// `Pasteboard` is the part of `NSPasteboard` a read uses, so a test can change it mid-read.
trait Pasteboard {
    /// `change_count` returns the pasteboard's `changeCount`, which moves on every new owner.
    fn change_count(&self) -> isize;
    /// `advertises_text` reports whether the pasteboard lists a plain string type.
    fn advertises_text(&self) -> bool;
    /// `string` reads the plain string, `None` when none arrives, or fails on a string that
    /// cannot be converted.
    fn string(&self) -> Result<Option<String>, PasteReadFailed>;
}

/// `NsPasteboard` wraps a live `NSPasteboard` instance.
struct NsPasteboard(Id);

impl Pasteboard for NsPasteboard {
    fn change_count(&self) -> isize {
        // SAFETY: `self.0` is a live `NSPasteboard`, which answers `changeCount` with an
        // `NSInteger`.
        unsafe { send_isize_0(self.0, sel(c"changeCount")) }
    }

    fn advertises_text(&self) -> bool {
        // SAFETY: `self.0` is a live `NSPasteboard`, `NSArray` answers `arrayWithObject:` with an
        // autoreleased array, and `availableTypeFromArray:` returns nil or a type from that array.
        unsafe {
            let kinds = send_id_1_id(
                class(c"NSArray"),
                sel(c"arrayWithObject:"),
                NSPasteboardTypeString,
            );
            !send_id_1_id(self.0, sel(c"availableTypeFromArray:"), kinds).is_null()
        }
    }

    fn string(&self) -> Result<Option<String>, PasteReadFailed> {
        // SAFETY: `self.0` is a live `NSPasteboard` and `NSPasteboardTypeString` is an AppKit
        // constant.
        let raw = unsafe { send_id_1_id(self.0, sel(c"stringForType:"), NSPasteboardTypeString) };
        if raw.is_null() {
            return Ok(None);
        }
        // SAFETY: `raw` is the live `NSString` the pasteboard returned.
        unsafe { from_ns_string(raw) }
            .map(Some)
            .ok_or(PasteReadFailed)
    }
}

/// Invariant: `pb` is null or a live `NSPasteboard` instance.
fn read_from_pasteboard(pb: Id) -> Result<Option<String>, PasteReadFailed> {
    if pb.is_null() {
        return Err(PasteReadFailed);
    }
    read_consistent(&NsPasteboard(pb))
}

/// `read_consistent` reads the plain string from `pb`. A nil string means no text only when `pb`
/// listed no string type before the read, so a read that failed is not taken for an empty
/// pasteboard. A read during which `changeCount` moved fails, so both probes see one owner's
/// contents; the string stays wiped-on-drop until that check passes.
fn read_consistent(pb: &impl Pasteboard) -> Result<Option<String>, PasteReadFailed> {
    let before = pb.change_count();
    let advertised = pb.advertises_text();
    let text = pb.string()?.map(WipeString::new);
    if pb.change_count() != before {
        return Err(PasteReadFailed);
    }
    match text {
        Some(mut text) => Ok(Some(text.take())),
        None if advertised => Err(PasteReadFailed),
        None => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::objc::{send_void_0, NIL};
    use std::cell::Cell;

    /// `promise` declares `kind` on `pb` with no owner, so no data for it ever arrives, as when a
    /// providing app times out.
    fn promise(pb: Id, kind: Id) {
        // SAFETY: `pb` is a live pasteboard, `kind` is a type string, and `declareTypes:owner:`
        // takes an `NSArray` of types and a nil owner and returns an `NSInteger`, as cast.
        unsafe {
            let kinds = send_id_1_id(class(c"NSArray"), sel(c"arrayWithObject:"), kind);
            let declare: extern "C" fn(Id, Sel, Id, Id) -> isize =
                transmute(objc_msgSend as *const ());
            let _ = declare(pb, sel(c"declareTypes:owner:"), kinds, NIL);
        }
    }

    /// `ChangingPasteboard` is a pasteboard double whose owner changes while its string is read.
    /// It lists a string type, when `advertised` is set, only before that change, as when a
    /// provider fails and the pasteboard is then cleared.
    struct ChangingPasteboard {
        reads: Cell<isize>,
        advertised: bool,
        text: Option<&'static str>,
    }

    impl Pasteboard for ChangingPasteboard {
        fn change_count(&self) -> isize {
            self.reads.get()
        }

        fn advertises_text(&self) -> bool {
            self.advertised && self.reads.get() == 0
        }

        fn string(&self) -> Result<Option<String>, PasteReadFailed> {
            self.reads.set(self.reads.get() + 1);
            Ok(self.text.map(String::from))
        }
    }

    #[test]
    fn pasteboard_change_during_a_read_fails_it() {
        for (advertised, text) in [(true, None), (false, None), (true, Some("x"))] {
            let pb = ChangingPasteboard {
                reads: Cell::new(0),
                advertised,
                text,
            };
            let read = read_consistent(&pb);
            assert_eq!(read, Err(PasteReadFailed), "{advertised} {text:?}");
        }
    }

    /// All pasteboard cases share one test, since AppKit can raise when two test threads use
    /// pasteboards at once.
    #[test]
    fn pasteboard_read_tells_no_text_from_text_it_cannot_read() {
        let _pool = AutoreleasePool::new();
        // SAFETY: `NSPasteboard` answers `pasteboardWithUniqueName` with a private pasteboard, so
        // the test leaves the user's pasteboard alone.
        let pb = unsafe { send_id_0(class(c"NSPasteboard"), sel(c"pasteboardWithUniqueName")) };
        assert!(!pb.is_null());
        assert_eq!(read_from_pasteboard(pb), Ok(None));
        promise(pb, ns_string("public.png").as_ptr());
        assert_eq!(read_from_pasteboard(pb), Ok(None), "no text type, no text");
        write_to_pasteboard(pb, "x");
        assert_eq!(read_from_pasteboard(pb), Ok(Some("x".into())));
        // UTF-8 needs up to three bytes per UTF-16 unit, so six million units pass the copy cap.
        write_to_pasteboard(pb, &"a".repeat(6 * 1024 * 1024));
        assert_eq!(read_from_pasteboard(pb), Err(PasteReadFailed));
        // SAFETY: `NSPasteboardTypeString` is an AppKit framework constant.
        promise(pb, unsafe { NSPasteboardTypeString });
        assert_eq!(
            read_from_pasteboard(pb),
            Err(PasteReadFailed),
            "a lost string"
        );
        // SAFETY: `pb` is the live private pasteboard made above, released once here.
        unsafe { send_void_0(pb, sel(c"releaseGlobally")) };
    }
}
