//! Sends key events to the active app.

use ovoz_core::text_edit::TextEdit;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

/// Marks our own events, so the hook can tell them from the user's.
pub const OURS: usize = 0x4F56_4F5A;

const DOWN: KEYBD_EVENT_FLAGS = KEYBD_EVENT_FLAGS(0);
const UP: KEYBD_EVENT_FLAGS = KEYEVENTF_KEYUP;

fn event(key: VIRTUAL_KEY, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    let ki = KEYBDINPUT { wVk: key, wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: OURS };
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki } }
}

/// With its scan code, which some apps read instead of the key.
fn key(key: VIRTUAL_KEY, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    let scan = unsafe { MapVirtualKeyW(key.0 as u32, MAPVK_VK_TO_VSC_EX) };
    let extended = if scan & 0xFF00 == 0xE000 { KEYEVENTF_EXTENDEDKEY } else { DOWN };
    event(key, scan as u16 & 0xFF, flags | extended)
}

fn send(events: &[INPUT]) {
    if !events.is_empty() {
        unsafe { SendInput(events, size_of::<INPUT>() as i32) };
    }
}

pub fn press_down(keys: &[VIRTUAL_KEY]) {
    send(&keys.iter().map(|k| key(*k, DOWN)).collect::<Vec<_>>());
}

pub fn release(keys: &[VIRTUAL_KEY]) {
    send(&keys.iter().map(|k| key(*k, UP)).collect::<Vec<_>>());
}

pub fn paste() {
    send(&[key(VK_CONTROL, DOWN), key(VK_V, DOWN), key(VK_V, UP), key(VK_CONTROL, UP)]);
}

/// Sends the whole edit at once, so the user's own keys cannot get in between.
pub fn apply(edit: &TextEdit) {
    let mut events = vec![];
    for _ in 0..edit.delete_count {
        events.extend([key(VK_BACK, DOWN), key(VK_BACK, UP)]);
    }
    for unit in edit.insert.encode_utf16() {
        events.extend([DOWN, UP].map(|flags| event(VIRTUAL_KEY(0), unit, KEYEVENTF_UNICODE | flags)));
    }
    send(&events);
}
