//! Knows the active window on X11.

use super::{Msg, send};
use crate::app::Event;
use x11rb::connection::Connection;
use x11rb::errors::ReplyError;
use x11rb::protocol::Event as XEvent;
use x11rb::protocol::xproto::{Atom, AtomEnum, ChangeWindowAttributesAux, ConnectionExt, EventMask, Window};
use x11rb::rust_connection::RustConnection;

pub struct ActiveWindow {
    connection: RustConnection,
    root: Window,
    active: Atom,
    process: Atom,
}

impl ActiveWindow {
    /// Also reports every change of the active window to the app.
    pub fn new() -> Result<ActiveWindow, Box<dyn std::error::Error>> {
        let watcher = ActiveWindow::connect()?;
        let interest = ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE);
        watcher.connection.change_window_attributes(watcher.root, &interest)?.check()?;
        std::thread::spawn(move || {
            let mut last = watcher.window();
            while let Ok(event) = watcher.connection.wait_for_event() {
                if matches!(event, XEvent::PropertyNotify(change) if change.atom == watcher.active) {
                    let now = watcher.window();
                    if now != last {
                        last = now;
                        send(Msg::App(Event::FrontChanged));
                    }
                }
            }
        });
        ActiveWindow::connect()
    }

    fn connect() -> Result<ActiveWindow, Box<dyn std::error::Error>> {
        let (connection, screen) = x11rb::connect(None)?;
        let atom = |name: &str| -> Result<Atom, ReplyError> {
            Ok(connection.intern_atom(false, name.as_bytes())?.reply()?.atom)
        };
        let (active, process) = (atom("_NET_ACTIVE_WINDOW")?, atom("_NET_WM_PID")?);
        let root = connection.setup().roots[screen].root;
        Ok(ActiveWindow { connection, root, active, process })
    }

    fn number(&self, window: Window, property: Atom, kind: AtomEnum) -> Option<u32> {
        let reply = self.connection.get_property(false, window, property, kind, 0, 1).ok()?.reply().ok()?;
        reply.value32()?.next()
    }

    fn window(&self) -> Option<Window> {
        self.number(self.root, self.active, AtomEnum::WINDOW).filter(|window| *window != 0)
    }

    /// The process of the active window.
    pub fn process(&self) -> Option<u32> {
        self.number(self.window()?, self.process, AtomEnum::CARDINAL)
    }
}
