use super::*;

const WAIT: Duration = Duration::from_secs(2);

fn blocked_acceptance(failure: Error) -> Worker {
    let (failed, seen) = mpsc::sync_channel(0);
    let worker = Worker::spawn(move |control, _| {
        for _ in 0..QUEUE_SIZE {
            control.emit(Update::Unreachable)?;
        }
        let ok = format!(r#"["OK","{}",true,""]"#, "00".repeat(32));
        let accepted = Relay::parse(ok.as_bytes()).unwrap();
        control.queue(Update::Reply(accepted))?;
        control.deliver(Ok(()), || {
            // A failed automatic CLOSE must never be attempted again.
            failed.send(()).unwrap();
            Err(failure)
        })
    })
    .unwrap();
    seen.recv_timeout(WAIT).unwrap();
    worker
}

#[test]
fn a_blocked_acceptance_precedes_a_failed_automatic_close() {
    let mut worker = blocked_acceptance(Error::TimedOut);
    for _ in 0..QUEUE_SIZE {
        assert!(matches!(
            worker.recv_timeout(WAIT),
            Ok(Some(Update::Unreachable))
        ));
    }
    assert!(matches!(
        worker.recv_timeout(WAIT),
        Ok(Some(Update::Reply(Relay::Ok(id, true, _)))) if id == [0; 32]
    ));
    assert_eq!(worker.recv_timeout(WAIT).err(), Some(Error::TimedOut));
}

#[test]
fn stop_interrupts_a_blocked_acceptance_even_after_a_failed_close() {
    let worker = blocked_acceptance(Error::TimedOut);
    worker.stop().unwrap();
}

#[test]
fn shutdown_preserves_a_failed_mask_draw_behind_a_blocked_acceptance() {
    let worker = blocked_acceptance(Error::from(ofw_ws::WsError::Entropy));
    assert_eq!(worker.stop(), Err(Error::Entropy));
}

#[test]
fn a_held_ok_precedes_the_exact_publication_that_expired() {
    let (ready, start) = mpsc::sync_channel(0);
    let mut worker = Worker::spawn(move |control, _| {
        for _ in 0..QUEUE_SIZE {
            control.emit(Update::Reply(Relay::Notice("busy".into())))?;
        }
        let frame = format!(r#"["OK","{}",true,""]"#, "01".repeat(32));
        let ok = Relay::parse(frame.as_bytes()).unwrap();
        control.queue(Update::Reply(ok))?;
        control.deliver(Ok(()), || {
            control.queue(Update::Expired(Timeout::Publish([2; 32])))?;
            ready.send(()).unwrap();
            Err(Error::TimedOut)
        })
    })
    .unwrap();
    start.recv_timeout(WAIT).unwrap();
    for _ in 0..QUEUE_SIZE {
        assert!(matches!(
            worker.recv_timeout(WAIT),
            Ok(Some(Update::Reply(Relay::Notice(_))))
        ));
    }
    assert!(matches!(worker.recv_timeout(WAIT),
        Ok(Some(Update::Reply(Relay::Ok(id, true, _)))) if id == [1; 32]));
    assert!(matches!(worker.recv_timeout(WAIT),
        Ok(Some(Update::Expired(Timeout::Publish(id)))) if id == [2; 32]));
    assert_eq!(worker.recv_timeout(WAIT).err(), Some(Error::TimedOut));
}

#[test]
fn a_full_overflow_stops_the_producer_until_updates_drain() {
    const FULL: usize = QUEUE_SIZE + MAX_HELD;
    let (signal, progress) = mpsc::sync_channel(1);
    let mut worker = Worker::spawn(move |control, _| {
        let expired = |i: usize| Update::Expired(Timeout::Count(i.to_string()));
        for i in 0..FULL {
            control.queue(expired(i))?;
        }
        assert_eq!(control.held.borrow().len(), MAX_HELD);
        signal.send(()).unwrap();
        control.queue(expired(FULL))?;
        signal.send(()).unwrap();
        control.deliver(Ok(()), || Ok(QUEUE_POLL))
    })
    .unwrap();
    progress.recv_timeout(WAIT).unwrap();
    assert_eq!(
        progress.recv_timeout(QUEUE_POLL),
        Err(mpsc::RecvTimeoutError::Timeout)
    );
    for i in 0..=FULL {
        assert!(matches!(worker.recv_timeout(WAIT),
            Ok(Some(Update::Expired(Timeout::Count(id)))) if id == i.to_string()));
    }
    progress.recv_timeout(WAIT).unwrap();
    worker.stop().unwrap();
}
