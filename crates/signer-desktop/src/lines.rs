//! This module reads what the user types, on a thread of its own.

use nix::sys::termios::{tcflush, FlushArg};
use std::fs::File;
use std::io::{self, BufRead, BufReader};
use std::os::fd::AsFd;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};

/// `Lines` holds the lines the user types, shared by every `TerminalUi` the program makes.
#[derive(Clone)]
pub struct Lines {
    typed: Arc<Mutex<Receiver<String>>>,
    /// This is the terminal the lines come from, when they come from a terminal.
    terminal: Option<Arc<File>>,
}

impl Lines {
    /// `channel` returns a sender to type with, and the lines it types.
    pub fn channel() -> (Sender<String>, Lines) {
        let (sender, receiver) = mpsc::channel();
        let lines = Lines {
            typed: Arc::new(Mutex::new(receiver)),
            terminal: None,
        };
        (sender, lines)
    }

    /// `stdin` returns the lines typed on standard input.
    pub fn stdin() -> io::Result<Lines> {
        Lines::terminal(File::from(io::stdin().as_fd().try_clone_to_owned()?))
    }

    /// `terminal` returns the lines typed on `terminal`, read on a thread of their own so the
    /// signer never stops listening to the app while it waits for the user.
    pub fn terminal(terminal: File) -> io::Result<Lines> {
        let (sender, mut lines) = Lines::channel();
        let reader = BufReader::new(terminal.try_clone()?);
        std::thread::spawn(move || {
            for line in reader.lines().map_while(Result::ok) {
                if sender.send(line).is_err() {
                    return;
                }
            }
        });
        lines.terminal = Some(Arc::new(terminal));
        Ok(lines)
    }

    /// `discard` throws away everything typed so far, entered or not. It drops what the terminal
    /// holds unread, then the lines already read.
    pub(crate) fn discard(&self) {
        if let Some(terminal) = &self.terminal {
            // Not a terminal (input from a pipe): nothing is held half-typed.
            let _ = tcflush(terminal.as_fd(), FlushArg::TCIFLUSH);
        }
        while self.next().is_some() {}
    }

    /// `next` returns the next line, if one is waiting.
    pub(crate) fn next(&self) -> Option<String> {
        self.typed.lock().ok()?.try_recv().ok()
    }

    /// `wait` waits for the next line. It returns `None` once input has ended.
    pub fn wait(&self) -> Option<String> {
        self.typed.lock().ok()?.recv().ok()
    }
}
