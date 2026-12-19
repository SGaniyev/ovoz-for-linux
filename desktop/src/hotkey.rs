/// Decides what the dictation key does: hold to talk, or double-tap to start and press once to stop.
/// A single tap does nothing.
#[derive(Default)]
pub struct HotkeyLogic {
    state: State,
    last_tap: Option<f64>,
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Action {
    None,
    Start,
    Stop,
    Cancel,
}

#[derive(Default, Clone, Copy)]
enum State {
    #[default]
    Idle,
    Held(f64),
    Latched,
}

/// A press shorter than this is a tap.
pub const TAP_SECONDS: f64 = 0.35;
/// The second tap must begin this soon after the first one ends.
const DOUBLE_TAP_SECONDS: f64 = 0.3;

impl HotkeyLogic {
    pub fn press(&mut self, time: f64) -> Action {
        match self.state {
            State::Idle => {
                self.state = State::Held(time);
                Action::Start
            }
            State::Latched => {
                self.state = State::Idle;
                Action::Stop
            }
            State::Held(_) => Action::None,
        }
    }

    pub fn release(&mut self, time: f64) -> Action {
        let State::Held(since) = self.state else { return Action::None };
        let is_second_tap = self.last_tap.take().is_some_and(|tap| since - tap < DOUBLE_TAP_SECONDS);
        if time - since >= TAP_SECONDS {
            self.state = State::Idle;
            return Action::Stop;
        }
        if is_second_tap {
            self.state = State::Latched;
            return Action::None;
        }
        self.state = State::Idle;
        self.last_tap = Some(time);
        Action::Cancel
    }

    /// Another key or a click: while the key is held it is an ordinary shortcut, not dictation.
    pub fn other_input(&mut self, is_escape: bool) -> Action {
        self.last_tap = None;
        match self.state {
            State::Held(_) => {}
            State::Latched if is_escape => {}
            _ => return Action::None,
        }
        self.state = State::Idle;
        Action::Cancel
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hold_records_until_release() {
        let mut k = HotkeyLogic::default();
        assert_eq!(k.press(0.0), Action::Start);
        assert_eq!(k.release(2.0), Action::Stop);
        assert_eq!(k.press(3.0), Action::Start);
    }

    #[test]
    fn single_tap_does_nothing() {
        let mut k = HotkeyLogic::default();
        assert_eq!(k.press(0.0), Action::Start);
        assert_eq!(k.release(0.1), Action::Cancel);
        // Too late for a double tap: a new single one.
        assert_eq!(k.press(1.0), Action::Start);
        assert_eq!(k.release(1.1), Action::Cancel);
        // A key between the taps: not a double tap.
        assert_eq!(k.other_input(false), Action::None);
        assert_eq!(k.press(1.3), Action::Start);
        assert_eq!(k.release(1.4), Action::Cancel);
    }

    #[test]
    fn double_tap_latches_until_next_press() {
        let mut k = HotkeyLogic::default();
        k.press(0.0);
        k.release(0.1);
        assert_eq!(k.press(0.3), Action::Start);
        assert_eq!(k.release(0.4), Action::None);
        assert_eq!(k.other_input(false), Action::None);
        assert_eq!(k.press(5.0), Action::Stop);
        assert_eq!(k.release(5.1), Action::None);
        assert_eq!(k.press(6.0), Action::Start);
    }

    #[test]
    fn shortcuts_and_escape_cancel() {
        let mut k = HotkeyLogic::default();
        k.press(0.0);
        assert_eq!(k.other_input(false), Action::Cancel);
        assert_eq!(k.release(1.0), Action::None);
        k.press(2.0);
        k.release(2.1);
        k.press(2.3);
        k.release(2.4);
        assert_eq!(k.other_input(true), Action::Cancel);
        assert_eq!(k.other_input(true), Action::None);
    }
}
