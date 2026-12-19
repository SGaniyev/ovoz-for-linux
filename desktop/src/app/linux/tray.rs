//! The icon in the panel and its menu (StatusNotifierItem). GNOME shows it only with the AppIndicator extension.

use super::{Msg, send};
use crate::app::MenuState;
use ksni::blocking::{Handle, TrayMethods};
use ksni::menu::{CheckmarkItem, MenuItem, StandardItem};
use ovoz_core::icon::{self, Icon};

struct Item {
    icon: Icon,
    menu: Option<MenuState>,
}

impl ksni::Tray for Item {
    const MENU_ON_ACTIVATE: bool = true;

    fn id(&self) -> String {
        "ovoz".into()
    }

    fn title(&self) -> String {
        "Ovoz".into()
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        // Panels can be dark or light, and do not say which: the blue is visible on both.
        let color = if self.icon == Icon::Recording { 0xE8_2C2C } else { 0x3D_8BFD };
        [22, 24, 32, 48]
            .map(|size| ksni::Icon {
                width: size,
                height: size,
                data: icon::draw(self.icon, size as usize, color).into_iter().flat_map(u32::to_be_bytes).collect(),
            })
            .into()
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let Some(state) = self.menu else { return vec![] };
        let mut items = vec![StandardItem { label: state.title(), enabled: false, ..Default::default() }.into()];
        for part in state.parts() {
            items.push(MenuItem::Separator);
            items.extend(part.into_iter().map(|item| {
                let choice = item.choice;
                CheckmarkItem {
                    label: item.title,
                    checked: item.checked,
                    activate: Box::new(move |_| send(Msg::Choice(choice))),
                    ..Default::default()
                }
                .into()
            }));
        }
        items
    }
}

pub struct Tray(Option<Handle<Item>>);

impl Tray {
    pub fn new() -> Tray {
        // The panel may start after us.
        Tray(Item { icon: Icon::Idle, menu: None }.assume_sni_available(true).spawn().ok())
    }

    fn update(&self, change: impl FnOnce(&mut Item)) {
        if let Some(handle) = &self.0 {
            handle.update(change);
        }
    }

    pub fn set_icon(&self, icon: Icon) {
        self.update(|item| item.icon = icon);
    }

    pub fn set_menu(&self, state: MenuState) {
        self.update(|item| item.menu = Some(state));
    }
}
