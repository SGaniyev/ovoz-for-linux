/// The smallest change at the end of a text: delete some last characters, then add others.
#[derive(Debug, PartialEq, Eq, Clone)]
pub struct TextEdit {
    pub delete_count: usize,
    pub insert: String,
}

impl TextEdit {
    pub fn new(old: &str, new: &str) -> TextEdit {
        let common = old.chars().zip(new.chars()).take_while(|(a, b)| a == b).count();
        TextEdit { delete_count: old.chars().count() - common, insert: new.chars().skip(common).collect() }
    }
}

/// Corrections of this many characters or fewer are made at once.
const NEAR_END: usize = 12;

/// Keeps live text calm: the model often changes an early word and changes it back 0.3 s later. A correction far
/// from the end waits until two updates in a row ask for it at the same place.
#[derive(Default, Clone)]
pub struct LiveText {
    shown: String,
    waiting_at: Option<usize>,
}

impl LiveText {
    pub fn shown(&self) -> &str {
        &self.shown
    }

    /// Returns the edit to make now, or `None` to leave the text as it is.
    pub fn update(&mut self, text: &str, is_final: bool) -> Option<TextEdit> {
        let edit = TextEdit::new(&self.shown, text);
        let place = self.shown.chars().count() - edit.delete_count;
        if !is_final && edit.delete_count > NEAR_END && self.waiting_at != Some(place) {
            self.waiting_at = Some(place);
            return None;
        }
        self.waiting_at = None;
        self.shown = text.to_owned();
        Some(edit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Applying the edits one after another, as the app does with Backspace, gives each text in turn.
    #[test]
    fn edits_turn_one_text_into_the_next() {
        let mut screen: Vec<char> = vec![];
        for text in ["Men", "Men bugun", "Men bugun ishga", "Men bu kun", "", "O'zbek", "Ўзбек"] {
            let edit = TextEdit::new(&screen.iter().collect::<String>(), text);
            screen.truncate(screen.len() - edit.delete_count);
            screen.extend(edit.insert.chars());
            assert_eq!(screen.iter().collect::<String>(), text);
        }
        assert_eq!(TextEdit::new("bugun ish", "bugun ishga").delete_count, 0);
    }

    #[test]
    fn far_corrections_wait_for_a_second_opinion() {
        let mut live = LiveText::default();
        let first = "Men bugun ishga bormayman";
        live.update(first, false);
        assert_eq!(live.update("Sen bugun ishga bormayman", false), None);
        // Changed back: nothing was retyped.
        assert_eq!(live.update(&format!("{first} dedi"), false).unwrap().delete_count, 0);
        assert_eq!(live.update("Sen bugun ishga", false), None);
        assert!(live.update("Sen bugun ishga bor", false).is_some());
        assert_eq!(live.shown(), "Sen bugun ishga bor");
        live.update("Yakuniy matn", true);
        assert_eq!(live.shown(), "Yakuniy matn");
    }
}
