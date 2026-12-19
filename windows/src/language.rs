/// A dictation language: the tinyasr model that knows it, its code in that model, and how it is written.
#[derive(Debug, PartialEq, Eq)]
pub struct Language {
    pub id: &'static str,
    pub code: &'static str,
    pub model: &'static str,
    pub title: &'static str,
    /// The model writes Uzbek Latin in the new alphabet (ş, ç, ö, ğ).
    keeps_new_uzbek_letters: bool,
}

const fn language(id: &'static str, code: &'static str, model: &'static str, title: &'static str) -> Language {
    Language { id, code, model, title, keeps_new_uzbek_letters: false }
}

pub static ALL: [Language; 6] = [
    language("uz-Latn", "uz-Latn", "uz", "O'zbekcha (o' g' sh ch)"),
    Language { keeps_new_uzbek_letters: true, ..language("uz-Latn-new", "uz-Latn", "uz", "Özbekça (ö ğ ş ç)") },
    language("uz-Latin-Russian", "uz-Latin-Russian", "uz", "O'zbekcha + ruscha aralash"),
    language("uz-Cyrl", "uz-Cyrl", "uz", "Ўзбекча (кирилл)"),
    language("ru", "ru", "en-ru-uk", "Русский"),
    language("en", "en", "en-ru-uk", "English"),
];

impl Language {
    pub fn by_id(id: &str) -> Option<&'static Language> {
        ALL.iter().find(|l| l.id == id)
    }

    /// Adapts the model's text to the chosen alphabet.
    pub fn written(&self, text: &str) -> String {
        if self.code.starts_with("uz-Lat") && !self.keeps_new_uzbek_letters {
            common_uzbek_latin(text)
        } else {
            text.to_owned()
        }
    }
}

/// Rewrites ş, ç, ö, ğ as the commonly used sh, ch, o', g'.
pub fn common_uzbek_latin(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let next_is_upper = chars.peek().is_some_and(|n| n.is_uppercase());
        match c {
            'ş' => out.push_str("sh"),
            'ç' => out.push_str("ch"),
            'ö' => out.push_str("o'"),
            'ğ' => out.push_str("g'"),
            'Ş' => out.push_str(if next_is_upper { "SH" } else { "Sh" }),
            'Ç' => out.push_str(if next_is_upper { "CH" } else { "Ch" }),
            'Ö' => out.push_str("O'"),
            'Ğ' => out.push_str("G'"),
            'ʼ' | 'ʻ' | '’' | '‘' => out.push('\''),
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_uzbek_letters() {
        assert_eq!(common_uzbek_latin("Şu yerda çang'ı, öz oğli"), "Shu yerda chang'ı, o'z og'li");
        assert_eq!(common_uzbek_latin("ŞAHAR AQŞ maʼno"), "SHAHAR AQSh ma'no");
    }

    #[test]
    fn new_alphabet_keeps_its_letters() {
        assert_eq!(Language::by_id("uz-Latn").unwrap().written("Özbekça söz"), "O'zbekcha so'z");
        assert_eq!(Language::by_id("uz-Latn-new").unwrap().written("Özbekça söz"), "Özbekça söz");
    }
}
