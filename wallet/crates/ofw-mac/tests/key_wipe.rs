//! Regression tests proving that an event batch frees no typed keystroke on any disposal path: a
//! dropped batch, a batch the secure typing filter refuses, and a delivered batch whose key is
//! handled and whose trailing text is suppressed all overwrite the character and modifiers of a
//! typing key before the batch's buffer is freed. Run them optimized too, with `--release`.

use std::alloc::{GlobalAlloc, Layout, System};
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};

use common::sink::Sink;
use ofw_mac::secure::{filter_direct_batch, SecureInputState};
use ofw_mac::text_input::{drive_batch, EventBatch};
use ofw_ui::{App, Column, Event, Key, Mods, NodeId, Theme};

mod common;

/// `SECRET_KEY` stands in for a typed password character. Its four little-endian bytes are what a
/// freed `Event::Key` would still hold.
const SECRET_KEY: char = '\u{10ABCD}';

/// `ARMED` makes `dealloc` search each freed block for `SECRET_KEY` while a run is active.
static ARMED: AtomicBool = AtomicBool::new(false);

/// `HITS` counts the freed blocks that held `SECRET_KEY` during the active run.
static HITS: AtomicUsize = AtomicUsize::new(0);

/// `RUNS` lets one run at a time arm the search, so every hit belongs to the run that saw it.
static RUNS: Mutex<()> = Mutex::new(());

extern "C" {
    /// `memmem` finds `little` in `big`, reading both as `unsigned char`.
    fn memmem(
        big: *const c_void,
        big_len: usize,
        little: *const c_void,
        little_len: usize,
    ) -> *mut c_void;
}

struct ScanOnFree;

// SAFETY: Every call forwards to `System` unchanged; `dealloc` reads a block only through C's
// `memmem` before it frees it.
unsafe impl GlobalAlloc for ScanOnFree {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: `layout` comes from the caller unchanged, as `GlobalAlloc::alloc` requires.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        if ARMED.load(Ordering::Acquire) {
            let key = u32::from(SECRET_KEY).to_le_bytes();
            // SAFETY: The block is live for `layout.size()` bytes until `System.dealloc` below. C
            // reads each byte as `unsigned char`, which gives an unspecified value, not undefined
            // behavior, for padding Rust left uninitialized, and Rust forms no reference to it.
            let found =
                unsafe { memmem(ptr.cast(), layout.size(), key.as_ptr().cast(), key.len()) };
            if !found.is_null() {
                HITS.fetch_add(1, Ordering::AcqRel);
            }
        }
        // SAFETY: `ptr` and `layout` come from a matching `alloc` call on `System`.
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static GLOBAL: ScanOnFree = ScanOnFree;

/// `frees_typed_key` reports whether any block freed while `run` runs held `SECRET_KEY`.
fn frees_typed_key(run: impl FnOnce()) -> bool {
    let _run = RUNS.lock().unwrap_or_else(PoisonError::into_inner);
    HITS.store(0, Ordering::Release);
    ARMED.store(true, Ordering::Release);
    run();
    ARMED.store(false, Ordering::Release);
    HITS.load(Ordering::Acquire) > 0
}

fn typed_key() -> Event {
    Event::Key {
        key: Key::Char(SECRET_KEY),
        mods: Mods {
            shift: true,
            ..Mods::NONE
        },
        down: true,
    }
}

#[test]
fn scanner_detects_an_unwiped_typed_key() {
    assert!(frees_typed_key(|| drop(vec![typed_key()])));
}

#[test]
fn dropped_batch_frees_no_typed_key() {
    let batch = EventBatch::secure(None, vec![typed_key()]);
    assert!(!frees_typed_key(|| drop(batch)));
}

#[test]
fn refused_secure_batch_frees_no_typed_key() {
    let mut secure = SecureInputState::new();
    secure.set_secure_focus(true);
    let batch = EventBatch::secure(None, vec![typed_key()]);
    assert!(!frees_typed_key(|| {
        assert!(filter_direct_batch(&secure, batch).is_none());
    }));
}

#[test]
fn delivered_batch_frees_no_typed_key() {
    let id = NodeId::next();
    let mut app = App::new(Box::new(Column::new().push(Sink(id))), Theme::light());
    assert!(app.set_focus(Some(id)).0);
    let text = Event::Text(SECRET_KEY.to_string());
    let batch = EventBatch::new(Some(id), vec![typed_key(), text]);
    assert!(!frees_typed_key(|| drive_batch(&mut app, batch)));
}
