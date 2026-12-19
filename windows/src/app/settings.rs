//! The user's choices, in the registry under HKEY_CURRENT_USER.

use windows::Win32::System::Registry::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{VIRTUAL_KEY, VK_F9, VK_RCONTROL, VK_RMENU};
use windows::core::{HSTRING, PCWSTR, Result, w};

const OVOZ: PCWSTR = w!("Software\\Ovoz");
const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");

/// The keys that can start a dictation: id, key, name.
pub const HOTKEYS: [(&str, VIRTUAL_KEY, &str); 3] =
    [("ralt", VK_RMENU, "O'ng Alt"), ("rctrl", VK_RCONTROL, "O'ng Ctrl"), ("f9", VK_F9, "F9")];

pub fn get(name: &str) -> Option<String> {
    read(OVOZ, name)
}

pub fn set(name: &str, value: &str) {
    _ = write(OVOZ, name, value);
}

fn read(key: PCWSTR, name: &str) -> Option<String> {
    let mut buffer = [0u16; 1024];
    let mut size = size_of_val(&buffer) as u32;
    let data = Some(buffer.as_mut_ptr() as _);
    unsafe { RegGetValueW(HKEY_CURRENT_USER, key, &HSTRING::from(name), RRF_RT_REG_SZ, None, data, Some(&mut size)) }.ok().ok()?;
    Some(String::from_utf16_lossy(&buffer[..(size as usize / 2).saturating_sub(1)]))
}

fn write(key: PCWSTR, name: &str, value: &str) -> Result<()> {
    let value: Vec<u16> = value.encode_utf16().chain([0]).collect();
    let size = size_of_val(&value[..]) as u32;
    unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, key, &HSTRING::from(name), REG_SZ.0, Some(value.as_ptr() as _), size) }.ok()
}

fn launch_command() -> String {
    format!("\"{}\"", std::env::current_exe().unwrap_or_default().display())
}

/// Does this very copy of the app start with Windows?
pub fn starts_at_login() -> bool {
    read(RUN, "Ovoz").is_some_and(|command| command.eq_ignore_ascii_case(&launch_command()))
}

pub fn set_start_at_login(on: bool) -> Result<()> {
    if on {
        write(RUN, "Ovoz", &launch_command())
    } else {
        unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, w!("Ovoz")) }.ok()
    }
}

/// The taskbar's own theme, which can differ from that of the apps.
pub fn taskbar_is_light() -> bool {
    let (mut light, mut size) = (0u32, 4);
    let key = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
    let name = w!("SystemUsesLightTheme");
    let data = Some(&mut light as *mut u32 as _);
    let result = unsafe { RegGetValueW(HKEY_CURRENT_USER, key, name, RRF_RT_REG_DWORD, None, data, Some(&mut size)) };
    result.is_ok() && light != 0
}
