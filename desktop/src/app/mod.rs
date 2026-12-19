//! The tray app: turns the dictation key into recordings, and their text into typing.
//! What depends on the operating system is in `platform`.

#[cfg_attr(windows, path = "windows/mod.rs")]
#[cfg_attr(target_os = "linux", path = "linux/mod.rs")]
mod platform;
mod worker;

use ovoz_core::delivery::{End, Focus, LiveDelivery, Step};
use ovoz_core::hotkey::{Action, HotkeyLogic, TAP_SECONDS};
use ovoz_core::icon::Icon;
use ovoz_core::language::{self, Language};
use platform::{Element, HOTKEYS, Platform, Recorder, settings};
pub use platform::{fail, run};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender};
use worker::{Job, Replies, Reply};

/// What the user did with the keyboard or the mouse.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Input {
    /// The dictation key.
    Press,
    Release,
    Escape,
    Modifier,
    /// Any other key, or a click.
    Other,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Timer {
    Hide,
    /// The press is too long to be a tap, or is a double tap: show that it records.
    Show,
    Limit,
    Tail,
    Clipboard,
}

/// What the platform tells the app.
enum Event {
    /// With its time in seconds.
    Input(Input, f64),
    /// The recognition thread has answered.
    Replies,
    Timer(Timer),
    /// Another window came to the front.
    FrontChanged,
    /// The screen was locked, or a permission question covers it: key releases are lost.
    #[cfg_attr(target_os = "linux", allow(dead_code))]
    DesktopChanged,
}

#[derive(Clone, Copy)]
enum Choice {
    Live(bool),
    Hotkey(usize),
    Language(usize),
    StartAtLogin(bool),
    Quit,
}

struct MenuItem {
    title: String,
    checked: bool,
    choice: Choice,
}

/// What the menu shows.
#[derive(Clone, Copy)]
struct MenuState {
    live: bool,
    hotkey: usize,
    language: &'static Language,
}

impl MenuState {
    fn title(&self) -> String {
        format!("{}: bosib turing yoki 2 marta bosing", HOTKEYS[self.hotkey].name)
    }

    /// The menu in parts, to be divided by lines.
    fn parts(&self) -> [Vec<MenuItem>; 4] {
        let item = |title: &str, checked, choice| MenuItem { title: title.into(), checked, choice };
        let starts = settings::starts_at_login();
        [
            (0..).zip(HOTKEYS).map(|(i, key)| item(&format!("Tugma: {}", key.name), i == self.hotkey, Choice::Hotkey(i))).collect(),
            vec![
                item("Jonli yozish", self.live, Choice::Live(true)),
                item("Gapirib bo'lgach yozish", !self.live, Choice::Live(false)),
            ],
            (0..).zip(&language::ALL).map(|(i, l)| item(l.title, l == self.language, Choice::Language(i))).collect(),
            vec![item(platform::START_AT_LOGIN, starts, Choice::StartAtLogin(!starts)), item("Chiqish", false, Choice::Quit)],
        ]
    }
}

const MAX_RECORDING_MS: u32 = 300_000;
/// Audio still in the microphone buffers when the key is released.
const TAIL_MS: u32 = 150;
/// The target app reads the clipboard some time after the paste keys.
const CLIPBOARD_MS: u32 = 700;
const PREVIEW_CHARS: usize = 70;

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
    platform: Platform,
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
}

impl App {
    fn new(platform: Platform) -> App {
        let models = std::env::current_exe().and_then(|path| path.canonicalize()).unwrap_or_default().with_file_name("Models");
        let (jobs, replies, inbox) = worker::start(without_prefix(models));
        let saved_key = settings::get("hotkey");
        let mut app = App {
            platform,
            jobs,
            replies,
            inbox,
            hotkey: HotkeyLogic::default(),
            language: settings::get("language").and_then(|id| Language::by_id(&id)).unwrap_or(&language::ALL[0]),
            live_mode: settings::get("typeAfterSpeaking").is_none_or(|v| v != "1"),
            hotkey_index: HOTKEYS.iter().position(|h| Some(h.id) == saved_key.as_deref()).unwrap_or(0),
            last_id: 0,
            current: None,
            stopping: false,
            finishing: vec![],
        };
        app.platform.set_hotkey(app.hotkey_index);
        app.platform.set_menu(app.menu());
        _ = app.jobs.send(Job::Preload(app.language));
        match app.platform.watch_input() {
            Ok(()) => app.show(&format!("Ovoz tayyor: {} ni bosib turib gapiring", HOTKEYS[app.hotkey_index].name), 3000),
            Err(error) => app.show(&error, 8000),
        }
        app
    }

    fn menu(&self) -> MenuState {
        MenuState { live: self.live_mode, hotkey: self.hotkey_index, language: self.language }
    }

    // Screen

    /// Shows a message for some time.
    fn show(&mut self, text: &str, ms: u32) {
        self.show_for_now(text, false);
        self.platform.set_timer(Timer::Hide, ms);
    }

    /// Shows a message until the next one.
    fn show_for_now(&mut self, text: &str, dot: bool) {
        self.platform.kill_timer(Timer::Hide);
        self.platform.show(text, dot);
    }

    fn hide(&mut self) {
        self.platform.kill_timer(Timer::Hide);
        self.platform.hide();
    }

    /// Call after every change of `current` or `finishing`.
    fn update_hooks(&mut self) {
        self.platform.set_dictating(self.current.is_some() || !self.finishing.is_empty());
    }

    // Hotkey

    fn input(&mut self, input: Input, time: f64) {
        let action = match input {
            Input::Press => self.hotkey.press(time),
            Input::Release => self.hotkey.release(time),
            _ => self.hotkey.other_input(input == Input::Escape),
        };
        match action {
            Action::None => {}
            Action::Start => self.start(),
            Action::Stop => self.stop(),
            Action::Cancel => self.abandon(),
        }
        if matches!(input, Input::Escape | Input::Other) {
            self.interrupt();
        }
    }

    fn abandon(&mut self) {
        if let Some((_, recorder)) = self.current.take() {
            recorder.stop();
            _ = self.jobs.send(Job::Abort);
        }
        self.stopping = false;
        for timer in [Timer::Show, Timer::Limit, Timer::Tail] {
            self.platform.kill_timer(timer);
        }
        self.update_hooks();
        self.platform.set_icon(Icon::Idle);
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
                let delivery = self.live_mode.then(|| LiveDelivery::new(self.platform.focus()));
                self.current = Some((Dictation { id, delivery }, recorder));
                self.update_hooks();
                self.platform.set_timer(Timer::Show, (TAP_SECONDS * 1000.0) as u32);
                self.platform.set_timer(Timer::Limit, MAX_RECORDING_MS);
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
            self.platform.set_icon(Icon::Recording);
            self.show_for_now(&format!("Gapiring… ({})", self.language.title), true);
        }
    }

    fn stop(&mut self) {
        if self.stopping || self.current.is_none() {
            return;
        }
        self.stopping = true;
        self.platform.kill_timer(Timer::Show);
        self.platform.kill_timer(Timer::Limit);
        self.platform.set_icon(Icon::Working);
        self.show_for_now("Yozilmoqda…", false);
        self.platform.set_timer(Timer::Tail, TAIL_MS);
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
        match delivery.update(text, || self.platform.focus()) {
            Step::Type(edit) => self.platform.type_edit(&edit),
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
            self.platform.set_icon(Icon::Idle);
        }
        let text = match result {
            Ok(text) => text,
            Err(error) => return self.show(&format!("Xato: {error}"), 4000),
        };
        let end = match dictation.delivery {
            Some(mut delivery) => delivery.finish(&text, || self.platform.focus()),
            None if text.is_empty() => End::Nothing,
            None if self.platform.focus() == Focus::NotText => End::Copy,
            None => End::Paste,
        };
        let end = if end == End::Paste && !self.platform.can_paste() { End::Copy } else { end };
        let pasted = end == End::Paste;
        let sent = match end {
            End::Type(edit) => {
                self.platform.type_edit(&edit);
                Ok(())
            }
            End::Paste => self.platform.paste(&format!("{text} ")),
            End::Copy => match self.platform.copy(&text) {
                Ok(()) => return self.show("Nusxalandi, Ctrl+V bosing", 4000),
                error => error,
            },
            End::Nothing => Ok(()),
        };
        if pasted && sent.is_ok() {
            self.platform.set_timer(Timer::Clipboard, CLIPBOARD_MS);
        }
        if sent.is_err() {
            self.show("Xato: almashish buferi band", 4000);
        } else if !busy {
            if text.is_empty() { self.show("Nutq eshitilmadi", 1500) } else { self.hide() }
        }
    }

    // Events

    fn handle(&mut self, event: Event) {
        match event {
            Event::Input(input, time) => self.input(input, time),
            Event::Replies => self.handle_replies(),
            Event::Timer(timer) => self.timer(timer),
            Event::FrontChanged => self.detach(),
            Event::DesktopChanged => {
                self.hotkey.reset();
                if self.current.is_some() {
                    self.abandon();
                }
            }
        }
    }

    fn timer(&mut self, timer: Timer) {
        self.platform.kill_timer(timer);
        match timer {
            Timer::Hide => self.hide(),
            Timer::Show => self.show_recording(),
            Timer::Limit => {
                self.hotkey.reset();
                self.stop();
            }
            Timer::Tail => self.stopped(),
            Timer::Clipboard => self.platform.give_clipboard_back(),
        }
    }

    fn choose(&mut self, choice: Choice) {
        match choice {
            Choice::Live(on) => {
                self.live_mode = on;
                settings::set("typeAfterSpeaking", if on { "0" } else { "1" });
            }
            Choice::Hotkey(index) => {
                self.hotkey_index = index;
                settings::set("hotkey", HOTKEYS[index].id);
                self.platform.set_hotkey(index);
                self.show(&format!("{} ni bosib turib gapiring", HOTKEYS[index].name), 2500);
            }
            Choice::Language(index) => {
                self.language = &language::ALL[index];
                settings::set("language", self.language.id);
                _ = self.jobs.send(Job::Preload(self.language));
            }
            Choice::StartAtLogin(on) => {
                if let Err(error) = settings::set_start_at_login(on) {
                    self.show(&format!("Xato: {error}"), 4000);
                }
            }
            Choice::Quit => {
                if self.current.is_some() {
                    self.abandon();
                }
                self.platform.give_clipboard_back();
                self.platform.quit();
            }
        }
        self.platform.set_menu(self.menu());
    }
}

/// Windows writes canonical paths as `\\?\C:\...`, which not every function understands.
fn without_prefix(path: PathBuf) -> PathBuf {
    path.to_str().and_then(|p| p.strip_prefix(r"\\?\")).map(PathBuf::from).unwrap_or(path)
}
