//! This module reads the bonnet's two buttons and 5-way joystick. Readings are debounced into
//! presses and releases, and the joystick repeats while it is held.

use std::io;
use std::time::{Duration, Instant};

/// This is how long a button must stay put before a change counts, because contacts bounce for a
/// few ms.
pub const DEBOUNCE: Duration = Duration::from_millis(20);
/// This is how long the joystick is held before it starts repeating.
pub const REPEAT_DELAY: Duration = Duration::from_millis(400);
/// This is how often a held joystick direction repeats.
pub const REPEAT_EVERY: Duration = Duration::from_millis(120);

/// A `Button` is a button, or the joystick pressed in or pushed one way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    /// A means yes, and the user holds it to confirm.
    A,
    /// B means no, or a return to the previous step.
    B,
    /// This is the joystick pushed upward.
    Up,
    /// This is the joystick pushed downward.
    Down,
    /// This is the joystick pushed left.
    Left,
    /// This is the joystick pushed right.
    Right,
    /// This is the joystick pressed in, which picks.
    Press,
}

impl Button {
    /// These are all the buttons, in the order of their bits.
    pub const ALL: [Button; 7] = [
        Button::A,
        Button::B,
        Button::Up,
        Button::Down,
        Button::Left,
        Button::Right,
        Button::Press,
    ];

    fn bit(self) -> u8 {
        1 << self as u8
    }

    fn repeats(self) -> bool {
        matches!(
            self,
            Button::Up | Button::Down | Button::Left | Button::Right
        )
    }
}

/// `Pressed` is the set of buttons down at one moment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pressed(u8);

impl Pressed {
    /// No button is down in this set.
    pub const NONE: Pressed = Pressed(0);

    /// `of` makes the set of `buttons`.
    pub fn of(buttons: &[Button]) -> Self {
        Pressed(buttons.iter().fold(0, |bits, button| bits | button.bit()))
    }

    /// `contains` says whether `button` is pressed.
    pub fn contains(self, button: Button) -> bool {
        self.0 & button.bit() != 0
    }

    /// `and` returns the buttons down in both sets.
    pub fn and(self, other: Pressed) -> Self {
        Pressed(self.0 & other.0)
    }

    /// `with` gives this set with `button` down or up, as `down` says.
    pub fn with(self, button: Button, down: bool) -> Self {
        match down {
            true => Pressed(self.0 | button.bit()),
            false => Pressed(self.0 & !button.bit()),
        }
    }
}

/// `Buttons` is the hardware that says which buttons are down right now.
pub trait Buttons {
    /// `read` says which buttons are down now.
    fn read(&mut self) -> io::Result<Pressed>;
}

/// A `Clock` gives the time since start and a way to wait. Tests use a clock they move by hand.
pub trait Clock {
    /// `now` gives the time since the clock started.
    fn now(&self) -> Duration;
    /// `sleep` waits for `duration`.
    fn sleep(&self, duration: Duration);
}

/// `SystemClock` is the system's monotonic clock.
pub struct SystemClock(Instant);

impl Default for SystemClock {
    fn default() -> Self {
        SystemClock(Instant::now())
    }
}

impl Clock for SystemClock {
    fn now(&self) -> Duration {
        self.0.elapsed()
    }

    fn sleep(&self, duration: Duration) {
        std::thread::sleep(duration)
    }
}

/// An `Event` is a button's press or release.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// The button was pressed, or a joystick direction is still held and repeats.
    Down(Button),
    /// The button was let go.
    Up(Button),
}

/// A `Keypad` turns readings of the buttons into presses and releases.
#[derive(Default)]
pub struct Keypad {
    /// This is what counts as down, which is each button as it was when it last settled.
    settled: Pressed,
    raw: Pressed,
    /// This is when each button's raw reading last changed.
    raw_since: [Duration; Button::ALL.len()],
    /// This is the time of each held joystick direction's next repeat.
    next_repeat: [Option<Duration>; Button::ALL.len()],
}

impl Keypad {
    /// `update` takes a reading made at `now`, and returns what it changed.
    pub fn update(&mut self, raw: Pressed, now: Duration) -> Vec<Event> {
        Button::ALL
            .into_iter()
            .filter_map(|button| self.update_one(button, raw.contains(button), now))
            .collect()
    }

    /// `held` returns what is down, as of the last update.
    pub fn held(&self) -> Pressed {
        self.settled
    }

    /// `down` returns what is down or on its way down, which is settled, or read down and not
    /// settled yet.
    pub fn down(&self) -> Pressed {
        Pressed(self.settled.0 | self.raw.0)
    }

    fn update_one(&mut self, button: Button, down: bool, now: Duration) -> Option<Event> {
        let i = button as usize;
        if self.raw.contains(button) != down {
            self.raw = self.raw.with(button, down);
            self.raw_since[i] = now;
        }
        if self.settled.contains(button) != down {
            if now.saturating_sub(self.raw_since[i]) < DEBOUNCE {
                return None;
            }
            self.settled = self.settled.with(button, down);
            self.next_repeat[i] = (down && button.repeats()).then(|| now + REPEAT_DELAY);
            return Some(match down {
                true => Event::Down(button),
                false => Event::Up(button),
            });
        }
        let due = self.next_repeat[i].filter(|at| now >= *at)?;
        self.next_repeat[i] = Some(due.max(now) + REPEAT_EVERY);
        Some(Event::Down(button))
    }
}
