//! The signer's session runs on a thread of its own. The window never waits on the cable or the
//! disk, and the session never waits on the window, even while it is hidden.

use crate::prompts::{LaptopUi, Prompts};
use frostsnap_comms::signer_protocol::{SignerAnnouncement, SIGNER_PROTOCOL_V1};
use frostsnap_core::DeviceId;
use signer_core::flows::Flows;
use signer_core::identity;
use signer_core::session::{Session, StepOutcome};
use signer_core::signer::Signer;
use signer_core::transport::Transport;
use signer_core::ui::SignerUi;
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;

/// This is the model the laptop signer announces.
pub const MODEL: &str = "Laptop Signer";

/// The laptop signer's `AnnounceSigner`.
pub fn announcement() -> SignerAnnouncement {
    SignerAnnouncement {
        protocol: SIGNER_PROTOCOL_V1,
        maker: identity::MAKER.into(),
        model: MODEL.into(),
        software_version: env!("CARGO_PKG_VERSION").into(),
    }
}

/// What the home screen shows about the running signer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status {
    /// This is the name the signer has saved, if it has one.
    pub name: Option<String>,
    /// The app has acked the signer since the handshake last started.
    pub connected: bool,
}

/// How a session ended.
#[derive(Debug, PartialEq, Eq)]
pub enum Ended {
    /// The user locked the signer, or closed the window.
    Stopped,
    /// The user erased the signer from the app. Its link is closed, and the signer that takes
    /// its place opens the port again.
    Erased,
}

/// A session running on its own thread. Dropping it stops the session.
pub struct Engine {
    worker: Option<JoinHandle<io::Result<Ended>>>,
    stop: Arc<AtomicBool>,
    status: Arc<Mutex<Status>>,
    id: DeviceId,
}

impl Engine {
    /// Starts `signer` on `link`. Its prompts go to `prompts`, and `wake` is called whenever its
    /// status changes or its session ends.
    pub fn start<T: Transport + Send + 'static>(
        link: T,
        signer: Signer,
        prompts: Prompts,
        wake: impl Fn() + Send + 'static,
    ) -> Self {
        let flows = Flows::new(signer, LaptopUi::new(prompts));
        let session = Session::new(link, flows, announcement());
        let id = session.device_id();
        let stop = Arc::new(AtomicBool::new(false));
        let status = Arc::new(Mutex::new(Status::default()));
        let (stopping, publishing) = (stop.clone(), status.clone());
        let worker = std::thread::spawn(move || {
            let ended = run(session, &stopping, &publishing, &wake);
            wake();
            ended
        });
        Engine {
            worker: Some(worker),
            stop,
            status,
            id,
        }
    }

    /// This is the running signer's device id.
    pub fn device_id(&self) -> DeviceId {
        self.id
    }

    /// This is the signer's name and whether the app is connected, as of the session's last step.
    pub fn status(&self) -> Status {
        self.status
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Whether the session has ended by itself: the signer was erased, or the session failed.
    pub fn has_ended(&self) -> bool {
        self.worker.as_ref().is_none_or(JoinHandle::is_finished)
    }

    /// Stops the session, if it is still running, and says how it ended.
    pub fn stop(mut self) -> io::Result<Ended> {
        self.halt()
    }

    fn halt(&mut self) -> io::Result<Ended> {
        self.stop.store(true, Ordering::Relaxed);
        let Some(worker) = self.worker.take() else {
            return Ok(Ended::Stopped);
        };
        worker.join().unwrap_or_else(|_| {
            Err(io::Error::other(
                "the signer's session stopped unexpectedly",
            ))
        })
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        // Waits for the session to finish what it is writing, and for its link to close.
        let _ = self.halt();
    }
}

fn run<T: Transport, U: SignerUi>(
    mut session: Session<T, U>,
    stop: &AtomicBool,
    status: &Mutex<Status>,
    wake: &dyn Fn(),
) -> io::Result<Ended> {
    while !stop.load(Ordering::Relaxed) {
        if session.step()? == StepOutcome::Erase {
            session.erase()?;
            return Ok(Ended::Erased);
        }
        publish(&session, status, wake);
    }
    Ok(Ended::Stopped)
}

/// Tells the window when the signer's name or connection changes.
fn publish<T: Transport, U: SignerUi>(
    session: &Session<T, U>,
    status: &Mutex<Status>,
    wake: &dyn Fn(),
) {
    let now = Status {
        name: session.name().map(|name| name.to_string()),
        connected: session.connected(),
    };
    let mut shown = status.lock().unwrap_or_else(PoisonError::into_inner);
    if *shown == now {
        return;
    }
    *shown = now;
    drop(shown);
    wake();
}
