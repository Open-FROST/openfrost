//! Unit tests for macOS Objective-C runtime wrappers and string round-trips.

use std::ffi::c_void;

use super::*;

#[test]
fn ns_string_round_trips_utf8_including_cjk_emoji_and_embedded_nul() {
    let _pool = AutoreleasePool::new();
    for sample in [
        "",
        "OpenFROST Wallet",
        "你好世界",
        "₿ 100 sats",
        "a\0b\0你好",
        "\0",
    ] {
        let ns = ns_string(sample);
        assert!(!ns.as_ptr().is_null());
        // SAFETY: `ns` holds a live `NSString` allocated above.
        let back = unsafe { from_ns_string(ns.as_ptr()) };
        assert_eq!(back.as_deref(), Some(sample));
    }
}

#[test]
fn from_ns_string_refuses_strings_past_the_copy_cap() {
    let _pool = AutoreleasePool::new();
    // UTF-8 needs up to three bytes per UTF-16 unit, so six million units pass the 16 MiB cap.
    let ns = ns_string(&"a".repeat(6 * 1024 * 1024));
    assert!(!ns.as_ptr().is_null());
    // SAFETY: `ns` holds a live `NSString` allocated above.
    assert!(unsafe { from_ns_string(ns.as_ptr()) }.is_none());
}

#[test]
fn from_ns_string_rejects_unpaired_utf16_surrogate_and_extract_text_arg_preserves_none() {
    let _pool = AutoreleasePool::new();
    let bad_unit: u16 = 0xD800;
    // SAFETY: `NSString` accepts `stringWithCharacters:length:` over a valid `u16` slice.
    let bad_ns = unsafe {
        let f: extern "C" fn(Id, Sel, *const u16, usize) -> Id =
            std::mem::transmute(objc_msgSend as *const ());
        f(
            class(c"NSString"),
            sel(c"stringWithCharacters:length:"),
            &bad_unit,
            1,
        )
    };
    assert!(!bad_ns.is_null());
    // SAFETY: `bad_ns` is a live `NSString` holding an unpaired surrogate code unit.
    let from_bad = unsafe { from_ns_string(bad_ns) };
    // SAFETY: `bad_ns` is a live `NSString` passed to `extract_text_arg`.
    let arg_bad = unsafe { crate::text_input_ns::extract_text_arg(bad_ns) };
    let empty = ns_string("");
    // SAFETY: `empty` is a live empty `NSString`.
    let arg_empty = unsafe { crate::text_input_ns::extract_text_arg(empty.as_ptr()) };
    assert_eq!(from_bad, None);
    assert_eq!(arg_bad, None);
    assert_eq!(arg_empty.as_deref(), Some(""));
}

#[test]
fn runtime_registers_class_pair_and_finds_text_input_protocol() {
    let _pool = AutoreleasePool::new();
    assert!(!class(c"NSObject").is_null());
    assert!(!protocol(c"NSTextInputClient").is_null());
    assert_eq!(catch_panic(7, || -> i32 { panic!("blocked") }), 7);
    assert_eq!(catch_panic(7, || 42), 42);

    extern "C" fn stub_imp(_self: Id, _cmd: Sel) -> Bool {
        catch_panic(NO, || YES)
    }
    // SAFETY: `NSObject` is a valid superclass and this class name is unique to the test.
    let pair =
        unsafe { objc_allocateClassPair(class(c"NSObject"), c"OFWRuntimeProbe".as_ptr(), 0) };
    assert!(!pair.is_null());
    // SAFETY: `pair` is un-registered and `stub_imp` returns `Bool`.
    let added = unsafe { add_method(pair, c"ofwProbe", stub_imp as *const c_void, ENC_BOOL_0) };
    assert!(added);
    // SAFETY: `pair` is un-registered and protocol pointer is non-null.
    unsafe {
        let _ = class_addProtocol(pair, protocol(c"NSTextInputClient"));
        objc_registerClassPair(pair);
    }
    assert_eq!(class(c"OFWRuntimeProbe"), pair);
}
