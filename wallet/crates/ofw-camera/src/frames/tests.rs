use super::*;
use crate::{require_access, Authorization, Error};

#[test]
fn opening_an_input_requires_an_existing_grant() {
    for state in [
        Authorization::Restricted,
        Authorization::Denied,
        Authorization::NotDetermined,
    ] {
        assert_eq!(require_access(state), Err(Error::Permission(state)));
    }
    assert_eq!(require_access(Authorization::Authorized), Ok(()));
}

#[test]
fn plane_limits_apply_before_reading_any_rows() {
    for (w, h, stride) in [
        (0, 1, 1),
        (1, 0, 1),
        (2, 2, 1),
        (1, 1, MAX_STRIDE + 1),
        (MAX_SIDE + 1, 1, MAX_STRIDE),
        (1, MAX_SIDE + 1, 1),
        (MAX_SIDE, MAX_SIDE, MAX_SIDE),
        (usize::MAX, 2, usize::MAX),
        (2, usize::MAX, 2),
        (1, 2, usize::MAX),
    ] {
        assert!(Layout::new(w, h, stride, usize::MAX).is_none());
    }
    assert!(Layout::new(1920, 1080, MAX_STRIDE, MAX_STRIDE * 1080).is_some());
    assert!(Layout::new(1080, 1920, 1080, MAX_PIXELS).is_some());
    assert!(Layout::new(2, 2, 4, 5).is_none());
    assert!(Layout::new(2, 2, 4, 6).is_some());
}

#[test]
fn copy_only_visible_bytes_and_consume_the_latest_once() {
    let frames = Frames::new().unwrap();
    assert!(frames.offer(&[7; 16], 4, 4, 4));
    assert!(frames.offer(&[1, 2, 99, 99, 3, 4], 2, 2, 4));
    assert!(!frames.offer(&[5; 5], 2, 2, 4));
    frames
        .read(|pixels, w, h| {
            assert_eq!((w, h), (2, 2));
            assert_eq!(pixels, [1, 2, 3, 4]);
            assert!(!frames.offer(&[7; 16], 4, 4, 4));
        })
        .unwrap();
    assert!(frames.read(|_, _, _| ()).is_none());
    let slot = frames.0.lock().unwrap();
    assert!(slot.pixels.as_bytes().iter().all(|&x| x == 0));
}

#[test]
fn unwinding_reader_wipes_the_slot_and_next_offer_reuses_it() {
    let frames = Frames::new().unwrap();
    assert!(frames.offer(&[9; 12], 4, 3, 4));
    let address = frames.0.lock().unwrap().pixels.as_bytes().as_ptr();
    let result = std::panic::catch_unwind(|| frames.read::<()>(|_, _, _| panic!("reader failed")));
    assert!(result.is_err());
    assert!(frames.read(|_, _, _| ()).is_none());
    let clear = try_slot(&frames.0).unwrap();
    assert!(clear.pixels.as_bytes().iter().all(|&byte| byte == 0));
    drop(clear);
    assert!(frames.offer(&[7; 4], 2, 2, 2));
    assert_eq!(frames.read(|bytes, _, _| bytes.as_ptr()), Some(address));
}

#[test]
fn unwind_halfway_through_a_write_leaves_no_partial_image() {
    let frames = Frames::new().unwrap();
    let layout = Layout::new(4, 3, 4, 12).unwrap();
    let result = std::panic::catch_unwind(|| {
        publish(&frames.0, layout, |offset, row| {
            assert_eq!(offset, 0);
            row.fill(9);
        })
    });
    assert!(result.is_err());
    assert!(frames.read(|_, _, _| ()).is_none());
    let clear = try_slot(&frames.0).unwrap();
    assert!(clear.pixels.as_bytes().iter().all(|&byte| byte == 0));
}

#[test]
fn drop_busy_frames_on_the_producer_thread_and_wipe_a_replaced_tail() {
    let frames = Frames::new().unwrap();
    assert!(frames.offer(&[9; 12], 4, 3, 4));
    assert!(frames.offer(&[1; 4], 2, 2, 2));
    let slot = frames.0.lock().unwrap();
    assert_eq!(&slot.pixels.as_bytes()[4..12], &[0; 8]);
    drop(slot);
    let producer = frames.clone();
    frames
        .read(|bytes, _, _| {
            let writer = std::thread::spawn(move || producer.offer(&[2; 4], 2, 2, 2));
            assert!(!writer.join().unwrap());
            assert_eq!(bytes, &[1; 4]);
        })
        .unwrap();
    assert!(frames.read(|_, _, _| ()).is_none());
}

#[test]
fn slot_allocation_failure_returns_an_error_before_publishing() {
    for capacity in [usize::MAX, MAX_PIXELS - 1] {
        assert!(matches!(
            Frames::with_capacity(capacity),
            Err(Error::Allocation)
        ));
    }
    let frames = Frames::new().expect("the full slot fits");
    let slot = frames.0.lock().unwrap();
    assert_eq!(slot.pixels.len(), MAX_PIXELS);
    assert!(slot.pixels.as_bytes().iter().all(|&byte| byte == 0));
    assert!(slot.pending.is_none());
}
