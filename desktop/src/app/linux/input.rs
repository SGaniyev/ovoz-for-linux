//! Watches all keyboards and mice through evdev, which works the same on X11 and Wayland. Only listens: the keys
//! still reach the other apps, so the default dictation key is one that does nothing alone.

use super::{Msg, send};
use crate::app::{Event, Input};
use evdev::{Device, EventSummary, KeyCode};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU16, Ordering::Relaxed};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

/// Our own virtual keyboard, which is not the user's.
pub const OWN_KEYBOARD: &str = "Ovoz virtual keyboard";
/// From here on the codes are of mice, pens, gamepads and the like.
const FIRST_BUTTON: u16 = 0x100;
/// How often to look for newly connected devices.
const RESCAN: Duration = Duration::from_secs(2);

static HOTKEY: AtomicU16 = AtomicU16::new(KeyCode::KEY_RIGHTCTRL.0);
static HOTKEY_DOWN: AtomicBool = AtomicBool::new(false);
static DICTATING: AtomicBool = AtomicBool::new(false);
static MODIFIERS_DOWN: LazyLock<Mutex<HashSet<KeyCode>>> = LazyLock::new(Mutex::default);
static START: LazyLock<Instant> = LazyLock::new(Instant::now);

pub fn set_hotkey(key: KeyCode) {
    HOTKEY.store(key.0, Relaxed);
    HOTKEY_DOWN.store(false, Relaxed);
}

/// Is the dictation key being held?
pub fn hotkey_down() -> bool {
    HOTKEY_DOWN.load(Relaxed)
}

/// While dictating, mouse clicks are reported.
pub fn set_dictating(on: bool) {
    DICTATING.store(on, Relaxed);
}

/// Returns false if there is no keyboard that this user may read.
pub fn start() -> bool {
    LazyLock::force(&START);
    let mut known = HashSet::new();
    let found = scan(&mut known);
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(RESCAN);
            scan(&mut known);
        }
    });
    found
}

/// Starts watching the devices that are not `known` yet. Returns true if a keyboard is among them.
fn scan(known: &mut HashSet<PathBuf>) -> bool {
    let paths: HashSet<PathBuf> = std::fs::read_dir("/dev/input")
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.file_name().is_some_and(|name| name.to_string_lossy().starts_with("event")))
        .collect();
    known.retain(|path| paths.contains(path));
    let mut found = false;
    for path in paths {
        // A device that cannot be opened may get its permissions a moment later.
        if !known.contains(&path)
            && let Ok(device) = Device::open(&path)
        {
            let has = |key| device.supported_keys().is_some_and(|keys| keys.contains(key));
            let is_keyboard = has(KeyCode::KEY_ENTER) && has(KeyCode::KEY_A);
            if (is_keyboard || has(KeyCode::BTN_LEFT)) && device.name() != Some(OWN_KEYBOARD) {
                found |= is_keyboard;
                std::thread::spawn(move || watch(device));
            }
            known.insert(path);
        }
    }
    found
}

/// Runs until the device is disconnected.
fn watch(mut device: Device) {
    while let Ok(events) = device.fetch_events() {
        for event in events {
            if let EventSummary::Key(_, key, value) = event.destructure() {
                match value {
                    0 => key_up(key),
                    1 => key_down(key),
                    _ => {} // the key repeats while it is held
                }
            }
        }
    }
    MODIFIERS_DOWN.lock().unwrap().clear();
    key_up(KeyCode(HOTKEY.load(Relaxed)));
}

fn report(input: Input) {
    send(Msg::App(Event::Input(input, START.elapsed().as_secs_f64())));
}

fn is_modifier(key: KeyCode) -> bool {
    matches!(
        key,
        KeyCode::KEY_LEFTCTRL
            | KeyCode::KEY_RIGHTCTRL
            | KeyCode::KEY_LEFTALT
            | KeyCode::KEY_RIGHTALT
            | KeyCode::KEY_LEFTSHIFT
            | KeyCode::KEY_RIGHTSHIFT
            | KeyCode::KEY_LEFTMETA
            | KeyCode::KEY_RIGHTMETA
    )
}

fn key_down(key: KeyCode) {
    if key.0 == HOTKEY.load(Relaxed) {
        if MODIFIERS_DOWN.lock().unwrap().is_empty() {
            HOTKEY_DOWN.store(true, Relaxed);
            report(Input::Press);
        }
    } else if is_modifier(key) {
        MODIFIERS_DOWN.lock().unwrap().insert(key);
        report(Input::Modifier);
    } else if key == KeyCode::KEY_ESC {
        report(Input::Escape);
    } else if (KeyCode::BTN_LEFT.0..=KeyCode::BTN_MIDDLE.0).contains(&key.0) {
        if DICTATING.load(Relaxed) {
            report(Input::Other);
        }
    } else if key.0 < FIRST_BUTTON {
        report(if key == KeyCode::KEY_CAPSLOCK { Input::Modifier } else { Input::Other });
    }
}

fn key_up(key: KeyCode) {
    if key.0 == HOTKEY.load(Relaxed) {
        if HOTKEY_DOWN.swap(false, Relaxed) {
            report(Input::Release);
        }
    } else {
        MODIFIERS_DOWN.lock().unwrap().remove(&key);
    }
}
