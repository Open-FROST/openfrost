//! A frame the link couldn't deliver whole: the app can't find the frames after it, so the
//! session starts over and sends nothing until the app's magic bytes come again.

mod common;

use common::wire::{SignerEnd, Wire};
use frostsnap_coordinator::frostsnap_comms::{
    CoordinatorSendBody, DeviceSendBody, Downstream, ReceiveSerial,
};
use frostsnap_coordinator::frostsnap_core::message::{
    CoordinatorRestoration, CoordinatorToDeviceMessage,
};
use signer_core::identity;
use signer_core::session::{Session, StepOutcome};
use signer_core::transport::Transport;
use signer_core::ui::Answer;
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

/// The signer's end of the wire, which can be told to lose the second half of its next frame.
struct Lossy {
    inner: SignerEnd,
    lose_next: Arc<AtomicBool>,
}

impl Transport for Lossy {
    fn read(&mut self, buf: &mut [u8], timeout: Duration) -> io::Result<usize> {
        self.inner.read(buf, timeout)
    }

    fn write_all(&mut self, bytes: &[u8]) -> io::Result<()> {
        if !self.lose_next.swap(false, Ordering::SeqCst) {
            return self.inner.write_all(bytes);
        }
        self.inner.write_all(&bytes[..bytes.len() / 2])?;
        Err(io::Error::new(io::ErrorKind::TimedOut, "half a frame"))
    }
}

fn bodies(frames: Vec<ReceiveSerial<Downstream>>) -> Vec<DeviceSendBody> {
    let message = |frame: ReceiveSerial<Downstream>| -> Option<DeviceSendBody> {
        match frame {
            ReceiveSerial::Message(message) => Some(message.body.decode().unwrap()),
            _ => None,
        }
    };
    frames.into_iter().filter_map(message).collect()
}

#[test]
fn a_frame_cut_short_makes_the_session_start_over() {
    let wire = Wire::default();
    let parent = tempfile::tempdir().unwrap();
    let (_, flows, _ui) = common::new_signer(parent.path(), None);
    let lose_next = Arc::new(AtomicBool::new(false));
    let link = Lossy {
        inner: wire.signer_end(),
        lose_next: lose_next.clone(),
    };
    let mut session = Session::new(link, flows, identity::announcement());
    let id = session.device_id();
    let steps = |session: &mut Session<Lossy, _>| {
        for _ in 0..5 {
            session.step().unwrap();
        }
    };

    wire.app_sends_magic_bytes();
    steps(&mut session);
    wire.app_reads();
    lose_next.store(true, Ordering::SeqCst);
    wire.app_sends(id, CoordinatorSendBody::AnnounceAck);
    steps(&mut session);
    wire.app_drops_unread();

    wire.app_sends(id, CoordinatorSendBody::AnnounceAck);
    steps(&mut session);
    assert!(wire.app_reads().is_empty(), "nothing until magic bytes");

    wire.app_sends_magic_bytes();
    steps(&mut session);
    let frames = wire.app_reads();
    assert!(
        matches!(frames[0], ReceiveSerial::MagicBytes(_)),
        "{frames:?}"
    );
    let sent = bodies(frames);
    assert!(
        matches!(&sent[..], [DeviceSendBody::AnnounceSigner(_)]),
        "{sent:?}"
    );
}

/// The user confirms an erase in the same step a reply is lost: the signer is erased, but says
/// nothing more on a stream the app can no longer follow.
#[test]
fn an_erase_after_a_lost_frame_is_not_announced() {
    let wire = Wire::default();
    let parent = tempfile::tempdir().unwrap();
    let (path, flows, ui) = common::new_signer(parent.path(), None);
    let lose_next = Arc::new(AtomicBool::new(false));
    let link = Lossy {
        inner: wire.signer_end(),
        lose_next: lose_next.clone(),
    };
    let mut session = Session::new(link, flows, identity::announcement());
    let id = session.device_id();
    wire.app_sends_magic_bytes();
    session.step().unwrap();
    wire.app_sends(id, CoordinatorSendBody::AnnounceAck);
    session.step().unwrap();
    wire.app_reads();

    ui.otherwise(Some(Answer::Confirm));
    lose_next.store(true, Ordering::SeqCst);
    let held_shares = CoordinatorSendBody::Core(CoordinatorToDeviceMessage::Restoration(
        CoordinatorRestoration::RequestHeldShares,
    ));
    wire.app_sends(id, held_shares);
    wire.app_sends(id, CoordinatorSendBody::DataErase);
    assert_eq!(session.step().unwrap(), StepOutcome::Erase);
    let half_a_frame = wire.app_unread();

    session.erase().unwrap();
    assert!(!path.exists(), "erased");
    assert_eq!(
        wire.app_unread(),
        half_a_frame,
        "nothing after half a frame"
    );
}
