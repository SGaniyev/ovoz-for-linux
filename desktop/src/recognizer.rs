use crate::language::Language;
use std::path::Path;
use tinyasr::{DEFAULT_BEAM, Event, Files, Models, Session, Transcription, Word};
use unicode_normalization::UnicodeNormalization;

/// One loaded tinyasr model.
pub struct Recognizer {
    models: Models,
}

impl Recognizer {
    /// - `models_dir`: holds the uncompressed .tzf models and silero_vad.onnx.
    /// - `model`: model name without extension.
    pub fn load(models_dir: &Path, model: &str) -> Result<Recognizer, String> {
        let read = |name: &str| std::fs::read(models_dir.join(name)).map_err(|e| format!("{name}: {e}"));
        let (asr, vad) = (read(&format!("{model}.tzf"))?, read("silero_vad.onnx")?);
        let mut models = Models::load(Files { asr: &asr, vad: &vad })?;
        // Half of the logical processors is about the number of physical cores.
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get() / 2);
        models.set_threads(cores.clamp(1, 4));
        Ok(Recognizer { models })
    }

    /// Transcribes a finished recording (mono 16 kHz). Empty when there is no speech.
    pub fn transcribe(&self, samples: &[f32], language: &Language) -> String {
        if samples.is_empty() {
            return String::new();
        }
        let words: Vec<Word> = Transcription::new(&self.models, samples, &[language.code], DEFAULT_BEAM).flatten().collect();
        text_of(words.iter(), language)
    }

    pub fn live(&self, language: &'static Language) -> LiveSession<'_> {
        LiveSession {
            session: Session::new(&self.models, &[language.code], Default::default()),
            language,
            committed: vec![],
            open: vec![],
        }
    }
}

/// Recognizes speech while it is being spoken.
pub struct LiveSession<'m> {
    session: Session<'m>,
    language: &'static Language,
    committed: Vec<Word>,
    open: Vec<Word>,
}

impl LiveSession<'_> {
    /// Feeds mono 16 kHz audio.
    /// Returns the whole text so far if it may have changed. Its last words can still change.
    pub fn push(&mut self, samples: &[f32]) -> Option<String> {
        if samples.is_empty() {
            return None;
        }
        let events = self.session.push(samples);
        if !self.apply(events) {
            return None;
        }
        // The model ends every unfinished text with a full stop.
        let text = self.text();
        Some(if self.open.is_empty() { text } else { without_trailing_dots(text) })
    }

    /// Ends the audio and returns the final text.
    pub fn finish(mut self) -> String {
        let events = self.session.finish();
        self.apply(events);
        let text = self.text();
        // "..." marks speech cut off in mid-sentence, which is normal for dictation.
        if text.ends_with("...") { without_trailing_dots(text) } else { text }
    }

    fn apply(&mut self, events: Vec<Event>) -> bool {
        let mut changed = false;
        for event in events {
            match event {
                Event::Commit(words) => {
                    self.committed.extend(words);
                    self.open.clear();
                    changed = true;
                }
                Event::Partial { mut open, tail } => {
                    open.extend(tail);
                    self.open = open;
                    changed = true;
                }
                _ => {}
            }
        }
        changed
    }

    fn text(&self) -> String {
        text_of(self.committed.iter().chain(&self.open), self.language)
    }
}

fn text_of<'a>(words: impl Iterator<Item = &'a Word>, language: &Language) -> String {
    let mut text = String::new();
    for word in words {
        if !text.is_empty() && !word.join {
            text.push(' ');
        }
        text.push_str(&word.text);
    }
    language.written(&text.trim().nfc().collect::<String>())
}

fn without_trailing_dots(text: String) -> String {
    text.trim_end_matches(['.', '…']).to_owned()
}
