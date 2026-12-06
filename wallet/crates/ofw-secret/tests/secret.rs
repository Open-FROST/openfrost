//! These tests exercise `ofw-secret` through its public API.

#![forbid(unsafe_code)]

use std::io::Write;

use ofw_secret::{wipe, CapacityError, Secret};

fn assert_send_sync<T: Send + Sync>() {}

#[test]
fn secret_is_send_and_sync() {
    assert_send_sync::<Secret>();
}

#[test]
fn debug_prints_redacted_placeholder_only() {
    let secret = Secret::from_bytes(b"my-rpc-password");
    assert_eq!(format!("{secret:?}"), "Secret(..)");
    assert_eq!(format!("{secret:#?}"), "Secret(..)");
}

#[test]
fn push_write_and_clear_work_through_public_api() {
    let mut secret = Secret::with_capacity(10);
    assert!(secret.is_empty());
    assert_eq!(secret.capacity(), 10);
    secret.push_bytes(b"Basic ").expect("prefix fits");
    secret.write_all(b"dGVz").expect("body fits");
    assert_eq!(secret.as_bytes(), b"Basic dGVz");
    assert_eq!(secret.push(b't'), Err(CapacityError));
    assert_eq!(
        CapacityError.to_string(),
        "could not allocate the secret buffer or fit more bytes"
    );
    secret.clear();
    assert!(secret.is_empty());
    assert_eq!(secret.as_bytes(), b"");
}

#[test]
fn wipe_reexport_zeroes_a_buffer() {
    let mut bytes = *b"sensitive";
    wipe(&mut bytes);
    assert_eq!(bytes, [0; 9]);
}

#[test]
fn from_bytes_keeps_bytes_with_exact_capacity() {
    const INPUT: &[u8] = b"rpc-cookie";
    let secret = Secret::from_bytes(INPUT);
    assert_eq!(secret.as_bytes(), INPUT);
    assert_eq!(secret.len(), INPUT.len());
    assert_eq!(secret.capacity(), INPUT.len());
    assert!(!secret.is_empty());

    let empty = Secret::from_bytes(b"");
    assert_eq!(empty.as_bytes(), b"");
    assert_eq!(empty.len(), 0);
    assert_eq!(empty.capacity(), 0);
    assert!(empty.is_empty());
}
