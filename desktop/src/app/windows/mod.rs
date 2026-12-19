//! The Windows side of the app: a hidden window whose messages drive everything.

mod clipboard;
mod focus;
mod hooks;
mod hud;
mod keyboard;
mod recorder;
pub mod settings;
mod tray;

use super::{App, Choice, Event, Input, MenuState, Timer};
pub use focus::Element;
use focus::FocusReader;
use hud::Hud;
use ovoz_core::delivery::Focus;
use ovoz_core::icon::Icon;
use ovoz_core::text_edit::TextEdit;
pub use recorder::Recorder;
use std::cell::RefCell;
use std::sync::atomic::{AtomicIsize, Ordering::Relaxed};
use tray::Tray;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook};
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
use windows::Win32::UI::Input::KeyboardAndMouse::{VIRTUAL_KEY, VK_F9, VK_RCONTROL, VK_RMENU};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, w};

const WM_INPUT_EVENT: u32 = WM_APP + 1;
const WM_WAKE: u32 = WM_APP + 2;
const WM_TRAY: u32 = WM_APP + 3;
const WM_FRONT_CHANGED: u32 = WM_APP + 4;
const WM_DESKTOP_CHANGED: u32 = WM_APP + 5;

pub const START_AT_LOGIN: &str = "Windows yonganda ishga tushsin";

pub struct Hotkey {
    pub id: &'static str,
    pub name: &'static str,
    key: VIRTUAL_KEY,
}

/// The keys that can start a dictation.
pub const HOTKEYS: &[Hotkey] = &[
    Hotkey { id: "ralt", name: "O'ng Alt", key: VK_RMENU },
    Hotkey { id: "rctrl", name: "O'ng Ctrl", key: VK_RCONTROL },
    Hotkey { id: "f9", name: "F9", key: VK_F9 },
];

const INPUTS: [Input; 5] = [Input::Press, Input::Release, Input::Escape, Input::Modifier, Input::Other];
const TIMERS: [Timer; 5] = [Timer::Hide, Timer::Show, Timer::Limit, Timer::Tail, Timer::Clipboard];

static WINDOW: AtomicIsize = AtomicIsize::new(0);

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// Posts a message to the main window, from any thread.
fn post(message: u32, wparam: usize, lparam: isize) {
    let window = HWND(WINDOW.load(Relaxed) as _);
    unsafe { _ = PostMessageW(window, message, WPARAM(wparam), LPARAM(lparam)) };
}

/// Makes the main thread look for answers from the recognition thread.
pub fn wake() {
    post(WM_WAKE, 0, 0);
}

pub struct Platform {
    window: HWND,
    hud: Hud,
    tray: Tray,
    focus: FocusReader,
    clipboard: Option<clipboard::Saved>,
}

impl Platform {
    /// Timers have the numbers 1, 2, ...
    pub fn set_timer(&mut self, timer: Timer, ms: u32) {
        unsafe { SetTimer(self.window, timer as usize + 1, ms, None) };
    }

    pub fn kill_timer(&mut self, timer: Timer) {
        unsafe { _ = KillTimer(self.window, timer as usize + 1) };
    }

    /// - `dot`: show the red recording mark.
    pub fn show(&mut self, text: &str, dot: bool) {
        self.hud.show(text, dot);
    }

    pub fn hide(&mut self) {
        self.hud.hide();
    }

    pub fn set_icon(&mut self, icon: Icon) {
        self.tray.set(icon);
    }

    /// The menu asks for its state when it opens.
    pub fn set_menu(&mut self, _state: MenuState) {}

    pub fn set_hotkey(&mut self, index: usize) {
        hooks::set_hotkey(HOTKEYS[index].key);
    }

    pub fn watch_input(&mut self) -> Result<(), String> {
        if hooks::start() { Ok(()) } else { Err("Xato: klaviaturani kuzatib bo'lmadi".into()) }
    }

    pub fn set_dictating(&mut self, on: bool) {
        hooks::set_dictating(on);
    }

    pub fn focus(&self) -> Focus<Element> {
        self.focus.current()
    }

    pub fn type_edit(&mut self, edit: &TextEdit) {
        keyboard::apply(edit);
    }

    pub fn can_paste(&self) -> bool {
        true
    }

    /// Pastes through the clipboard. Call `give_clipboard_back` some time later.
    pub fn paste(&mut self, text: &str) -> Result<(), String> {
        let saved = clipboard::lend(self.window, text, self.clipboard.take()).map_err(|e| e.message())?;
        self.clipboard = Some(saved);
        keyboard::paste();
        Ok(())
    }

    pub fn give_clipboard_back(&mut self) {
        if let Some(saved) = self.clipboard.take() {
            saved.give_back(self.window);
        }
    }

    /// Leaves the text on the clipboard for the user to paste.
    pub fn copy(&mut self, text: &str) -> Result<(), String> {
        clipboard::copy(self.window, text).map_err(|e| e.message())
    }

    pub fn quit(&mut self) {
        self.tray.remove();
        unsafe { PostQuitMessage(0) };
    }
}

fn open_menu(window: HWND) {
    let state = APP.with_borrow_mut(|app| {
        app.as_mut().map(|app| {
            app.interrupt();
            app.menu()
        })
    });
    // Not while the app is borrowed: the menu handles our messages until it closes.
    if let Some(choice) = state.and_then(|state| tray::ask(window, state)) {
        APP.with_borrow_mut(|app| app.as_mut().unwrap().choose(choice));
    }
}

fn handle(app: &mut App, message: u32, wparam: usize, lparam: isize) {
    match message {
        WM_INPUT_EVENT => app.handle(Event::Input(INPUTS[wparam], lparam as u32 as f64 / 1000.0)),
        WM_WAKE => app.handle(Event::Replies),
        WM_TIMER => {
            if let Some(timer) = TIMERS.get(wparam.wrapping_sub(1)) {
                app.handle(Event::Timer(*timer));
            }
        }
        WM_FRONT_CHANGED => app.handle(Event::FrontChanged),
        WM_DESKTOP_CHANGED => {
            hooks::forget();
            app.handle(Event::DesktopChanged);
        }
        WM_SETTINGCHANGE => app.platform.tray.refresh(),
        _ => app.platform.tray.add(), // Explorer has restarted
    }
}

unsafe extern "system" fn window_proc(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    thread_local! {
        static TASKBAR_CREATED: u32 = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
    }
    match message {
        WM_TRAY => {
            if matches!(lparam.0 as u32, WM_LBUTTONUP | WM_RBUTTONUP) {
                open_menu(window);
            }
        }
        // Closed from outside, as by `taskkill`.
        WM_CLOSE => APP.with_borrow_mut(|app| app.as_mut().unwrap().choose(Choice::Quit)),
        _ if matches!(message, WM_INPUT_EVENT | WM_WAKE | WM_TIMER | WM_FRONT_CHANGED | WM_DESKTOP_CHANGED | WM_SETTINGCHANGE)
            || message == TASKBAR_CREATED.with(|m| *m) =>
        {
            APP.with(|app| match app.try_borrow_mut() {
                Ok(mut app) => {
                    if let Some(app) = app.as_mut() {
                        handle(app, message, wparam.0, lparam.0);
                    }
                }
                // Sent by Windows in the middle of other work: do it afterwards.
                Err(_) => post(message, wparam.0, lparam.0),
            });
        }
        _ => return unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
    LRESULT(0)
}

unsafe extern "system" fn on_window_event(_: HWINEVENTHOOK, event: u32, _: HWND, _: i32, _: i32, _: u32, _: u32) {
    post(if event == EVENT_SYSTEM_FOREGROUND { WM_FRONT_CHANGED } else { WM_DESKTOP_CHANGED }, 0, 0);
}

pub fn run() -> Result<(), String> {
    run_window().map_err(|e| e.message())
}

fn run_window() -> windows::core::Result<()> {
    unsafe {
        _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _only_one = CreateMutexW(None, true, w!("Local\\OvozDictation"))?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let text = w!("Ovoz allaqachon ishlab turibdi: soat yonidagi belgiga qarang.");
            MessageBoxW(None, text, w!("Ovoz"), MB_ICONINFORMATION);
            return Ok(());
        }
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let module: HINSTANCE = GetModuleHandleW(None)?.into();
        let class = WNDCLASSW { lpfnWndProc: Some(window_proc), hInstance: module, lpszClassName: w!("Ovoz"), ..Default::default() };
        RegisterClassW(&class);
        // Hidden, but not a message-only window: those do not hear that Explorer restarted.
        let window = CreateWindowExW(WS_EX_TOOLWINDOW, w!("Ovoz"), w!("Ovoz"), WS_POPUP, 0, 0, 0, 0, None, None, module, None)?;
        WINDOW.store(window.0 as isize, Relaxed);
        let platform =
            Platform { window, hud: Hud::new()?, tray: Tray::new(window), focus: FocusReader::new(), clipboard: None };
        let app = App::new(platform);
        APP.with_borrow_mut(|slot| *slot = Some(app));
        for event in [EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_DESKTOPSWITCH] {
            SetWinEventHook(event, event, None, Some(on_window_event), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
        }
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            DispatchMessageW(&message);
        }
    }
    Ok(())
}

pub fn fail(message: &str) {
    unsafe { MessageBoxW(None, &HSTRING::from(message), w!("Ovoz"), MB_ICONERROR) };
}
