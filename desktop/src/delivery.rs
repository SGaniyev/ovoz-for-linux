use crate::text_edit::{LiveText, TextEdit};

/// What has the keyboard focus, as far as the active app tells.
#[derive(Debug, PartialEq, Eq, Clone)]
pub enum Focus<E> {
    /// A place to type.
    Text(E),
    /// Something that is certainly not a place to type: keys sent to it would act as shortcuts.
    NotText,
    /// The app does not say, or what it says can be either.
    Unknown,
    /// The app did not answer in time.
    NoAnswer,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Step {
    Type(TextEdit),
    Preview,
    Nothing,
}

#[derive(Debug, PartialEq, Eq)]
pub enum End {
    Type(TextEdit),
    Paste,
    Copy,
    Nothing,
}

#[derive(Clone)]
enum State<E> {
    Typing(E),
    /// No text field at the start: decide at the end.
    Deferred,
    /// The focus left the field with a part of the text in it: only the clipboard is safe.
    Detached,
    Stopped,
}

/// Decides where the text of one live dictation goes, so that no key reaches anything but the text field it began in.
#[derive(Clone)]
pub struct LiveDelivery<E> {
    state: State<E>,
    text: LiveText,
}

impl<E: PartialEq> LiveDelivery<E> {
    pub fn new(focus: Focus<E>) -> Self {
        let state = if let Focus::Text(element) = focus { State::Typing(element) } else { State::Deferred };
        LiveDelivery { state, text: LiveText::default() }
    }

    pub fn is_typing(&self) -> bool {
        matches!(self.state, State::Typing(_))
    }

    pub fn update(&mut self, new_text: &str, focus: impl FnOnce() -> Focus<E>) -> Step {
        match &self.state {
            State::Typing(element) => match focus() {
                Focus::NoAnswer => Step::Nothing, // the next update brings the same text
                Focus::Text(now) if now == *element => self.text.update(new_text, false).map_or(Step::Nothing, Step::Type),
                _ => {
                    self.state = State::Detached;
                    Step::Preview
                }
            },
            State::Deferred | State::Detached => Step::Preview,
            State::Stopped => Step::Nothing,
        }
    }

    pub fn finish(&mut self, final_text: &str, focus: impl FnOnce() -> Focus<E>) -> End {
        let copy = if final_text.is_empty() { End::Nothing } else { End::Copy };
        match std::mem::replace(&mut self.state, State::Stopped) {
            State::Typing(element) => {
                if focus() != Focus::Text(element) {
                    return copy;
                }
                let text = if final_text.is_empty() { String::new() } else { format!("{final_text} ") };
                self.text.update(&text, true).map_or(End::Nothing, End::Type)
            }
            State::Deferred if final_text.is_empty() => End::Nothing,
            State::Deferred => if focus() == Focus::NotText { End::Copy } else { End::Paste },
            State::Detached => copy,
            State::Stopped => End::Nothing,
        }
    }

    /// Another app came to the front.
    pub fn detach(&mut self) {
        if self.is_typing() {
            self.state = State::Detached;
        }
    }

    /// The user typed or clicked: the rest is dropped.
    pub fn stop(&mut self) {
        self.state = State::Stopped;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Focus::*;

    fn edit(old: &str, new: &str) -> TextEdit {
        TextEdit::new(old, new)
    }

    #[test]
    fn types_while_the_field_keeps_the_focus() {
        let mut d = LiveDelivery::new(Text(1));
        assert_eq!(d.update("Salom", || Text(1)), Step::Type(edit("", "Salom")));
        assert_eq!(d.finish("Salom dunyo", || Text(1)), End::Type(edit("Salom", "Salom dunyo ")));
    }

    #[test]
    fn sends_no_keys_without_a_text_field() {
        for start in [NotText, Unknown, NoAnswer] {
            let mut d = LiveDelivery::new(start);
            assert_eq!(d.update("Salom", || Text(1)), Step::Preview);
            let mut other = d.clone();
            assert_eq!(d.finish("Salom", || NotText), End::Copy);
            assert_eq!(other.finish("Salom", || Text(1)), End::Paste);
        }
    }

    #[test]
    fn stops_typing_for_good_when_the_focus_moves() {
        for moved in [NotText, Unknown, Text(2)] {
            let mut d = LiveDelivery::new(Text(1));
            d.update("Salom", || Text(1));
            assert_eq!(d.update("Salom dunyo", || moved), Step::Preview);
            assert_eq!(d.update("Salom dunyo", || Text(1)), Step::Preview);
            assert_eq!(d.finish("Salom dunyo", || Text(1)), End::Copy);
        }
    }

    #[test]
    fn focus_lost_at_the_very_end_copies() {
        let mut d = LiveDelivery::new(Text(1));
        d.update("Salom", || Text(1));
        assert_eq!(d.finish("Salom dunyo", || NotText), End::Copy);
    }

    #[test]
    fn slow_answer_skips_one_update_only() {
        let mut d = LiveDelivery::new(Text(1));
        assert_eq!(d.update("Salom", || NoAnswer), Step::Nothing);
        assert_eq!(d.update("Salom", || Text(1)), Step::Type(edit("", "Salom")));
    }

    #[test]
    fn detach_copies_and_stop_drops() {
        let mut detached = LiveDelivery::new(Text(1));
        detached.detach();
        assert_eq!(detached.finish("Salom", || Text(1)), End::Copy);
        let mut stopped = LiveDelivery::new(Text(1));
        stopped.stop();
        assert_eq!(stopped.update("Salom", || Text(1)), Step::Nothing);
        assert_eq!(stopped.finish("Salom", || Text(1)), End::Nothing);
    }
}
