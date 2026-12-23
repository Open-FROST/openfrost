use super::*;

#[test]
fn a_late_link_drop_does_not_start_a_second_pause() {
    let result = pause_for_command(
        |wait| {
            // The last sender disappears as the receive budget runs out.
            std::thread::sleep(wait);
            Err(mpsc::RecvTimeoutError::Disconnected)
        },
        |left| assert!(left.is_zero(), "extra wait of {left:?}"),
    );
    assert!(result.is_none());
}
