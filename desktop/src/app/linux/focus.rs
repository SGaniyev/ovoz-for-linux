//! Asks the desktop's accessibility service (AT-SPI) what has the keyboard focus.
//!
//! It cannot be asked directly: apps announce every change of the focus, and we remember the last one. An app that
//! announces nothing stays unknown, so the remembered element counts only if it belongs to the active window.

use super::window::ActiveWindow;
use ovoz_core::delivery::Focus;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use zbus::blocking::{Connection, MessageIterator, connection::Builder};
use zbus::{MatchRule, message::Type};

/// The main thread waits for the answer, so a hung app must not hold it for long.
const TIMEOUT: Duration = Duration::from_millis(300);

const STATE_EDITABLE: u32 = 7;
const STATE_FOCUSED: u32 = 12;
const ROLE_TERMINAL: u32 = 60;
/// Check boxes, icons, images, labels, lists, menus, tabs, buttons, scroll bars, sliders, status and tool bars,
/// trees and links: keys sent to them act as shortcuts.
const NOT_TEXT: [u32; 24] =
    [7, 8, 26, 27, 29, 31, 32, 33, 34, 35, 37, 38, 41, 42, 43, 44, 45, 48, 51, 54, 62, 63, 65, 88];

#[derive(Clone, PartialEq, Eq)]
pub struct Element {
    app: String,
    path: String,
}

type Last = Arc<Mutex<Option<Element>>>;

pub struct FocusReader {
    /// Each question brings its own way back, so a late answer is not taken for a newer one.
    questions: Option<Sender<(Option<u32>, Sender<Focus<Element>>)>>,
    window: Option<ActiveWindow>,
}

impl FocusReader {
    /// - `types`: can the app type into an element at all? If not, the focus is never a text field.
    pub fn new(window: Option<ActiveWindow>) -> FocusReader {
        let questions = window.is_some().then(|| listen().ok()).flatten();
        FocusReader { questions, window }
    }

    pub fn current(&self) -> Focus<Element> {
        let (Some(questions), Some(window)) = (&self.questions, &self.window) else { return Focus::Unknown };
        let (answer, answered) = channel();
        if questions.send((window.process(), answer)).is_err() {
            return Focus::Unknown;
        }
        answered.recv_timeout(TIMEOUT).unwrap_or(Focus::NoAnswer)
    }
}

fn listen() -> zbus::Result<Sender<(Option<u32>, Sender<Focus<Element>>)>> {
    let session = Connection::session()?;
    let service = Some("org.a11y.Bus");
    // Most apps announce nothing until somebody needs it.
    let on = ("org.a11y.Status", "IsEnabled", zbus::zvariant::Value::from(true));
    _ = session.call_method(service, "/org/a11y/bus", Some("org.freedesktop.DBus.Properties"), "Set", &on);
    let address = session.call_method(service, "/org/a11y/bus", service, "GetAddress", &())?;
    let bus = Builder::address(address.body().deserialize::<String>()?.as_str())?.build()?;

    let rule = MatchRule::builder()
        .msg_type(Type::Signal)
        .interface("org.a11y.atspi.Event.Object")?
        .member("StateChanged")?
        .arg(0, "focused")?
        .build();
    let events = MessageIterator::for_match_rule(rule, &bus, Some(256))?;
    let registry = "org.a11y.atspi.Registry";
    bus.call_method(Some(registry), "/org/a11y/atspi/registry", Some(registry), "RegisterEvent", &("object:state-changed:focused"))?;

    let last = Last::default();
    std::thread::spawn({
        let last = last.clone();
        move || {
            for message in events.flatten() {
                let header = message.header();
                let (Some(app), Some(path)) = (header.sender(), header.path()) else { continue };
                let element = Element { app: app.to_string(), path: path.to_string() };
                // The event is (what, 1 if it has got the focus, ...).
                let body = message.body();
                let Ok(fields) = body.deserialize::<zbus::zvariant::Structure>() else { continue };
                let gained = matches!(fields.fields().get(1), Some(zbus::zvariant::Value::I32(1)));
                let mut last = last.lock().unwrap();
                if gained {
                    *last = Some(element);
                } else if last.as_ref() == Some(&element) {
                    *last = None;
                }
            }
        }
    });

    let (questions, inbox) = channel::<(Option<u32>, Sender<Focus<Element>>)>();
    std::thread::spawn(move || {
        for (process, answer) in inbox {
            let element = last.lock().unwrap().clone();
            _ = answer.send(element.and_then(|e| examine(&bus, e, process?).ok()).unwrap_or(Focus::Unknown));
        }
    });
    Ok(questions)
}

/// - `process`: the one of the active window.
fn examine(bus: &Connection, element: Element, process: u32) -> zbus::Result<Focus<Element>> {
    let dbus = Some("org.freedesktop.DBus");
    let owner = bus.call_method(dbus, "/org/freedesktop/DBus", dbus, "GetConnectionUnixProcessID", &(element.app.as_str()))?;
    if owner.body().deserialize::<u32>()? != process {
        return Ok(Focus::Unknown);
    }
    let ask = |method: &str| {
        bus.call_method(Some(element.app.as_str()), element.path.as_str(), Some("org.a11y.atspi.Accessible"), method, &())
    };
    let states = ask("GetState")?.body().deserialize::<Vec<u32>>()?;
    let has = |state: u32| states.get(state as usize / 32).is_some_and(|bits| bits >> (state % 32) & 1 != 0);
    if !has(STATE_FOCUSED) {
        return Ok(Focus::Unknown);
    }
    let role = ask("GetRole")?.body().deserialize::<u32>()?;
    Ok(if NOT_TEXT.contains(&role) {
        Focus::NotText
    } else if has(STATE_EDITABLE) && role != ROLE_TERMINAL {
        Focus::Text(element)
    } else {
        Focus::Unknown
    })
}
