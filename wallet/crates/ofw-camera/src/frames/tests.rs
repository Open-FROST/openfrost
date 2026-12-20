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
    let frames = Frames::new();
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
