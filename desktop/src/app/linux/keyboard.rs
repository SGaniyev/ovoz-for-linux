//! Sends key events to the active app.

use super::input::{self, OWN_KEYBOARD};
use evdev::uinput::VirtualDevice;
use evdev::{AttributeSet, EventType, InputEvent, KeyCode};
use ovoz_core::text_edit::TextEdit;
use std::collections::HashSet;
use std::time::Duration;
use x11rb::connection::Connection;
use x11rb::errors::ReplyError;
use x11rb::protocol::xkb::{self, ConnectionExt as _};
use x11rb::protocol::xproto::{ConnectionExt as _, KEY_PRESS_EVENT, KEY_RELEASE_EVENT, ModMask};
use x11rb::protocol::xtest::ConnectionExt as _;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

const NO_SYMBOL: u32 = 0;
const BACKSPACE: u32 = 0xFF08;
const INSERT: u32 = 0xFF63;
const SHIFT: u32 = 0xFFE1;
/// X numbers the keys of evdev from 8.
const EVDEV_OFFSET: u16 = 8;
/// Time for the apps to read the keys sent, before one of those keys gets another meaning.
const SETTLE: Duration = Duration::from_millis(60);

/// Types any text on X11. Letters that the current layout lacks are put on unused keys for a while.
pub struct XKeyboard {
    connection: RustConnection,
    first_key: u8,
    key_count: u8,
    /// The unused keys that we gave a letter, the longest unused first.
    borrowed: Vec<u8>,
}

/// The current layout.
struct Layout {
    symbols: Vec<u32>,
    per_key: usize,
    group: usize,
    caps_lock: bool,
}

/// The X name of a character.
fn symbol_of(c: char) -> u32 {
    match c as u32 {
        code @ (0x20..=0x7E | 0xA0..=0xFF) => code,
        code => 0x0100_0000 | code,
    }
}

impl XKeyboard {
    pub fn new() -> Result<XKeyboard, Box<dyn std::error::Error>> {
        let (connection, _) = x11rb::connect(None)?;
        connection.xtest_get_version(2, 2)?.reply()?;
        connection.xkb_use_extension(1, 0)?.reply()?;
        let (first_key, last_key) = (connection.setup().min_keycode, connection.setup().max_keycode);
        Ok(XKeyboard { connection, first_key, key_count: last_key - first_key + 1, borrowed: vec![] })
    }

    fn layout(&self) -> Result<Layout, ReplyError> {
        let map = self.connection.get_keyboard_mapping(self.first_key, self.key_count)?;
        let state = self.connection.xkb_get_state(u16::from(xkb::ID::USE_CORE_KBD))?.reply()?;
        let map = map.reply()?;
        Ok(Layout {
            symbols: map.keysyms,
            per_key: map.keysyms_per_keycode as usize,
            group: u8::from(state.group) as usize,
            caps_lock: u16::from(state.locked_mods) & u16::from(ModMask::LOCK) != 0,
        })
    }

    /// The key that has this symbol anywhere.
    fn key_of(&self, layout: &Layout, symbol: u32) -> Option<u8> {
        let at = layout.symbols.iter().position(|s| *s == symbol)?;
        Some(self.first_key + (at / layout.per_key) as u8)
    }

    /// The key and the state of Shift that give this character.
    fn find(&self, layout: &Layout, c: char) -> Option<(u8, bool)> {
        let symbol = symbol_of(c);
        for (i, symbols) in layout.symbols.chunks(layout.per_key).enumerate() {
            let key = self.first_key + i as u8;
            if self.borrowed.contains(&key) {
                if symbols[0] == symbol {
                    return Some((key, false));
                }
            } else if layout.group < 2 {
                // The symbols of the first two groups come in pairs: without and with Shift.
                let level = symbols.iter().skip(layout.group * 2).take(2).position(|s| *s == symbol);
                if let Some(level) = level {
                    let turned = layout.caps_lock && c.is_alphabetic();
                    return Some((key, (level == 1) != turned));
                }
            }
        }
        None
    }

    fn set_symbol(&self, layout: &mut Layout, key: u8, symbol: u32) -> Result<(), ReplyError> {
        // The same in every group and level, so no modifier changes it.
        let symbols = vec![symbol; layout.per_key];
        self.connection.change_keyboard_mapping(1, key, layout.per_key as u8, &symbols)?.check()?;
        let at = (key - self.first_key) as usize * layout.per_key;
        layout.symbols[at..at + layout.per_key].copy_from_slice(&symbols);
        Ok(())
    }

    /// Gives the missing characters keys. Returns false if there are more of them than unused keys.
    fn borrow_keys(&mut self, layout: &mut Layout, text: &[char]) -> Result<bool, ReplyError> {
        let needed: HashSet<char> = text.iter().copied().collect();
        let missing: Vec<char> = needed.iter().copied().filter(|c| self.find(layout, *c).is_none()).collect();
        if missing.is_empty() {
            return Ok(true);
        }
        let in_use: HashSet<u8> = needed.iter().filter_map(|c| self.find(layout, *c)).map(|(key, _)| key).collect();
        let unused = layout.symbols.chunks(layout.per_key).enumerate();
        let unused = unused.filter(|(_, symbols)| symbols.iter().all(|s| *s == NO_SYMBOL)).map(|(i, _)| self.first_key + i as u8);
        let mut free: Vec<u8> = unused.collect();
        let fresh = free.len();
        let again: Vec<u8> = self.borrowed.iter().copied().filter(|key| !in_use.contains(key) && !free.contains(key)).collect();
        free.extend(again);
        if missing.len() > free.len() {
            return Ok(false);
        }
        if missing.len() > fresh {
            std::thread::sleep(SETTLE);
        }
        for (c, key) in missing.into_iter().zip(free) {
            self.set_symbol(layout, key, symbol_of(c))?;
            self.borrowed.retain(|k| *k != key);
            self.borrowed.push(key);
        }
        self.connection.sync()?;
        Ok(true)
    }

    fn press(&self, key: u8, down: bool) -> Result<(), ReplyError> {
        let kind = if down { KEY_PRESS_EVENT } else { KEY_RELEASE_EVENT };
        self.connection.xtest_fake_input(kind, key, 0, x11rb::NONE, 0, 0, 0)?;
        Ok(())
    }

    fn tap(&self, key: u8) -> Result<(), ReplyError> {
        self.press(key, true)?;
        self.press(key, false)
    }

    /// The apps must not believe that the dictation key is held: Ctrl+Backspace deletes a whole word.
    fn let_go(&self, hotkey: KeyCode) -> Result<(), ReplyError> {
        if input::hotkey_down() {
            self.press((hotkey.0 + EVDEV_OFFSET) as u8, false)?;
        }
        Ok(())
    }

    pub fn apply(&mut self, edit: &TextEdit, hotkey: KeyCode) -> Result<(), ReplyError> {
        let mut layout = self.layout()?;
        self.let_go(hotkey)?;
        if edit.delete_count > 0
            && let Some(key) = self.key_of(&layout, BACKSPACE)
        {
            for _ in 0..edit.delete_count {
                self.tap(key)?;
            }
        }
        self.type_text(&mut layout, &edit.insert.chars().collect::<Vec<_>>())
    }

    fn type_text(&mut self, layout: &mut Layout, text: &[char]) -> Result<(), ReplyError> {
        if text.len() > 1 && !self.borrow_keys(layout, text)? {
            let (first, second) = text.split_at(text.len() / 2);
            self.type_text(layout, first)?;
            return self.type_text(layout, second);
        }
        self.borrow_keys(layout, text)?;
        let shift = self.key_of(layout, SHIFT);
        for c in text {
            match (self.find(layout, *c), shift) {
                (Some((key, true)), Some(shift)) => {
                    self.press(shift, true)?;
                    self.tap(key)?;
                    self.press(shift, false)?;
                }
                (Some((key, _)), _) => self.tap(key)?,
                (None, _) => {}
            }
        }
        self.connection.sync()
    }

    pub fn paste(&self, hotkey: KeyCode) -> Result<(), ReplyError> {
        let layout = self.layout()?;
        self.let_go(hotkey)?;
        if let (Some(shift), Some(insert)) = (self.key_of(&layout, SHIFT), self.key_of(&layout, INSERT)) {
            self.press(shift, true)?;
            self.tap(insert)?;
            self.press(shift, false)?;
        }
        self.connection.sync()
    }
}

impl Drop for XKeyboard {
    fn drop(&mut self) {
        if let Ok(mut layout) = self.layout() {
            for key in std::mem::take(&mut self.borrowed) {
                _ = self.set_symbol(&mut layout, key, NO_SYMBOL);
            }
        }
    }
}

/// A keyboard that Linux itself believes in. The only way to send keys to any Wayland app.
pub struct VirtualKeyboard(VirtualDevice);

impl VirtualKeyboard {
    pub fn new() -> std::io::Result<VirtualKeyboard> {
        let keys: AttributeSet<KeyCode> = [KeyCode::KEY_LEFTSHIFT, KeyCode::KEY_INSERT].into_iter().collect();
        Ok(VirtualKeyboard(VirtualDevice::builder()?.name(OWN_KEYBOARD).with_keys(&keys)?.build()?))
    }

    /// Shift+Insert: unlike Ctrl+V, it pastes in terminals too.
    pub fn paste(&mut self) -> std::io::Result<()> {
        let (shift, insert) = (KeyCode::KEY_LEFTSHIFT, KeyCode::KEY_INSERT);
        for (key, value) in [(shift, 1), (insert, 1), (insert, 0), (shift, 0)] {
            self.0.emit(&[InputEvent::new(EventType::KEY.0, key.0, value)])?;
            std::thread::sleep(Duration::from_millis(5));
        }
        Ok(())
    }
}
