//! The Linux side of the app. Works on X11, and on Wayland with XWayland.
//!
//! On X11 the text is typed live, as on the other systems. Wayland lets no app type any text into another one, so
//! there it is shown on the screen while you speak, and pasted at the end.

mod clipboard;
mod focus;
mod hud;
mod input;
mod keyboard;
mod recorder;
pub mod settings;
mod tray;
mod window;

use super::{App, Choice, Event, MenuState, Timer};
use clipboard::Clipboard;
use evdev::KeyCode;
pub use focus::Element;
use focus::FocusReader;
use hud::Hud;
use keyboard::{VirtualKeyboard, XKeyboard};
use ovoz_core::delivery::Focus;
use ovoz_core::icon::Icon;
use ovoz_core::text_edit::TextEdit;
pub use recorder::Recorder;
use std::collections::HashMap;
use std::fs::{File, TryLockError};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};
use tray::Tray;
use window::ActiveWindow;

pub const START_AT_LOGIN: &str = "Kompyuter yonganda ishga tushsin";
const NO_PERMISSION: &str = "Klaviaturaga ruxsat yo'q: build.sh ni ishga tushiring, keyin tizimga qayta kiring";

pub struct Hotkey {
    pub id: &'static str,
    pub name: &'static str,
    key: KeyCode,
}

/// The keys that can start a dictation. Other apps see them too: the right Ctrl does nothing alone.
pub const HOTKEYS: &[Hotkey] = &[
    Hotkey { id: "rctrl", name: "O'ng Ctrl", key: KeyCode::KEY_RIGHTCTRL },
    Hotkey { id: "ralt", name: "O'ng Alt", key: KeyCode::KEY_RIGHTALT },
    Hotkey { id: "f9", name: "F9", key: KeyCode::KEY_F9 },
];

/// What wakes the main thread up.
enum Msg {
    App(Event),
    Choice(Choice),
}

static MESSAGES: OnceLock<Sender<Msg>> = OnceLock::new();

/// Sends a message to the main thread, from any thread.
fn send(message: Msg) {
    if let Some(messages) = MESSAGES.get() {
        _ = messages.send(message);
    }
}

/// Makes the main thread look for answers from the recognition thread.
pub fn wake() {
    send(Msg::App(Event::Replies));
}

enum Keyboard {
    X11(XKeyboard),
    /// `None` if this user may not make one.
    Wayland(Option<VirtualKeyboard>),
}

pub struct Platform {
    timers: HashMap<Timer, Instant>,
    hud: Option<Hud>,
    tray: Tray,
    focus: FocusReader,
    keyboard: Keyboard,
    clipboard: Clipboard,
    hotkey: KeyCode,
    quitting: bool,
}

impl Platform {
    fn new() -> Result<Platform, String> {
        let is_wayland = std::env::var_os("WAYLAND_DISPLAY").is_some_and(|name| !name.is_empty());
        let keyboard = if is_wayland {
            Keyboard::Wayland(VirtualKeyboard::new().ok())
        } else {
            Keyboard::X11(XKeyboard::new().map_err(|e| format!("X11: {e}"))?)
        };
        Ok(Platform {
            timers: HashMap::new(),
            hud: Hud::new(),
            tray: Tray::new(),
            focus: FocusReader::new(if is_wayland { None } else { ActiveWindow::new().ok() }),
            keyboard,
            clipboard: Clipboard::new().map_err(|e| e.to_string())?,
            hotkey: HOTKEYS[0].key,
            quitting: false,
        })
    }

    pub fn set_timer(&mut self, timer: Timer, ms: u32) {
        self.timers.insert(timer, Instant::now() + Duration::from_millis(ms.into()));
    }

    pub fn kill_timer(&mut self, timer: Timer) {
        self.timers.remove(&timer);
    }

    /// - `dot`: show the red recording mark.
    pub fn show(&mut self, text: &str, dot: bool) {
        match &self.hud {
            Some(hud) => hud.show(text, dot),
            None => eprintln!("{text}"),
        }
    }

    pub fn hide(&mut self) {
        if let Some(hud) = &self.hud {
            hud.hide();
        }
    }

    pub fn set_icon(&mut self, icon: Icon) {
        self.tray.set_icon(icon);
    }

    pub fn set_menu(&mut self, state: MenuState) {
        self.tray.set_menu(state);
    }

    pub fn set_hotkey(&mut self, index: usize) {
        self.hotkey = HOTKEYS[index].key;
        input::set_hotkey(self.hotkey);
    }

    pub fn watch_input(&mut self) -> Result<(), String> {
        let can_listen = input::start();
        let can_type = !matches!(self.keyboard, Keyboard::Wayland(None));
        if can_listen && can_type { Ok(()) } else { Err(NO_PERMISSION.into()) }
    }

    pub fn set_dictating(&mut self, on: bool) {
        input::set_dictating(on);
    }

    pub fn focus(&self) -> Focus<Element> {
        self.focus.current()
    }

    pub fn type_edit(&mut self, edit: &TextEdit) {
        if let Keyboard::X11(keyboard) = &mut self.keyboard
            && let Err(error) = keyboard.apply(edit, self.hotkey)
        {
            eprintln!("X11: {error}");
        }
    }

    pub fn can_paste(&self) -> bool {
        match &self.keyboard {
            Keyboard::X11(_) => true,
            // The next dictation may have begun: its key would turn Shift+Insert into something else.
            Keyboard::Wayland(keyboard) => keyboard.is_some() && !input::hotkey_down(),
        }
    }

    /// Pastes through the clipboard. Call `give_clipboard_back` some time later.
    pub fn paste(&mut self, text: &str) -> Result<(), String> {
        self.clipboard.lend(text).map_err(|e| e.to_string())?;
        match &mut self.keyboard {
            Keyboard::X11(keyboard) => keyboard.paste(self.hotkey).map_err(|e| e.to_string()),
            Keyboard::Wayland(Some(keyboard)) => {
                // The compositor passes the clipboard on to the apps first.
                std::thread::sleep(Duration::from_millis(50));
                keyboard.paste().map_err(|e| e.to_string())
            }
            Keyboard::Wayland(None) => Err(NO_PERMISSION.into()),
        }
    }

    pub fn give_clipboard_back(&mut self) {
        self.clipboard.give_back();
    }

    /// Leaves the text on the clipboard for the user to paste.
    pub fn copy(&mut self, text: &str) -> Result<(), String> {
        self.clipboard.copy(text).map_err(|e| e.to_string())
    }

    pub fn quit(&mut self) {
        self.quitting = true;
    }
}

/// Held while the app runs, so that there is only one.
fn lock() -> Result<Option<File>, String> {
    let dir = std::env::var_os("XDG_RUNTIME_DIR").map_or_else(std::env::temp_dir, PathBuf::from);
    let file = File::create(Path::new(&dir).join("ovoz.lock")).map_err(|e| e.to_string())?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(e)) => Err(e.to_string()),
    }
}

pub fn run() -> Result<(), String> {
    let Some(_only_one) = lock()? else {
        fail("Ovoz allaqachon ishlab turibdi");
        return Ok(());
    };
    let (messages, inbox) = channel();
    _ = MESSAGES.set(messages);
    let mut app = App::new(Platform::new()?);
    while !app.platform.quitting {
        let next = app.platform.timers.iter().min_by_key(|(_, at)| **at).map(|(timer, at)| (*timer, *at));
        let wait = next.map_or(Duration::from_secs(3600), |(_, at)| at.saturating_duration_since(Instant::now()));
        match (inbox.recv_timeout(wait), next) {
            (Ok(Msg::App(event)), _) => app.handle(event),
            (Ok(Msg::Choice(choice)), _) => app.choose(choice),
            (Err(RecvTimeoutError::Timeout), Some((timer, _))) => app.handle(Event::Timer(timer)),
            (Err(_), _) => {}
        }
    }
    Ok(())
}

/// Tells the user, who may have started the app without a terminal.
pub fn fail(message: &str) {
    eprintln!("{message}");
    _ = std::process::Command::new("notify-send").args(["Ovoz", message]).spawn();
}
