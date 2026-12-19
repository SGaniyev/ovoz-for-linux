//! The icon near the clock and its menu.

use super::{Choice, MenuState, WM_TRAY, settings};
use ovoz_core::icon::{self, Icon};
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::HiDpi::{GetDpiForSystem, GetSystemMetricsForDpi};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, Result};

pub struct Tray {
    window: HWND,
    icon: Icon,
    handle: HICON,
}

impl Tray {
    pub fn new(window: HWND) -> Tray {
        let mut tray = Tray { window, icon: Icon::Idle, handle: HICON::default() };
        tray.add();
        tray
    }

    /// Also after Explorer restarts and forgets the icon.
    pub fn add(&mut self) {
        self.update(NIM_ADD);
    }

    pub fn set(&mut self, icon: Icon) {
        if self.icon != icon {
            self.icon = icon;
            self.refresh();
        }
    }

    /// Draws the icon again: the taskbar may have changed its color.
    pub fn refresh(&mut self) {
        self.update(NIM_MODIFY);
    }

    pub fn remove(&self) {
        unsafe { _ = Shell_NotifyIconW(NIM_DELETE, &self.data()) };
    }

    fn data(&self) -> NOTIFYICONDATAW {
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.window,
            uID: 1,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            uCallbackMessage: WM_TRAY,
            hIcon: self.handle,
            ..Default::default()
        };
        for (to, from) in data.szTip.iter_mut().zip("Ovoz".encode_utf16()) {
            *to = from;
        }
        data
    }

    fn update(&mut self, action: NOTIFY_ICON_MESSAGE) {
        let color = match self.icon {
            Icon::Recording => 0xE8_2C2C,
            _ if settings::taskbar_is_light() => 0x1A_1A1A,
            _ => 0xFF_FFFF,
        };
        let old = std::mem::replace(&mut self.handle, make_icon(self.icon, color).unwrap_or_default());
        unsafe {
            _ = Shell_NotifyIconW(action, &self.data());
            if !old.is_invalid() {
                _ = DestroyIcon(old);
            }
        }
    }
}

fn make_icon(icon: Icon, rgb: u32) -> Result<HICON> {
    unsafe {
        let size = GetSystemMetricsForDpi(SM_CXSMICON, GetDpiForSystem());
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size,
                biHeight: -size,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let color = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
        let pixels = icon::draw(icon, size as usize, rgb);
        std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits as *mut u32, pixels.len());
        let no_mask = vec![0u16; (size as usize).div_ceil(16) * size as usize];
        let mask = CreateBitmap(size, size, 1, 1, Some(no_mask.as_ptr() as _));
        let made = CreateIconIndirect(&ICONINFO { fIcon: true.into(), xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: color });
        _ = DeleteObject(color);
        _ = DeleteObject(mask);
        made
    }
}

/// Shows the menu and waits for a choice. The main window's messages are handled meanwhile.
pub fn ask(window: HWND, state: MenuState) -> Option<Choice> {
    let mut choices = vec![];
    unsafe {
        let menu = CreatePopupMenu().ok()?;
        _ = AppendMenuW(menu, MF_GRAYED, 0, &HSTRING::from(state.title()));
        for part in state.parts() {
            _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            for item in part {
                choices.push(item.choice);
                let flags = if item.checked { MF_CHECKED } else { MF_STRING };
                _ = AppendMenuW(menu, flags, choices.len(), &HSTRING::from(item.title));
            }
        }
        let mut at = POINT::default();
        _ = GetCursorPos(&mut at);
        // Without this the menu would not close on a click elsewhere.
        _ = SetForegroundWindow(window);
        let picked = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON, at.x, at.y, 0, window, None).0;
        _ = DestroyMenu(menu);
        choices.get((picked as usize).checked_sub(1)?).copied()
    }
}
