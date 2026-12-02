//! This module is the laptop's end of the serial cable. The session runs on it from unlock to
//! lock, and the user can plug it into another port at any time without stopping the session.
//!
//! The cable sends the protocol's reset signal on each port it takes up and each port it lets go
//! of, so the app drops whatever it had on that port and starts over with its magic bytes.
//! Without it, an app that heard an earlier session on the port, before a lock or a crash, would
//! wait on that session for good, because a serial adapter never leaves the bus, unlike a
//! restarting USB signer.

use frostsnap_comms::{Downstream, ReceiveSerial, BINCODE_CONFIG};
use frostsnap_core::bincode;
use signer_core::transport::Transport;
use std::io;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

/// A `Cable` is the laptop's end of the cable, with whichever port is plugged into it, if there is
/// a port. It never ends the session. With no port, or a port that stopped working, a frame can't
/// reach the app, so the cable returns `TimedOut`, and the session starts over and waits for the
/// app's magic bytes.
pub struct Cable<P: Transport> {
    port: Option<P>,
    socket: Socket<P>,
    /// `wake` tells the window a port failed.
    wake: Box<dyn Fn() + Send>,
}

/// A `Socket` is where the window plugs a port into the cable, and hears why the last one failed.
pub struct Socket<P>(Arc<Mutex<Plugging<P>>>);

struct Plugging<P> {
    /// This is a port the cable takes up before its next read or write.
    next: Option<P>,
    /// This is why the cable's port stopped working, until the window plugs in another port.
    failure: Option<String>,
}

impl<P: Transport> Cable<P> {
    /// `new` makes a cable with no port yet, and its socket. `wake` is called when a port fails,
    /// so the window shows the failure.
    pub fn new(wake: impl Fn() + Send + 'static) -> (Self, Socket<P>) {
        let plugging = Plugging {
            next: None,
            failure: None,
        };
        let socket = Socket(Arc::new(Mutex::new(plugging)));
        let cable = Cable {
            port: None,
            socket: socket.clone(),
            wake: Box::new(wake),
        };
        (cable, socket)
    }

    /// `take_up` takes up a port the window plugged in, and lets go of the previous port.
    fn take_up(&mut self) {
        let Some(mut port) = self.socket.lock().next.take() else {
            return;
        };
        self.let_go();
        match send_reset(&mut port) {
            Ok(()) => {
                self.port = Some(port);
                // The old port may have failed after the window plugged in this port. That is
                // history, and the window may be showing that failure.
                if self.socket.lock().failure.take().is_some() {
                    (self.wake)();
                }
            }
            Err(e) => self.fail(&e),
        }
    }

    fn let_go(&mut self) {
        if let Some(mut port) = self.port.take() {
            // It is going anyway: if it can't take the signal, there's no one to tell.
            let _ = send_reset(&mut port);
        }
    }

    fn fail(&mut self, error: &io::Error) {
        self.port = None;
        self.socket.lock().failure = Some(error.to_string());
        (self.wake)();
    }
}

impl<P: Transport> Transport for Cable<P> {
    fn read(&mut self, buf: &mut [u8], timeout: Duration) -> io::Result<usize> {
        self.take_up();
        let Some(port) = self.port.as_mut() else {
            std::thread::sleep(timeout);
            return Ok(0);
        };
        match port.read(buf, timeout) {
            Ok(n) => Ok(n),
            Err(e) => {
                self.fail(&e);
                Ok(0)
            }
        }
    }

    fn write_all(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.take_up();
        let Some(port) = self.port.as_mut() else {
            return Err(undelivered("no port is plugged into the cable"));
        };
        match port.write_all(bytes) {
            Ok(()) => Ok(()),
            // The port works, but the app missed part of the frame.
            Err(e) if e.kind() == io::ErrorKind::TimedOut => Err(e),
            Err(e) => {
                self.fail(&e);
                Err(undelivered("the cable's port stopped working"))
            }
        }
    }
}

impl<P: Transport> Drop for Cable<P> {
    fn drop(&mut self) {
        self.let_go();
    }
}

impl<P> Socket<P> {
    /// `plug` plugs `port` into the cable, which takes it up before it next reads or writes.
    pub fn plug(&self, port: P) {
        let mut plugging = self.lock();
        plugging.next = Some(port);
        plugging.failure = None;
    }

    /// This is why the cable's port stopped working, if it stopped.
    pub fn failure(&self) -> Option<String> {
        self.lock().failure.clone()
    }

    fn lock(&self) -> MutexGuard<'_, Plugging<P>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl<P> Clone for Socket<P> {
    fn clone(&self) -> Self {
        Socket(self.0.clone())
    }
}

/// `undelivered` is the error `Transport` reports for a frame that didn't reach the app whole.
fn undelivered(why: &str) -> io::Error {
    io::Error::new(io::ErrorKind::TimedOut, why)
}

/// `send_reset` sends the reset signal, which tells the app "The sender is about to restart". The
/// app treats the port as gone and starts a new handshake.
fn send_reset(port: &mut impl Transport) -> io::Result<()> {
    let reset = ReceiveSerial::<Downstream>::Reset;
    let bytes = bincode::encode_to_vec(reset, BINCODE_CONFIG).map_err(io::Error::other)?;
    port.write_all(&bytes)
}
