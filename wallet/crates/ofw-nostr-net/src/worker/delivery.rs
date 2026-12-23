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
        control.deliver(Update::Reply(accepted), || {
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
