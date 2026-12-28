use crate::{retry::Backoff, Error, Pool, RelayUrl, MAX_RELAYS};
use std::time::Duration;

#[test]
fn exponential_windows_cap_and_keep_jitter() {
    for (draw, expected) in [(0, [125, 250, 500, 15000]), (255, [250, 500, 1000, 30000])] {
        let mut backoff = Backoff::default();
        let mut fill = |bytes: &mut [u8]| {
            bytes.fill(draw);
            Ok(())
        };
        for ms in &expected[..3] {
            assert_eq!(backoff.next(&mut fill).unwrap(), Duration::from_millis(*ms));
        }
        for _ in 0..100 {
            backoff.next(&mut fill).unwrap();
        }
        assert_eq!(
            backoff.next(&mut fill).unwrap(),
            Duration::from_millis(expected[3])
        );
    }
}

#[test]
fn relay_limit_is_checked_before_starting_threads() {
    let ep = RelayUrl::parse("wss://localhost")
        .unwrap()
        .resolve("127.0.0.1".parse().unwrap())
        .unwrap();
    let result = Pool::start(
        vec![ep; MAX_RELAYS + 1],
        || Duration::ZERO,
        |_| panic!("no retries"),
    );
    assert!(matches!(result, Err(Error::TooManyRelays)));
}

#[cfg(not(target_os = "macos"))]
#[test]
fn unavailable_tls_is_terminal_without_jitter() {
    let ep = RelayUrl::parse("wss://localhost")
        .unwrap()
        .resolve("127.0.0.1".parse().unwrap())
        .unwrap();
    let mut pool = Pool::start(
        vec![ep],
        || Duration::ZERO,
        |_| panic!("unsupported platforms cannot retry"),
    )
    .unwrap();
    let outcome = pool.worker(0).unwrap().recv_timeout(crate::CONNECT_LIMIT);
    assert!(matches!(outcome, Err(Error::Unsupported)));
}
