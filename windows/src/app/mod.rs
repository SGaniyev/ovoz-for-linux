//! The tray app: turns the dictation key into recordings, and their text into typing.

mod clipboard;
mod focus;
mod hooks;
mod hud;
mod keyboard;
mod recorder;
mod settings;
mod tray;
mod worker;

use focus::{Element, FocusReader};
use hud::Hud;
use ovoz_core::delivery::{End, Focus, LiveDelivery, Step};
use ovoz_core::hotkey::{Action, HotkeyLogic, TAP_SECONDS};
use ovoz_core::icon::Icon;
use ovoz_core::language::{self, Language};
use recorder::Recorder;
use std::cell::RefCell;
use std::sync::atomic::{AtomicIsize, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, Sender};
use tray::{Choice, Tray};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook};
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, Result, w};
use worker::{Job, Replies, Reply};

const WM_INPUT_EVENT: u32 = WM_APP + 1;
const WM_WAKE: u32 = WM_APP + 2;
const WM_TRAY: u32 = WM_APP + 3;
/// Another window came to the front.
const WM_FRONT_CHANGED: u32 = WM_APP + 4;
/// The screen was locked, or a permission question covers it: key releases are lost.
const WM_DESKTOP_CHANGED: u32 = WM_APP + 5;

const TIMER_HIDE: usize = 1;
/// The press is too long to be a tap, or is a double tap: show that it records.
const TIMER_SHOW: usize = 2;
const TIMER_LIMIT: usize = 3;
const TIMER_TAIL: usize = 4;
const TIMER_CLIPBOARD: usize = 5;

const MAX_RECORDING_MS: u32 = 300_000;
/// Audio still in the microphone buffers when the key is released.
const TAIL_MS: u32 = 150;
/// The target app reads the clipboard some time after Ctrl+V.
const CLIPBOARD_MS: u32 = 700;
const PREVIEW_CHARS: usize = 70;

static WINDOW: AtomicIsize = AtomicIsize::new(0);

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// Posts a message to the main window, from any thread.
fn post(message: u32, wparam: usize, lparam: isize) {
    let window = HWND(WINDOW.load(Relaxed) as _);
    unsafe { _ = PostMessageW(window, message, WPARAM(wparam), LPARAM(lparam)) };
}

struct Dictation {
    id: u32,
    /// `None`: the text is typed after speaking.
    delivery: Option<LiveDelivery<Element>>,
}

impl Dictation {
    fn is_typing(&self) -> bool {
        self.delivery.as_ref().is_some_and(|d| d.is_typing())
    }
}

struct App {
    window: HWND,
    hud: Hud,
    tray: Tray,
    focus: FocusReader,
    jobs: Sender<Job>,
    replies: Replies,
    inbox: Receiver<Reply>,
    hotkey: HotkeyLogic,
    language: &'static Language,
    live_mode: bool,
    hotkey_index: usize,
    last_id: u32,
    /// Being recorded.
    current: Option<(Dictation, Recorder)>,
    /// The key was released, the last audio is still coming.
    stopping: bool,
    /// Recorded, their last words still to come.
    finishing: Vec<Dictation>,
    clipboard: Option<clipboard::Saved>,
}

impl App {
    fn new(window: HWND) -> Result<App> {
        let models = std::env::current_exe().unwrap_or_default().with_file_name("Models");
        let (jobs, replies, inbox) = worker::start(models);
        let saved_key = settings::get("hotkey");
        let app = App {
            window,
            hud: Hud::new()?,
            tray: Tray::new(window),
            focus: FocusReader::new(),
            jobs,
            replies,
            inbox,
            hotkey: HotkeyLogic::default(),
            language: settings::get("language").and_then(|id| Language::by_id(&id)).unwrap_or(&language::ALL[0]),
            live_mode: settings::get("typeAfterSpeaking").is_none_or(|v| v != "1"),
            hotkey_index: settings::HOTKEYS.iter().position(|h| Some(h.0) == saved_key.as_deref()).unwrap_or(0),
            last_id: 0,
            current: None,
            stopping: false,
            finishing: vec![],
            clipboard: None,
        };
        let (_, key, name) = settings::HOTKEYS[app.hotkey_index];
        hooks::set_hotkey(key);
        _ = app.jobs.send(Job::Preload(app.language));
        if hooks::start() {
            app.show(&format!("Ovoz tayyor: {name} ni bosib turib gapiring"), 3000);
        } else {
            app.show("Xato: klaviaturani kuzatib bo'lmadi", 6000);
        }
        Ok(app)
    }

    // Screen

    fn set_timer(&self, timer: usize, ms: u32) {
        unsafe { SetTimer(self.window, timer, ms, None) };
    }

    fn kill_timer(&self, timer: usize) {
        unsafe { _ = KillTimer(self.window, timer) };
    }

    /// Shows a message for some time.
    fn show(&self, text: &str, ms: u32) {
        self.show_for_now(text, false);
        self.set_timer(TIMER_HIDE, ms);
    }

    /// Shows a message until the next one.
    fn show_for_now(&self, text: &str, dot: bool) {
        self.kill_timer(TIMER_HIDE);
        self.hud.show(text, dot);
    }

    fn hide(&self) {
        self.kill_timer(TIMER_HIDE);
        self.hud.hide();
    }

    /// Call after every change of `current` or `finishing`.
    fn update_hooks(&self) {
        hooks::set_dictating(self.current.is_some() || !self.finishing.is_empty());
    }

    // Hotkey

    fn input(&mut self, what: usize, time: u32) {
        let seconds = time as f64 / 1000.0;
        let action = match what {
            hooks::PRESS => self.hotkey.press(seconds),
            hooks::RELEASE => self.hotkey.release(seconds),
            _ => self.hotkey.other_input(what == hooks::ESCAPE),
        };
        match action {
            Action::None => {}
            Action::Start => self.start(),
            Action::Stop => self.stop(),
            Action::Cancel => self.abandon(),
        }
        if matches!(what, hooks::ESCAPE | hooks::OTHER) {
            self.interrupt();
        }
    }

    fn abandon(&mut self) {
        if let Some((_, recorder)) = self.current.take() {
            recorder.stop();
            _ = self.jobs.send(Job::Abort);
        }
        self.stopping = false;
        for timer in [TIMER_SHOW, TIMER_LIMIT, TIMER_TAIL] {
            self.kill_timer(timer);
        }
        self.update_hooks();
        self.tray.set(Icon::Idle);
        self.hide();
    }

    /// The cursor may have moved: live corrections would now delete the user's own text.
    fn interrupt(&mut self) {
        for delivery in self.finishing.iter_mut().filter_map(|d| d.delivery.as_mut()) {
            if delivery.is_typing() {
                delivery.stop();
            }
        }
        if self.current.as_ref().is_some_and(|(d, _)| d.is_typing()) {
            self.hotkey.reset();
            self.abandon();
        }
    }

    /// Another app came to the front: keep listening, but type nothing there.
    fn detach(&mut self) {
        let current = self.current.iter_mut().map(|(d, _)| d);
        for delivery in self.finishing.iter_mut().chain(current).filter_map(|d| d.delivery.as_mut()) {
            delivery.detach();
        }
    }

    // Dictation

    fn start(&mut self) {
        if self.stopping || self.current.is_some() {
            return self.hotkey.reset();
        }
        self.last_id = self.last_id.wrapping_add(1);
        let id = self.last_id;
        _ = self.jobs.send(Job::Begin { id, language: self.language, live: self.live_mode });
        let (jobs, replies) = (self.jobs.clone(), self.replies.clone());
        let recorder = Recorder::start(
            move |samples| _ = jobs.send(Job::Audio(samples)),
            move |error| replies.send(Reply::MicrophoneLost(id, error)),
        );
        match recorder {
            Ok(recorder) => {
                let delivery = self.live_mode.then(|| LiveDelivery::new(self.focus.current()));
                self.current = Some((Dictation { id, delivery }, recorder));
                self.update_hooks();
                self.set_timer(TIMER_SHOW, (TAP_SECONDS * 1000.0) as u32);
                self.set_timer(TIMER_LIMIT, MAX_RECORDING_MS);
            }
            Err(error) => {
                _ = self.jobs.send(Job::Abort);
                self.hotkey.reset();
                self.show(&error, 5000);
            }
        }
    }

    fn show_recording(&mut self) {
        if self.current.is_some() && !self.stopping {
            self.tray.set(Icon::Recording);
            self.show_for_now(&format!("Gapiring… ({})", self.language.title), true);
        }
    }

    fn stop(&mut self) {
        if self.stopping || self.current.is_none() {
            return;
        }
        self.stopping = true;
        self.kill_timer(TIMER_SHOW);
        self.kill_timer(TIMER_LIMIT);
        self.tray.set(Icon::Working);
        self.show_for_now("Yozilmoqda…", false);
        self.set_timer(TIMER_TAIL, TAIL_MS);
    }

    fn stopped(&mut self) {
        self.stopping = false;
        if let Some((dictation, recorder)) = self.current.take() {
            recorder.stop();
            _ = self.jobs.send(Job::End);
            self.finishing.push(dictation);
        }
    }

    fn handle_replies(&mut self) {
        let mut replies = self.inbox.try_iter().collect::<Vec<_>>().into_iter().peekable();
        while let Some(reply) = replies.next() {
            match reply {
                // A newer text of the same dictation is already here.
                Reply::Partial(id, _) if matches!(replies.peek(), Some(Reply::Partial(next, _)) if *next == id) => {}
                Reply::Partial(id, text) => self.partial(id, &text),
                Reply::Done(id, result) => self.done(id, result),
                Reply::LoadFailed(error) => self.show(&format!("Model yuklanmadi: {error}"), 6000),
                Reply::MicrophoneLost(id, error) => {
                    if self.current.as_ref().is_some_and(|(d, _)| d.id == id) {
                        self.hotkey.reset();
                        self.abandon();
                        self.show(&error, 4000);
                    }
                }
            }
        }
    }

    fn partial(&mut self, id: u32, text: &str) {
        let recording = self.current.as_mut().map(|(d, _)| d).filter(|d| d.id == id);
        let is_recording = recording.is_some() && !self.stopping;
        let Some(dictation) = recording.or(self.finishing.iter_mut().find(|d| d.id == id)) else { return };
        let Some(delivery) = &mut dictation.delivery else { return };
        match delivery.update(text, || self.focus.current()) {
            Step::Type(edit) => keyboard::apply(&edit),
            Step::Preview if is_recording && !text.is_empty() => {
                let skipped = text.chars().count().saturating_sub(PREVIEW_CHARS);
                let end: String = text.chars().skip(skipped).collect();
                self.show_for_now(&if skipped > 0 { format!("…{end}") } else { end }, true);
            }
            _ => {}
        }
    }

    fn done(&mut self, id: u32, result: std::result::Result<String, String>) {
        let Some(at) = self.finishing.iter().position(|d| d.id == id) else { return };
        let dictation = self.finishing.remove(at);
        self.update_hooks();
        let busy = self.current.is_some(); // the next dictation has already started
        if !busy {
            self.tray.set(Icon::Idle);
        }
        let text = match result {
            Ok(text) => text,
            Err(error) => return self.show(&format!("Xato: {error}"), 4000),
        };
        let end = match dictation.delivery {
            Some(mut delivery) => delivery.finish(&text, || self.focus.current()),
            None if text.is_empty() => End::Nothing,
            None if self.focus.current() == Focus::NotText => End::Copy,
            None => End::Paste,
        };
        let sent = match end {
            End::Type(edit) => {
                keyboard::apply(&edit);
                Ok(())
            }
            End::Paste => self.paste(&text),
            End::Copy => match clipboard::copy(self.window, &text) {
                Ok(()) => return self.show("Nusxalandi, Ctrl+V bosing", 4000),
                error => error,
            },
            End::Nothing => Ok(()),
        };
        if sent.is_err() {
            self.show("Xato: almashish buferi band", 4000);
        } else if !busy {
            if text.is_empty() { self.show("Nutq eshitilmadi", 1500) } else { self.hide() }
        }
    }

    fn paste(&mut self, text: &str) -> Result<()> {
        self.clipboard = Some(clipboard::lend(self.window, &format!("{text} "), self.clipboard.take())?);
        keyboard::paste();
        self.set_timer(TIMER_CLIPBOARD, CLIPBOARD_MS);
        Ok(())
    }

    fn give_clipboard_back(&mut self) {
        if let Some(saved) = self.clipboard.take() {
            saved.give_back(self.window);
        }
    }

    // Messages

    fn handle(&mut self, message: u32, wparam: usize, lparam: isize) {
        match message {
            WM_INPUT_EVENT => self.input(wparam, lparam as u32),
            WM_WAKE => self.handle_replies(),
            WM_TIMER => self.timer(wparam),
            WM_FRONT_CHANGED => self.detach(),
            WM_DESKTOP_CHANGED => {
                hooks::forget();
                self.hotkey.reset();
                if self.current.is_some() {
                    self.abandon();
                }
            }
            WM_SETTINGCHANGE => self.tray.refresh(),
            _ => self.tray.add(), // Explorer has restarted
        }
    }

    fn timer(&mut self, timer: usize) {
        self.kill_timer(timer);
        match timer {
            TIMER_HIDE => self.hide(),
            TIMER_SHOW => self.show_recording(),
            TIMER_LIMIT => {
                self.hotkey.reset();
                self.stop();
            }
            TIMER_TAIL => self.stopped(),
            TIMER_CLIPBOARD => self.give_clipboard_back(),
            _ => {}
        }
    }

    fn choose(&mut self, choice: Choice) {
        match choice {
            Choice::Live(on) => {
                self.live_mode = on;
                settings::set("typeAfterSpeaking", if on { "0" } else { "1" });
            }
            Choice::Hotkey(index) => {
                let (id, key, name) = settings::HOTKEYS[index];
                self.hotkey_index = index;
                settings::set("hotkey", id);
                hooks::set_hotkey(key);
                self.show(&format!("{name} ni bosib turib gapiring"), 2500);
            }
            Choice::Language(index) => {
                self.language = &language::ALL[index];
                settings::set("language", self.language.id);
                _ = self.jobs.send(Job::Preload(self.language));
            }
            Choice::StartAtLogin(on) => {
                if let Err(error) = settings::set_start_at_login(on) {
                    self.show(&format!("Xato: {}", error.message()), 4000);
                }
            }
            Choice::Quit => {
                if self.current.is_some() {
                    self.abandon();
                }
                self.give_clipboard_back();
                self.tray.remove();
                unsafe { PostQuitMessage(0) };
            }
        }
    }
}

fn open_menu(window: HWND) {
    let state = APP.with_borrow_mut(|app| {
        app.as_mut().map(|app| {
            app.interrupt();
            (app.live_mode, app.hotkey_index, app.language)
        })
    });
    // Not while the app is borrowed: the menu handles our messages until it closes.
    let Some((live, hotkey, language)) = state else { return };
    if let Some(choice) = tray::ask(window, live, hotkey, language) {
        APP.with_borrow_mut(|app| app.as_mut().unwrap().choose(choice));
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
                        app.handle(message, wparam.0, lparam.0);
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

pub fn run() -> Result<()> {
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
        let app = App::new(window)?;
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
