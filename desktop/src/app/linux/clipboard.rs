//! Puts text on the clipboard: for the user to paste, or to paste it and give the old contents back.
//!
//! Linux has two clipboards: the usual one, and the "primary" one of selected text. Shift+Insert pastes the first in
//! most apps and the second in terminals, so a text to paste goes to both.

use arboard::{Clear, ClearExtLinux, Error, Get, GetExtLinux, ImageData, LinuxClipboardKind, Set, SetExtLinux};
use std::path::PathBuf;

const USUAL: LinuxClipboardKind = LinuxClipboardKind::Clipboard;
const PRIMARY: LinuxClipboardKind = LinuxClipboardKind::Primary;

enum Contents {
    Files(Vec<PathBuf>),
    Image(ImageData<'static>),
    Html { html: String, text: String },
    Text(String),
    Nothing,
}

struct Saved {
    usual: Contents,
    primary: Contents,
    /// Our text, on the clipboard meanwhile.
    ours: String,
}

pub struct Clipboard {
    clipboard: arboard::Clipboard,
    saved: Option<Saved>,
}

impl Clipboard {
    pub fn new() -> Result<Clipboard, Error> {
        Ok(Clipboard { clipboard: arboard::Clipboard::new()?, saved: None })
    }

    fn get(&mut self, kind: LinuxClipboardKind) -> Get<'_> {
        self.clipboard.get().clipboard(kind)
    }

    fn set(&mut self, kind: LinuxClipboardKind) -> Set<'_> {
        self.clipboard.set().clipboard(kind)
    }

    fn clear(&mut self, kind: LinuxClipboardKind) -> Result<(), Error> {
        let clear: Clear<'_> = self.clipboard.clear_with();
        clear.clipboard(kind)
    }

    fn read(&mut self) -> Contents {
        if let Ok(files) = self.get(USUAL).file_list() {
            return Contents::Files(files);
        }
        match (self.get(USUAL).text(), self.get(USUAL).html()) {
            (Ok(text), Ok(html)) => Contents::Html { html, text },
            (Ok(text), _) => Contents::Text(text),
            _ => self.get(USUAL).image().map_or(Contents::Nothing, Contents::Image),
        }
    }

    fn write(&mut self, kind: LinuxClipboardKind, contents: Contents) -> Result<(), Error> {
        match contents {
            Contents::Files(files) => self.set(kind).file_list(&files),
            Contents::Image(image) => self.set(kind).image(image),
            Contents::Html { html, text } => self.set(kind).html(html, Some(text)),
            Contents::Text(text) => self.set(kind).text(text),
            Contents::Nothing => self.clear(kind),
        }
    }

    /// Leaves the text on the clipboard for the user to paste.
    pub fn copy(&mut self, text: &str) -> Result<(), Error> {
        self.saved = None;
        self.set(USUAL).text(text)
    }

    /// Puts the text on both clipboards for a moment.
    pub fn lend(&mut self, text: &str) -> Result<(), Error> {
        let saved = match self.saved.take() {
            // A previous text of ours, whose predecessor was not given back yet.
            Some(saved) if self.get(USUAL).text().is_ok_and(|now| now == saved.ours) => saved,
            _ => Saved {
                usual: self.read(),
                primary: self.get(PRIMARY).text().map_or(Contents::Nothing, Contents::Text),
                ours: String::new(),
            },
        };
        self.set(USUAL).exclude_from_history().text(text)?;
        // Some desktops have no such clipboard.
        _ = self.set(PRIMARY).text(text);
        self.saved = Some(Saved { ours: text.to_owned(), ..saved });
        Ok(())
    }

    /// Puts the old contents back, unless something newer was copied.
    pub fn give_back(&mut self) {
        if let Some(saved) = self.saved.take()
            && self.get(USUAL).text().is_ok_and(|now| now == saved.ours)
        {
            _ = self.write(USUAL, saved.usual);
            _ = self.write(PRIMARY, saved.primary);
        }
    }
}
