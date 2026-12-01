//! The link to the app, as `docs/signer-protocol.md` sets it out: framing, the handshake with its
//! magic-bytes rules, and the message loop. The upstream half of Frostsnap firmware's main loop,
//! without the hardware.

use crate::flows::{Action, Flows};
use crate::transport::Transport;
use crate::ui::SignerUi;
use frostsnap_comms::signer_protocol::SignerAnnouncement;
use frostsnap_comms::{
    make_progress_on_magic_bytes, CoordinatorSendBody, CoordinatorSendMessage, DeviceSendBody,
    DeviceSendMessage, Downstream, MagicBytes, ReceiveSerial, Upstream, WireCoordinatorSendBody,
    BINCODE_CONFIG,
};
use frostsnap_core::DeviceId;
use std::collections::VecDeque;
use std::io;
use std::time::{Duration, Instant};

/// How long one step waits for bytes from the app.
const POLL_INTERVAL: Duration = Duration::from_millis(10);
/// How long the signer waits for `AnnounceAck` before it tells its user to update the app.
pub const ACK_TIMEOUT: Duration = Duration::from_secs(5);
/// Magic bytes tolerated between the reply and the ack: the app's own, crossing the reply in
/// flight. Past this many the app didn't see the reply. Frostsnap firmware's threshold.
const MAGIC_BYTES_RESET_THRESHOLD: u32 = 9;
/// How long a frame may sit half-received before the stream counts as out of frame, as
/// Frostsnap firmware's byte reader gives up after a second.
const FRAME_TIMEOUT: Duration = Duration::from_secs(1);
const READ_CHUNK: usize = 4096;

enum Link {
    /// Scanning the stream for the app's magic bytes.
    Waiting {
        progress: usize,
    },
    /// Replied and announced; nothing else goes out until the ack.
    Announced {
        since: Instant,
        magic_bytes: u32,
        told_too_old: bool,
    },
    Acked,
}

/// What a step asks of the session's owner.
#[derive(Debug, PartialEq, Eq)]
pub enum StepOutcome {
    Continue,
    /// The user confirmed an erase: call [`Session::erase`].
    Erase,
}

enum Next {
    Frame(ReceiveSerial<Upstream>),
    Incomplete,
    OutOfFrame,
}

pub struct Session<T, U> {
    transport: T,
    flows: Flows<U>,
    announcement: SignerAnnouncement,
    id: DeviceId,
    link: Link,
    input: Vec<u8>,
    /// When the frame at the front of `input` started arriving, while it is incomplete.
    partial_since: Option<Instant>,
    /// What the signer has to say, held until the app acks it.
    outbox: VecDeque<DeviceSendBody>,
}

impl<T: Transport, U: SignerUi> Session<T, U> {
    pub fn new(transport: T, flows: Flows<U>, announcement: SignerAnnouncement) -> Self {
        Session {
            transport,
            id: flows.device_id(),
            flows,
            announcement,
            link: Link::Waiting { progress: 0 },
            input: vec![],
            partial_since: None,
            outbox: VecDeque::new(),
        }
    }

    pub fn device_id(&self) -> DeviceId {
        self.id
    }

    /// Runs until the user erases the signer, or the transport or storage fails.
    pub fn run(mut self) -> io::Result<()> {
        while self.step()? == StepOutcome::Continue {}
        self.erase()
    }

    /// Reads what the app sent, acts on it and on the user's answers, and sends what's due.
    pub fn step(&mut self) -> io::Result<StepOutcome> {
        let mut buf = [0u8; READ_CHUNK];
        let n = self.transport.read(&mut buf, POLL_INTERVAL)?;
        self.input.extend_from_slice(&buf[..n]);
        let mut erase = self.process_input()?;
        self.check_ack_timeout();
        let answered = self.flows.poll_ui()?;
        erase |= self.queue(answered);
        if matches!(self.link, Link::Acked) {
            while let Some(body) = self.outbox.pop_front() {
                self.send(body)?;
            }
        }
        Ok(match erase {
            true => StepOutcome::Erase,
            false => StepOutcome::Continue,
        })
    }

    /// Erases the signer, tells the app, and sends the reset signal, as Frostsnap firmware does
    /// before it restarts. The signer must start again with a new state directory.
    pub fn erase(self) -> io::Result<()> {
        let Session {
            mut transport,
            flows,
            id,
            ..
        } = self;
        let confirmed = flows.erase()?;
        send(&mut transport, id, confirmed)?;
        write_frame(&mut transport, ReceiveSerial::Reset)
    }

    fn process_input(&mut self) -> io::Result<bool> {
        let mut erase = false;
        loop {
            if let Link::Waiting { progress } = self.link {
                if !self.scan_for_magic_bytes(progress) {
                    return Ok(erase);
                }
                self.reply_to_magic_bytes()?;
                continue;
            }
            match self.next_frame() {
                Next::Frame(frame) => erase |= self.on_frame(frame)?,
                Next::Incomplete => return Ok(erase),
                // The stream lost its framing, typically an app that died mid-write and a new one
                // that opened the port. Scanning for magic bytes finds the frames again.
                Next::OutOfFrame => self.start_over(),
            }
        }
    }

    /// Consumes input up to the app's magic bytes, if they are there.
    fn scan_for_magic_bytes(&mut self, progress: usize) -> bool {
        let mut consumed = 0;
        let bytes = self.input.iter().copied().inspect(|_| consumed += 1);
        let (progress, found) = make_progress_on_magic_bytes::<Upstream>(bytes, progress);
        self.input.drain(..consumed);
        if found.is_none() {
            self.link = Link::Waiting { progress };
        }
        found.is_some()
    }

    fn next_frame(&mut self) -> Next {
        match frostsnap_core::bincode::decode_from_slice(&self.input, BINCODE_CONFIG) {
            Ok((frame, len)) => {
                self.input.drain(..len);
                self.partial_since = None;
                Next::Frame(frame)
            }
            Err(frostsnap_core::bincode::error::DecodeError::UnexpectedEnd { .. }) => {
                if self.input.is_empty() {
                    return Next::Incomplete;
                }
                let since = *self.partial_since.get_or_insert_with(Instant::now);
                match since.elapsed() > FRAME_TIMEOUT {
                    true => Next::OutOfFrame,
                    false => Next::Incomplete,
                }
            }
            Err(_) => Next::OutOfFrame,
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
            // Before the ack: the app never saw the reply. After it: the app started over.
            // Either way these magic bytes open a new handshake.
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

    /// Step 2 of the handshake: magic bytes back, then the announcement. The name or the request
    /// for one waits in the outbox for the ack.
    fn reply_to_magic_bytes(&mut self) -> io::Result<()> {
        self.write_frame(ReceiveSerial::MagicBytes(MagicBytes::default()))?;
        self.send(DeviceSendBody::AnnounceSigner(self.announcement.clone()))?;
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

    /// Drops everything in progress and goes back to waiting for magic bytes. Nothing is sent:
    /// the app may not be reading us in frame.
    fn start_over(&mut self) {
        let was_connected = !matches!(self.link, Link::Waiting { .. });
        self.link = Link::Waiting { progress: 0 };
        self.partial_since = None;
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

    fn send(&mut self, body: DeviceSendBody) -> io::Result<()> {
        send(&mut self.transport, self.id, body)
    }

    fn write_frame(&mut self, frame: ReceiveSerial<Downstream>) -> io::Result<()> {
        write_frame(&mut self.transport, frame)
    }
}

/// Sends `body` from `id`. Every body goes as `EncapsV0`, as the protocol requires.
fn send(transport: &mut impl Transport, id: DeviceId, body: DeviceSendBody) -> io::Result<()> {
    let message = DeviceSendMessage { from: id, body };
    write_frame(transport, ReceiveSerial::Message(message.into()))
}

/// Writes one whole frame in one call, so a reader never sees half of it.
fn write_frame(transport: &mut impl Transport, frame: ReceiveSerial<Downstream>) -> io::Result<()> {
    let bytes =
        frostsnap_core::bincode::encode_to_vec(frame, BINCODE_CONFIG).map_err(io::Error::other)?;
    transport.write_all(&bytes)
}
