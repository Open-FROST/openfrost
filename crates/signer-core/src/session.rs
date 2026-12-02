//! The session is the signer's link to the app, as the Signer Protocol sets it out
//! (`docs/signer-protocol.md` in frostsnap). It handles the framing, the handshake with its
//! magic-bytes rules, and the message loop. It is the upstream half of Frostsnap firmware's main
//! loop, without the hardware.

mod framing;

use crate::flows::{Action, Flows};
use crate::transport::Transport;
use crate::ui::SignerUi;
use framing::{Input, Next};
use frostsnap_comms::signer_protocol::SignerAnnouncement;
use frostsnap_comms::{
    CoordinatorSendBody, CoordinatorSendMessage, DeviceName, DeviceSendBody, MagicBytes,
    ReceiveSerial, Upstream, WireCoordinatorSendBody,
};
use frostsnap_core::DeviceId;
use std::collections::VecDeque;
use std::io;
use std::time::{Duration, Instant};

/// This is how long one step waits for bytes from the app.
const POLL_INTERVAL: Duration = Duration::from_millis(10);
/// This is how long the signer waits for `AnnounceAck` before it tells its user to update the
/// app.
pub const ACK_TIMEOUT: Duration = Duration::from_secs(5);
/// This is how many magic bytes the signer tolerates between its reply and the ack. They are the
/// app's own, crossing the reply in flight. Past this many, the app didn't see the reply. Frostsnap
/// firmware uses the same threshold.
const MAGIC_BYTES_RESET_THRESHOLD: u32 = 9;
const READ_CHUNK: usize = 4096;

enum Link {
    /// The session is scanning the stream for the app's magic bytes.
    Waiting {
        progress: usize,
    },
    /// The signer has replied and announced, and nothing else goes out until the ack.
    Announced {
        since: Instant,
        magic_bytes: u32,
        told_too_old: bool,
    },
    Acked,
}

/// A `StepOutcome` is what a step asks of the session's owner.
#[derive(Debug, PartialEq, Eq)]
pub enum StepOutcome {
    /// The session keeps running. The owner calls [`Session::step`] again.
    Continue,
    /// The user confirmed an erase, and the owner then calls [`Session::erase`].
    Erase,
}

/// A `Session` runs the Signer Protocol for one signer over a [`Transport`], from the handshake
/// until the user erases the signer.
pub struct Session<T, U> {
    transport: T,
    flows: Flows<U>,
    announcement: SignerAnnouncement,
    id: DeviceId,
    link: Link,
    input: Input,
    /// This is what the signer has to say, held until the app's `AnnounceAck` arrives.
    outbox: VecDeque<DeviceSendBody>,
}

impl<T: Transport, U: SignerUi> Session<T, U> {
    /// `new` starts a session that waits for the app's magic bytes, then announces the signer
    /// with `announcement`.
    pub fn new(transport: T, flows: Flows<U>, announcement: SignerAnnouncement) -> Self {
        Session {
            transport,
            id: flows.device_id(),
            flows,
            announcement,
            link: Link::Waiting { progress: 0 },
            input: Input::default(),
            outbox: VecDeque::new(),
        }
    }

    /// This is the signer's device id, the public key of its device keypair.
    pub fn device_id(&self) -> DeviceId {
        self.id
    }

    /// `ui` returns the signer's screen and input, for a front-end that runs its own loop of
    /// [`Session::step`] and checks them between steps.
    pub fn ui(&mut self) -> &mut U {
        self.flows.ui()
    }

    /// `connected` says whether the app has acked this signer since the handshake last started,
    /// which means the signer is talking to the app. A link that goes quiet stays connected until
    /// the app restarts the handshake.
    pub fn connected(&self) -> bool {
        matches!(self.link, Link::Acked)
    }

    /// `name` returns the name the signer has saved, if it has saved a name.
    pub fn name(&self) -> Option<DeviceName> {
        match self.flows.greeting() {
            DeviceSendBody::SetName { name } => Some(name),
            _ => None,
        }
    }

    /// `run` runs the session until the user erases the signer, or the transport or storage
    /// fails. After an erase it hands back the transport, for a new signer to start on the same
    /// link.
    pub fn run(mut self) -> io::Result<T> {
        while self.step()? == StepOutcome::Continue {}
        self.erase()
    }

    /// `step` reads what the app sent, acts on it and on the user's answers, and sends what's
    /// due.
    pub fn step(&mut self) -> io::Result<StepOutcome> {
        let mut buf = [0u8; READ_CHUNK];
        let n = self.transport.read(&mut buf, POLL_INTERVAL)?;
        self.input.push(&buf[..n]);
        let mut erase = self.process_input()?;
        self.check_ack_timeout();
        let answered = self.flows.poll()?;
        erase |= self.queue(answered);
        while matches!(self.link, Link::Acked) {
            let Some(body) = self.outbox.pop_front() else {
                break;
            };
            self.send(body)?;
        }
        Ok(match erase {
            true => StepOutcome::Erase,
            false => StepOutcome::Continue,
        })
    }

    /// `erase` erases the signer, tells the app, and sends the reset signal, which Frostsnap
    /// firmware also sends before it restarts. The signer must start again with a new state directory.
    pub fn erase(self) -> io::Result<T> {
        let Session {
            mut transport,
            flows,
            id,
            link,
            ..
        } = self;
        let confirmed = flows.erase()?;
        // The signer is erased either way. An app that can't hear it, or that lost a frame and
        // can't follow the stream any more, finds out when it restarts the handshake.
        let following = matches!(link, Link::Acked);
        if following && delivered(framing::send(&mut transport, id, confirmed))? {
            delivered(framing::write_frame(&mut transport, ReceiveSerial::Reset))?;
        }
        Ok(transport)
    }

    fn process_input(&mut self) -> io::Result<bool> {
        let mut erase = false;
        loop {
            if let Link::Waiting { progress } = self.link {
                let (progress, found) = self.input.scan_for_magic_bytes(progress);
                if !found {
                    self.link = Link::Waiting { progress };
                    return Ok(erase);
                }
                self.reply_to_magic_bytes()?;
                continue;
            }
            match self.input.next_frame() {
                Next::Frame(frame) => erase |= self.on_frame(frame)?,
                Next::Incomplete => return Ok(erase),
                // The stream lost its framing, typically an app that died mid-write and a new one
                // that opened the port. Scanning for magic bytes finds the frames again.
                Next::OutOfFrame => self.start_over(),
            }
        }
    }

    fn on_frame(&mut self, frame: ReceiveSerial<Upstream>) -> io::Result<bool> {
        match frame {
            ReceiveSerial::MagicBytes(_) => self.on_magic_bytes()?,
            ReceiveSerial::Message(message) => return self.on_message(message),
            // Conch flow control is off, the app never sends `Reset`, and the reserved kinds are
            // for future use.
            _ => {}
        }
        Ok(false)
    }

    fn on_magic_bytes(&mut self) -> io::Result<()> {
        match &mut self.link {
            Link::Announced { magic_bytes, .. } if *magic_bytes <= MAGIC_BYTES_RESET_THRESHOLD => {
                *magic_bytes += 1;
                Ok(())
            }
            // Before the ack, these magic bytes mean the app never saw the reply. After the ack,
            // they mean the app restarted. Either way they open a new handshake.
            _ => {
                self.start_over();
                self.reply_to_magic_bytes()
            }
        }
    }

    fn on_message(
        &mut self,
        message: CoordinatorSendMessage<WireCoordinatorSendBody>,
    ) -> io::Result<bool> {
        let CoordinatorSendMessage {
            mut target_destinations,
            message_body,
        } = message;
        if !target_destinations.is_destined_to(self.id) {
            return Ok(false);
        }
        match message_body.decode() {
            // A body this build can't decode is ignored, as the protocol requires.
            None => Ok(false),
            Some(CoordinatorSendBody::AnnounceAck) => {
                self.on_ack();
                Ok(false)
            }
            Some(body) => {
                let actions = self.flows.handle(body)?;
                Ok(self.queue(actions))
            }
        }
    }

    fn on_ack(&mut self) {
        if let Link::Announced { told_too_old, .. } = self.link {
            if told_too_old {
                self.flows.ui().dismiss();
            }
            self.link = Link::Acked;
        }
    }

    /// `reply_to_magic_bytes` is step 2 of the handshake. It sends magic bytes back, then the
    /// announcement. The name or the request for one waits in the outbox for the ack.
    fn reply_to_magic_bytes(&mut self) -> io::Result<()> {
        let magic_bytes = ReceiveSerial::MagicBytes(MagicBytes::default());
        if !delivered(framing::write_frame(&mut self.transport, magic_bytes))? {
            self.start_over();
            return Ok(());
        }
        let announcement = DeviceSendBody::AnnounceSigner(self.announcement.clone());
        if !self.send(announcement)? {
            return Ok(());
        }
        self.outbox.clear();
        self.outbox.push_back(self.flows.greeting());
        self.link = Link::Announced {
            since: Instant::now(),
            magic_bytes: 0,
            told_too_old: false,
        };
        Ok(())
    }

    fn check_ack_timeout(&mut self) {
        if let Link::Announced {
            since,
            told_too_old: told @ false,
            ..
        } = &mut self.link
        {
            if since.elapsed() >= ACK_TIMEOUT {
                *told = true;
                self.flows.ui().app_too_old();
            }
        }
    }

    /// `start_over` drops everything in progress and goes back to waiting for magic bytes. Nothing
    /// is sent, because the app may not be reading the signer in frame.
    fn start_over(&mut self) {
        let was_connected = !matches!(self.link, Link::Waiting { .. });
        self.link = Link::Waiting { progress: 0 };
        self.outbox.clear();
        if was_connected {
            self.flows.reset();
        }
    }

    fn queue(&mut self, actions: Vec<Action>) -> bool {
        let mut erase = false;
        for action in actions {
            match action {
                Action::Send(body) => self.outbox.push_back(body),
                Action::Erase => erase = true,
            }
        }
        erase
    }

    /// `send` sends `body`, and says whether the frame arrived whole. If the link lost part of it,
    /// the app can't find the frames after it, so the session starts over and sends nothing more
    /// until the app's magic bytes.
    fn send(&mut self, body: DeviceSendBody) -> io::Result<bool> {
        let delivered = delivered(framing::send(&mut self.transport, self.id, body))?;
        if !delivered {
            self.start_over();
        }
        Ok(delivered)
    }
}

/// `delivered` says whether a write reached the app whole. A link that couldn't deliver a frame
/// whole returns `TimedOut` (see [`Transport`]), and any other error means the link failed.
fn delivered(written: io::Result<()>) -> io::Result<bool> {
    match written {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::TimedOut => Ok(false),
        Err(e) => Err(e),
    }
}
