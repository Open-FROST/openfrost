//! A fake board for the tests: a clock moved by hand, a hand that presses buttons on a timeline,
//! and a screen that keeps the last frame.

#![allow(dead_code)]

use signer_core::ui::{Answer, SignerUi};
use signer_pi::input::{Button, Buttons, Clock, Pressed};
use signer_pi::screen::frame::Frame;
use signer_pi::screen::Display;
use signer_pi::ui::PiUi;
use std::cell::{Cell, RefCell};
use std::io;
use std::rc::Rc;
use std::time::Duration;

/// How often the tests poll the UI, like the session.
pub const TICK: Duration = Duration::from_millis(10);
/// Longer than any test's input lasts.
const TIME_LIMIT: Duration = Duration::from_secs(30 * 60);
/// How long a tap holds a button down, and the gap after the tap.
const TAP: Duration = Duration::from_millis(60);

#[derive(Clone, Default)]
pub struct FakeClock(Rc<Cell<Duration>>);

impl Clock for FakeClock {
    fn now(&self) -> Duration {
        self.0.get()
    }
    /// A screen that waits for input the test never gives would wait forever: fail instead.
    fn sleep(&self, duration: Duration) {
        self.0.set(self.0.get() + duration);
        assert!(
            self.0.get() < TIME_LIMIT,
            "waited for input the test never gave"
        );
    }
}

/// The user's hand: buttons held down over spans of time.
#[derive(Clone)]
pub struct Hand {
    clock: FakeClock,
    presses: Rc<RefCell<Vec<(Duration, Duration, Button)>>>,
    /// When the last scheduled press ends.
    busy_until: Rc<Cell<Duration>>,
}

impl Hand {
    /// Holds `button` from `after` from now, for `held`.
    pub fn hold(&self, button: Button, after: Duration, held: Duration) {
        let from = self.clock.now() + after;
        self.presses.borrow_mut().push((from, from + held, button));
        self.busy_until
            .set(self.busy_until.get().max(from + held + TAP));
    }

    /// Holds `button` for `held`, after any presses already scheduled.
    pub fn then_hold(&self, button: Button, held: Duration) {
        let from = self.busy_until.get().max(self.clock.now());
        self.presses.borrow_mut().push((from, from + held, button));
        self.busy_until.set(from + held + TAP);
    }

    /// Taps `buttons` one after another, after any presses already scheduled.
    pub fn taps(&self, buttons: &[Button]) {
        for button in buttons {
            let from = self.busy_until.get().max(self.clock.now());
            self.presses.borrow_mut().push((from, from + TAP, *button));
            self.busy_until.set(from + 2 * TAP);
        }
    }

    /// How long until every scheduled press is over.
    pub fn busy_for(&self) -> Duration {
        self.busy_until.get().saturating_sub(self.clock.now())
    }
}

impl Buttons for Hand {
    fn read(&mut self) -> io::Result<Pressed> {
        let now = self.clock.now();
        let presses = self.presses.borrow();
        let down = presses
            .iter()
            .filter(|(from, to, _)| *from <= now && now < *to);
        Ok(down.fold(Pressed::NONE, |pressed, (_, _, button)| {
            pressed.with(*button, true)
        }))
    }
}

/// The screen, with the last frame shown and the number of frames shown so far.
#[derive(Clone, Default)]
pub struct Screen {
    last: Rc<RefCell<Option<Frame>>>,
    shown: Rc<Cell<usize>>,
}

impl Screen {
    pub fn frame(&self) -> Frame {
        self.last.borrow().clone().expect("nothing shown yet")
    }
    pub fn shown(&self) -> usize {
        self.shown.get()
    }
}

impl Display for Screen {
    fn show(&mut self, frame: &Frame) -> io::Result<()> {
        *self.last.borrow_mut() = Some(frame.clone());
        self.shown.set(self.shown.get() + 1);
        Ok(())
    }
}

pub type TestUi = PiUi<Screen, Hand, FakeClock>;

pub struct Board {
    pub ui: TestUi,
    pub hand: Hand,
    pub screen: Screen,
    pub clock: FakeClock,
}

pub fn board() -> Board {
    let clock = FakeClock::default();
    let hand = Hand {
        clock: clock.clone(),
        presses: Default::default(),
        busy_until: Default::default(),
    };
    let screen = Screen::default();
    let ui = PiUi::new(screen.clone(), hand.clone(), clock.clone());
    Board {
        ui,
        hand,
        screen,
        clock,
    }
}

impl Board {
    /// Polls the UI every tick for `time`, like the session, and returns its answers.
    pub fn run(&mut self, time: Duration) -> Vec<Answer> {
        let mut answers = vec![];
        let end = self.clock.now() + time;
        while self.clock.now() < end {
            answers.extend(self.ui.poll());
            self.clock.sleep(TICK);
        }
        answers
    }

    /// Runs until the hand is done, and a little after.
    pub fn run_hand(&mut self) -> Vec<Answer> {
        let time = self.hand.busy_for() + Duration::from_millis(100);
        self.run(time)
    }
}

pub fn ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}
