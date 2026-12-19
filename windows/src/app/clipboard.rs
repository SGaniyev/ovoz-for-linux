//! Puts text on the clipboard: for the user to paste, or to paste it and give the old contents back.

use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND};
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::core::{Result, w};

const CF_UNICODETEXT: u32 = 13;
/// Formats that are not plain memory: bitmap handles and the like. Windows makes them again from the others.
const NOT_MEMORY: [u32; 8] = [2, 3, 9, 14, 0x80, 0x82, 0x83, 0x8E];
const GDI_OBJECTS: std::ops::RangeInclusive<u32> = 0x300..=0x3FF;

/// What was on the clipboard before our text.
pub struct Saved {
    formats: Vec<(u32, Vec<u8>)>,
    /// The clipboard's state while our text is on it.
    ours: u32,
}

struct Open;

impl Open {
    fn new(owner: HWND) -> Result<Open> {
        // Another app may be reading the clipboard.
        for _ in 0..10 {
            if unsafe { OpenClipboard(owner) }.is_ok() {
                return Ok(Open);
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        unsafe { OpenClipboard(owner) }.map(|_| Open)
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        unsafe { _ = CloseClipboard() };
    }
}

fn put(format: u32, bytes: &[u8]) -> Result<()> {
    unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, bytes.len().max(1))?;
        let target = GlobalLock(memory) as *mut u8;
        if !target.is_null() {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), target, bytes.len());
            _ = GlobalUnlock(memory);
            if SetClipboardData(format, HANDLE(memory.0)).is_ok() {
                return Ok(()); // the clipboard owns the memory now
            }
        }
        let error = windows::core::Error::from_win32();
        _ = GlobalFree(memory);
        Err(error)
    }
}

fn put_text(text: &str) -> Result<()> {
    let bytes: Vec<u8> = text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
    put(CF_UNICODETEXT, &bytes)
}

fn read_all() -> Vec<(u32, Vec<u8>)> {
    let mut formats = vec![];
    let mut format = 0;
    unsafe {
        loop {
            format = EnumClipboardFormats(format);
            if format == 0 {
                return formats;
            }
            if NOT_MEMORY.contains(&format) || GDI_OBJECTS.contains(&format) {
                continue;
            }
            let Ok(handle) = GetClipboardData(format) else { continue };
            let memory = HGLOBAL(handle.0);
            let data = GlobalLock(memory) as *const u8;
            if !data.is_null() {
                formats.push((format, std::slice::from_raw_parts(data, GlobalSize(memory)).to_vec()));
                _ = GlobalUnlock(memory);
            }
        }
    }
}

/// Leaves the text on the clipboard for the user to paste.
pub fn copy(owner: HWND, text: &str) -> Result<()> {
    let _open = Open::new(owner)?;
    unsafe { EmptyClipboard() }?;
    put_text(text)
}

/// Puts the text on the clipboard for a moment.
/// - `before`: from a previous call whose contents were not given back yet.
pub fn lend(owner: HWND, text: &str, before: Option<Saved>) -> Result<Saved> {
    let formats = {
        let _open = Open::new(owner)?;
        let formats = match before {
            Some(saved) if saved.is_current() => saved.formats,
            _ => read_all(),
        };
        unsafe { EmptyClipboard() }?;
        put_text(text)?;
        // Keeps it out of the clipboard history (Win+V), the cloud and clipboard managers.
        for name in [
            w!("ExcludeClipboardContentFromMonitorProcessing"),
            w!("CanIncludeInClipboardHistory"),
            w!("CanUploadToCloudClipboard"),
        ] {
            _ = put(unsafe { RegisterClipboardFormatW(name) }, &0u32.to_le_bytes());
        }
        formats
    };
    Ok(Saved { formats, ours: unsafe { GetClipboardSequenceNumber() } })
}

impl Saved {
    /// Is our text still on the clipboard?
    fn is_current(&self) -> bool {
        unsafe { GetClipboardSequenceNumber() == self.ours }
    }

    /// Puts the old contents back, unless something newer was copied.
    pub fn give_back(self, owner: HWND) {
        if !self.is_current() {
            return;
        }
        let Ok(_open) = Open::new(owner) else { return };
        if unsafe { EmptyClipboard() }.is_ok() {
            for (format, bytes) in &self.formats {
                _ = put(*format, bytes);
            }
        }
    }
}
