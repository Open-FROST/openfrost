use super::*;

// Five bytes of TLS record header, followed by three opaque bytes.
const RECORD: &[u8] = &[23, 3, 3, 0, 3, 1, 2, 3];

#[test]
fn partial_ciphertext_keeps_the_original_io_deadline() {
    for split in 1..RECORD.len() {
        let mut progress = ReadProgress::default();
        let idle = Instant::now();
        progress.idle.set(Some(idle));
        progress.ciphertext(&RECORD[..split]);
        assert_eq!(progress.idle_deadline(), None);
        assert_eq!(
            progress.finish_poll().unwrap_err().kind(),
            io::ErrorKind::TimedOut
        );
    }
}

#[test]
fn a_complete_message_control_or_empty_record_can_end_at_the_deadline() {
    for plaintext in [true, false] {
        for split in 0..=RECORD.len() {
            let mut progress = ReadProgress::default();
            let expired = Instant::now();
            progress.idle.set(Some(expired));
            progress.ciphertext(&RECORD[..split]);
            progress.ciphertext(&[&RECORD[split..], RECORD].concat());
            assert_eq!(progress.idle_deadline(), Some(expired));
            if plaintext {
                progress.plaintext();
                assert_eq!(progress.idle_deadline(), None);
            }
            progress.finish_poll().unwrap();
            assert_eq!(progress.idle_deadline(), None);
        }
    }
}

#[test]
fn stopped_workers_do_not_start_tcp() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    listener.set_nonblocking(true).unwrap();
    let stopped = Arc::new(AtomicBool::new(true));
    let result = Tcp::open(addr, Instant::now() + Duration::from_secs(1), Some(stopped));
    assert_eq!(
        result.err().map(|e| e.kind()),
        Some(io::ErrorKind::ConnectionAborted)
    );
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        io::ErrorKind::WouldBlock
    );
}
