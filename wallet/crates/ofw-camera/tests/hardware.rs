//! Requires a connected camera and an existing grant. Never prompt from tests.
#![cfg(target_os = "macos")]

use ofw_camera::{authorization, devices, Authorization, Capture, Frames};
use std::time::{Duration, Instant};

const WAIT: Duration = Duration::from_secs(10);
const POLL: Duration = Duration::from_millis(20);

#[test]
fn capture_a_frame_only_when_explicitly_enabled() {
    if std::env::var("OFW_CAMERA_TEST").as_deref() != Ok("1") {
        return;
    }
    assert_eq!(authorization().unwrap(), Authorization::Authorized);
    let cameras = devices().unwrap();
    let device = cameras.first().expect("connect a camera before opting in");
    let capture = Capture::start(&device.id).unwrap();
    let frames = capture.frames().clone();
    wait_for_frame(&frames);
    capture.stop();
    assert!(frames.read(|_, _, _| ()).is_none());
}

fn wait_for_frame(frames: &Frames) {
    let start = Instant::now();
    while start.elapsed() < WAIT {
        if let Some((len, w, h)) = frames.read(|bytes, w, h| (bytes.len(), w, h)) {
            assert!(w > 0 && h > 0);
            assert_eq!(len, w * h);
            return;
        }
        std::thread::sleep(POLL);
    }
    panic!("no valid frame arrived");
}
