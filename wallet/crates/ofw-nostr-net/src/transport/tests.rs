use super::*;

// Five bytes of TLS record header, followed by three opaque bytes.
const RECORD: &[u8] = &[23, 3, 3, 0, 3, 1, 2, 3];

#[test]
fn partial_ciphertext_keeps_the_original_io_deadline() {
    for split in 1..RECORD.len() {
        let mut progress = ReadProgress::default();
        let idle = Instant::now();
        progress.begin_poll(idle);
        progress.ciphertext(&RECORD[..split]);
        assert_eq!(progress.idle_deadline(), None);
        assert_eq!(
            progress.finish_poll().unwrap_err().kind(),
            io::ErrorKind::TimedOut
        );
    }
}

#[test]
fn a_complete_message_or_control_can_end_at_the_deadline() {
    for split in 0..=RECORD.len() {
        let mut progress = ReadProgress::default();
        let expired = Instant::now();
        progress.begin_poll(expired);
        progress.ciphertext(&RECORD[..split]);
        progress.ciphertext(&[&RECORD[split..], RECORD].concat());
        assert_eq!(progress.idle_deadline(), None);
        progress.plaintext();
        assert!(!progress.finish_poll().unwrap());
        progress.begin_poll(expired);
        assert_eq!(progress.idle_deadline(), Some(expired));
        assert!(progress.finish_poll().unwrap());
    }
}

#[test]
fn stopped_workers_do_not_start_tcp() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    listener.set_nonblocking(true).unwrap();
    let stopped = Arc::new(AtomicBool::new(true));
    let result = Tcp::open(
        addr,
        Instant::now() + Duration::from_secs(1),
        Some(stopped),
        (),
    );
    assert_eq!(
        result.err().map(|e| e.kind()),
        Some(io::ErrorKind::ConnectionAborted)
    );
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        io::ErrorKind::WouldBlock
    );
}

#[test]
fn immediate_polls_consume_ready_input_and_finish_partial_records() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let end = Instant::now() + Duration::from_secs(2);
    let mut tcp = Tcp::open(listener.local_addr().unwrap(), end, None, ()).unwrap();
    let (mut server, _) = listener.accept().unwrap();
    tcp.progress.begin_poll(Instant::now());
    let mut header = [0; 1];
    let error = tcp.read(&mut header).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::WouldBlock);
    server.write_all(&RECORD[..1]).unwrap();
    tcp.socket
        .set_read_timeout(Some(remaining(end).unwrap()))
        .unwrap();
    assert_eq!(tcp.socket.peek(&mut header).unwrap(), 1);
    tcp.read_exact(&mut header).unwrap();
    server.write_all(&RECORD[1..]).unwrap();
    let mut rest = [0; RECORD.len() - 1];
    tcp.read_exact(&mut rest).unwrap();
    assert_eq!(&rest, &RECORD[1..]);
    // This test bypasses Wire. Model the plaintext it would return
    // after TLS finishes the record.
    assert_eq!(tcp.progress.idle_deadline(), None);
    tcp.progress.plaintext();
    tcp.progress.finish_poll().unwrap();
}

#[test]
fn an_implicit_tls_close_cannot_run_session_timers_after_the_deadline() {
    struct Timer;
    impl IoTimer for Timer {
        fn wait(&self) -> io::Result<Duration> {
            panic!("timer ran during teardown")
        }
    }

    let end = Instant::now();
    let result: io::Result<()> = attempt(end, None, false, &Timer, |_| panic!("late write"));
    assert_eq!(result.unwrap_err().kind(), io::ErrorKind::WouldBlock);
}

#[test]
fn a_partial_read_resumes_after_the_request_timer_fires() {
    const REQUEST: Duration = Duration::from_millis(10);
    const FRAME: Duration = Duration::from_secs(2);
    struct Timer(Cell<bool>);
    impl IoTimer for Timer {
        fn wait(&self) -> io::Result<Duration> {
            Ok(if self.0.replace(true) {
                Duration::MAX
            } else {
                REQUEST
            })
        }
    }

    let mut progress = ReadProgress::default();
    progress.begin_poll(Instant::now());
    progress.ciphertext(&RECORD[..1]);
    let timer = Timer(Cell::new(false));
    let mut first = true;
    let result = progress.read_until(Instant::now() + FRAME, None, &timer, Instant::now, |wait| {
        if first {
            first = false;
            assert!(wait <= REQUEST, "wait was {wait:?}");
            return Err(io::ErrorKind::TimedOut.into());
        }
        assert!(wait > REQUEST);
        Ok(1)
    });
    assert_eq!(result.unwrap(), 1);
}

#[test]
fn ciphertext_without_plaintext_cannot_restart_the_idle_wait() {
    // TLS can consume a whole authenticated record without returning a byte.
    for split in 0..=RECORD.len() {
        let mut progress = ReadProgress::default();
        progress.begin_poll(Instant::now());
        progress.ciphertext(&RECORD[..split]);
        progress.ciphertext(&RECORD[split..]);
        assert_eq!(progress.idle_deadline(), None);
        assert_eq!(
            progress.finish_poll().unwrap_err().kind(),
            io::ErrorKind::TimedOut
        );
    }
}

#[test]
fn a_sub_microsecond_timer_keeps_a_nonzero_socket_timeout() {
    struct NearlyDue;
    impl IoTimer for NearlyDue {
        fn wait(&self) -> io::Result<Duration> {
            Ok(Duration::from_nanos(1))
        }
    }
    let end = Instant::now() + Duration::from_secs(1);
    let wait = attempt(end, None, false, &NearlyDue, Ok).unwrap();
    assert_eq!(wait, Duration::from_micros(1));
}

#[test]
fn eof_during_a_partial_read_reports_the_earlier_count_expiry() {
    use crate::{pump::Timers, Error, Update, Worker};
    use ofw_nostr::session::Timeout;
    const WAIT: Duration = Duration::from_secs(2);
    let mut worker = Worker::spawn(|control, _| {
        let time = Cell::new(Duration::ZERO);
        let clock = || time.get();
        let timers = &Timers::new(&clock, &control);
        timers.pending_count(WAIT / 2);
        let mut progress = ReadProgress::default();
        progress.begin_poll(Instant::now());
        progress.ciphertext(&RECORD[..1]);
        let n = progress.read_until(Instant::now() + WAIT, None, &timers, Instant::now, |_| {
            time.set(WAIT);
            Ok(0)
        })?;
        assert_eq!(n, 0);
        timers.finish_step(Err(Error::Closed), |_, _| panic!("failed socket"))
    })
    .unwrap();
    assert!(matches!(worker.recv_timeout(WAIT),
        Ok(Some(Update::Expired(Timeout::Count(id)))) if id == "soon"));
    assert_eq!(worker.recv_timeout(WAIT).err(), Some(Error::Closed));
}

#[test]
fn a_terminal_socket_error_survives_a_failed_timer_check() {
    struct Timer(Cell<usize>);
    impl IoTimer for Timer {
        fn wait(&self) -> io::Result<Duration> {
            let checks = self.0.get();
            self.0.set(checks + 1);
            if checks == 0 {
                Ok(Duration::MAX)
            } else {
                Err(io::ErrorKind::TimedOut.into())
            }
        }
    }

    let timer = Timer(Cell::new(0));
    let end = Instant::now() + Duration::from_secs(2);
    let result: io::Result<()> = attempt(end, None, false, &timer, |_| {
        Err(io::ErrorKind::BrokenPipe.into())
    });
    assert_eq!(timer.0.get(), 2);
    assert_eq!(result.unwrap_err().kind(), io::ErrorKind::BrokenPipe);
}

#[test]
fn a_wake_during_the_timer_still_reads_ready_input() {
    const IDLE: Duration = Duration::from_millis(10);
    const FRAME: Duration = Duration::from_secs(2);
    struct CrossWake(Cell<Instant>, Instant);
    impl IoTimer for CrossWake {
        fn wait(&self) -> io::Result<Duration> {
            self.0.set(self.1);
            Ok(Duration::MAX)
        }
    }

    let progress = ReadProgress::default();
    let start = Instant::now();
    let timer = CrossWake(Cell::new(start), start + IDLE);
    progress.begin_poll(timer.1);
    let ready = progress.read_until(
        start + FRAME,
        None,
        &timer,
        || timer.0.get(),
        |wait| {
            assert!(
                wait.is_zero(),
                "ready input must be probed without blocking"
            );
            Ok(1)
        },
    );
    assert_eq!(ready.unwrap(), 1);
}

#[test]
fn a_short_first_byte_timeout_probes_once_before_returning_to_the_pump() {
    const IDLE: Duration = Duration::from_millis(25);
    const FRAME: Duration = Duration::from_secs(2);
    struct NearlyDue;
    impl IoTimer for NearlyDue {
        fn wait(&self) -> io::Result<Duration> {
            Ok(MIN_SOCKET_WAIT)
        }
    }

    for kind in [io::ErrorKind::WouldBlock, io::ErrorKind::TimedOut] {
        let progress = ReadProgress::default();
        let start = Instant::now();
        progress.begin_poll(start + IDLE);
        let mut waits = [MIN_SOCKET_WAIT, Duration::ZERO].into_iter();
        let result = progress.read_until(
            start + FRAME,
            None,
            &NearlyDue,
            || start,
            |wait| {
                assert_eq!(Some(wait), waits.next(), "retried a shortened idle wait");
                Err(kind.into())
            },
        );
        assert_eq!(result.unwrap_err().kind(), kind);
        assert_eq!(waits.next(), None);
        assert!(progress.finish_poll().unwrap());
    }
}
