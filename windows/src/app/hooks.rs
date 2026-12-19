//! Watches the keyboard and the mouse, on a thread of its own: Windows drops hooks that answer slowly.
//!
//! The dictation key is hidden from other apps. Otherwise Alt would open their menus, and the text would be typed
//! while they believe that Alt or Ctrl is down. If another key is pressed while it is held, both are passed on, so
//! shortcuts with it keep working.

use super::keyboard::{self, OURS};
use super::{WM_INPUT_EVENT, post};
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU32, Ordering::Relaxed};
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// What `WM_INPUT_EVENT` reports in its WPARAM. The LPARAM is the time in milliseconds.
pub const PRESS: usize = 0;
pub const RELEASE: usize = 1;
pub const ESCAPE: usize = 2;
pub const MODIFIER: usize = 3;
pub const OTHER: usize = 4;

const WM_WATCH_MOUSE: u32 = WM_APP + 1;
/// A held key repeats every few dozen ms. After a longer silence its release was lost.
const LOST_RELEASE_MS: u32 = 1500;
/// The left Ctrl that Windows itself sends before the right Alt on layouts with AltGr.
const ALTGR_CTRL: u32 = 0x21D;

static HOTKEY: AtomicU16 = AtomicU16::new(VK_RMENU.0);
static THREAD: AtomicU32 = AtomicU32::new(0);
static DICTATING: AtomicBool = AtomicBool::new(false);

/// The dictation key is down and no other app knows it.
static HELD: AtomicBool = AtomicBool::new(false);
static LAST_SEEN: AtomicU32 = AtomicU32::new(0);
/// The dictation key is down as an ordinary key.
static PASSED: AtomicBool = AtomicBool::new(false);

const MODIFIERS: [VIRTUAL_KEY; 8] =
    [VK_LCONTROL, VK_RCONTROL, VK_LMENU, VK_RMENU, VK_LSHIFT, VK_RSHIFT, VK_LWIN, VK_RWIN];
/// The modifiers the user really holds, one bit each.
static MODIFIERS_DOWN: AtomicU32 = AtomicU32::new(0);

pub fn set_hotkey(key: VIRTUAL_KEY) {
    HOTKEY.store(key.0, Relaxed);
    forget();
}

/// Forgets the held key: its release went to another desktop.
pub fn forget() {
    HELD.store(false, Relaxed);
    PASSED.store(false, Relaxed);
}

/// While dictating, Esc is kept from other apps and mouse clicks are reported.
pub fn set_dictating(on: bool) {
    if DICTATING.swap(on, Relaxed) != on {
        unsafe { _ = PostThreadMessageW(THREAD.load(Relaxed), WM_WATCH_MOUSE, WPARAM(on as usize), LPARAM(0)) };
    }
}

/// Returns false if Windows refuses the keyboard hook.
pub fn start() -> bool {
    let (tell, told) = std::sync::mpsc::channel();
    std::thread::spawn(move || unsafe {
        let module = GetModuleHandleW(None).unwrap();
        let mut message = MSG::default();
        // Creates the message queue before anyone posts to it.
        _ = PeekMessageW(&mut message, None, 0, 0, PM_NOREMOVE);
        THREAD.store(GetCurrentThreadId(), Relaxed);
        let keyboard = SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), module, 0);
        _ = tell.send(keyboard.is_ok());
        let mut mouse: Option<HHOOK> = None;
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            if message.message == WM_WATCH_MOUSE {
                // Only while needed: the hook sees every mouse movement.
                if let Some(hook) = mouse.take() {
                    _ = UnhookWindowsHookEx(hook);
                }
                if message.wParam.0 != 0 {
                    mouse = SetWindowsHookExW(WH_MOUSE_LL, Some(on_mouse), module, 0).ok();
                }
            }
        }
    });
    told.recv().unwrap_or(false)
}

fn track_modifier(vk: VIRTUAL_KEY, down: bool) {
    if let Some(i) = MODIFIERS.iter().position(|m| *m == vk) {
        if down {
            MODIFIERS_DOWN.fetch_or(1 << i, Relaxed);
        } else {
            MODIFIERS_DOWN.fetch_and(!(1 << i), Relaxed);
        }
    }
}

/// The modifiers, other than the dictation key, that Windows believes to be down. `held`: does the user hold them?
/// Windows may miss a release: the Ctrl of AltGr stays down if the layout changes while AltGr is held.
fn modifiers_down(hotkey: u16, held: bool) -> impl Iterator<Item = VIRTUAL_KEY> {
    let tracked = MODIFIERS_DOWN.load(Relaxed);
    MODIFIERS.into_iter().enumerate().filter_map(move |(i, key)| {
        let is_down = key.0 != hotkey && unsafe { GetAsyncKeyState(key.0 as i32) } < 0;
        (is_down && (tracked >> i & 1 != 0) == held).then_some(key)
    })
}

fn other_modifier_down(hotkey: u16) -> bool {
    modifiers_down(hotkey, true).next().is_some()
}

fn report(what: usize, time: u32) {
    post(WM_INPUT_EVENT, what, time as isize);
}

unsafe extern "system" fn on_key(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let key = unsafe { *(lparam.0 as *const KBDLLHOOKSTRUCT) };
        let down = matches!(wparam.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
        if key.dwExtraInfo != OURS && hide(&key, down) {
            return LRESULT(1);
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

/// Returns true if other apps must not see this key event.
fn hide(key: &KBDLLHOOKSTRUCT, down: bool) -> bool {
    let hotkey = HOTKEY.load(Relaxed);
    let vk = VIRTUAL_KEY(key.vkCode as u16);
    if key.scanCode == ALTGR_CTRL && hotkey == VK_RMENU.0 {
        return !PASSED.load(Relaxed) && (HELD.load(Relaxed) || !other_modifier_down(hotkey));
    }
    track_modifier(vk, down);
    if vk.0 == hotkey {
        return if down { hotkey_down(key.time, hotkey) } else { hotkey_up(key.time) };
    }
    if !down {
        return false;
    }
    if vk == VK_ESCAPE {
        report(ESCAPE, key.time);
        return HELD.load(Relaxed) || DICTATING.load(Relaxed);
    }
    let is_modifier = matches!(
        vk,
        VK_LCONTROL | VK_RCONTROL | VK_LMENU | VK_RMENU | VK_LSHIFT | VK_RSHIFT | VK_LWIN | VK_RWIN | VK_CAPITAL
    );
    report(if is_modifier { MODIFIER } else { OTHER }, key.time);
    if HELD.swap(false, Relaxed) {
        // A shortcut such as Alt+Tab: let the apps see both keys, in their order.
        PASSED.store(true, Relaxed);
        keyboard::press_down(&[VIRTUAL_KEY(hotkey), vk]);
        return true;
    }
    false
}

fn hotkey_down(time: u32, hotkey: u16) -> bool {
    let silence = time.wrapping_sub(LAST_SEEN.swap(time, Relaxed));
    if PASSED.load(Relaxed) && silence < LOST_RELEASE_MS {
        return false;
    }
    if HELD.load(Relaxed) {
        if silence < LOST_RELEASE_MS {
            return true; // the key repeats while it is held
        }
        report(RELEASE, time);
    }
    let passed = other_modifier_down(hotkey);
    PASSED.store(passed, Relaxed);
    HELD.store(!passed, Relaxed);
    if !passed {
        // A stuck Ctrl would turn our Backspace into "delete the word".
        keyboard::release(&modifiers_down(hotkey, false).collect::<Vec<_>>());
        report(PRESS, time);
    }
    !passed
}

fn hotkey_up(time: u32) -> bool {
    if PASSED.swap(false, Relaxed) {
        return false;
    }
    let held = HELD.swap(false, Relaxed);
    if held {
        report(RELEASE, time);
    }
    held
}

unsafe extern "system" fn on_mouse(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && matches!(wparam.0 as u32, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN) {
        let click = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
        report(OTHER, click.time);
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}
