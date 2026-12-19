//! A small label near the bottom of the screen. Never takes the focus or the clicks.

use std::cell::RefCell;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Result, w};

// 0xBBGGRR
const BACKGROUND: COLORREF = COLORREF(0x2A_2624);
const TEXT: COLORREF = COLORREF(0xF5_F5F5);
const RED: COLORREF = COLORREF(0x3B_3BF0);
const FORMAT: DRAW_TEXT_FORMAT = DRAW_TEXT_FORMAT(DT_SINGLELINE.0 | DT_VCENTER.0 | DT_NOPREFIX.0);

#[derive(Default)]
struct Content {
    text: Vec<u16>,
    dot: bool,
    font: HFONT,
    dpi: i32,
}

thread_local! {
    static CONTENT: RefCell<Content> = RefCell::default();
}

pub struct Hud {
    window: HWND,
}

/// Logical pixels to real ones.
fn scaled(value: i32, dpi: i32) -> i32 {
    value * dpi / 96
}

impl Hud {
    pub fn new() -> Result<Hud> {
        unsafe {
            let module: HINSTANCE = GetModuleHandleW(None)?.into();
            let class = WNDCLASSW {
                lpfnWndProc: Some(window_proc),
                hInstance: module,
                lpszClassName: w!("OvozHud"),
                ..Default::default()
            };
            RegisterClassW(&class);
            let style = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST;
            let window = CreateWindowExW(style, w!("OvozHud"), w!("Ovoz"), WS_POPUP, 0, 0, 0, 0, None, None, module, None)?;
            SetLayeredWindowAttributes(window, COLORREF(0), 242, LWA_ALPHA)?;
            // Windows 11 only; square corners before that.
            let round = DWMWCP_ROUND;
            _ = DwmSetWindowAttribute(window, DWMWA_WINDOW_CORNER_PREFERENCE, &round as *const _ as _, size_of_val(&round) as u32);
            Ok(Hud { window })
        }
    }

    /// - `dot`: show the red recording mark.
    pub fn show(&self, text: &str, dot: bool) {
        unsafe {
            // On the screen where the user works.
            let monitor = MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTOPRIMARY);
            let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            _ = GetMonitorInfoW(monitor, &mut info);
            let (mut dpi, mut dpi_y) = (96, 96);
            _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y);
            let dpi = dpi as i32;

            let width = CONTENT.with_borrow_mut(|content| {
                if content.dpi != dpi {
                    _ = DeleteObject(content.font);
                    content.font = make_font(scaled(16, dpi));
                    content.dpi = dpi;
                }
                content.text = text.encode_utf16().collect();
                content.dot = dot;
                let dc = GetDC(self.window);
                let old = SelectObject(dc, content.font);
                let mut bounds = RECT::default();
                DrawTextW(dc, &mut content.text, &mut bounds, FORMAT | DT_CALCRECT);
                SelectObject(dc, old);
                ReleaseDC(self.window, dc);
                bounds.right + scaled(if dot { 54 } else { 36 }, dpi)
            });
            let area = info.rcWork;
            let width = width.min(area.right - area.left);
            let height = scaled(42, dpi);
            let (x, y) = ((area.left + area.right - width) / 2, area.bottom - scaled(56, dpi) - height);
            _ = SetWindowPos(self.window, HWND_TOPMOST, x, y, width, height, SWP_NOACTIVATE | SWP_SHOWWINDOW);
            _ = InvalidateRect(self.window, None, false);
            _ = UpdateWindow(self.window);
        }
    }

    pub fn hide(&self) {
        unsafe { _ = ShowWindow(self.window, SW_HIDE) };
    }
}

fn make_font(height: i32) -> HFONT {
    let mut font = LOGFONTW { lfHeight: -height, lfWeight: 500, lfQuality: CLEARTYPE_QUALITY, ..Default::default() };
    for (to, from) in font.lfFaceName.iter_mut().zip("Segoe UI".encode_utf16()) {
        *to = from;
    }
    unsafe { CreateFontIndirectW(&font) }
}

unsafe extern "system" fn window_proc(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        match message {
            WM_PAINT => {
                let mut paint = PAINTSTRUCT::default();
                let dc = BeginPaint(window, &mut paint);
                let mut area = RECT::default();
                _ = GetClientRect(window, &mut area);
                CONTENT.with_borrow_mut(|content| draw(dc, area, content));
                _ = EndPaint(window, &paint);
                LRESULT(0)
            }
            WM_ERASEBKGND => LRESULT(1),
            _ => DefWindowProcW(window, message, wparam, lparam),
        }
    }
}

/// Draws off screen first: live text changes several times a second and must not flicker.
unsafe fn draw(dc: HDC, area: RECT, content: &mut Content) {
    unsafe {
        let memory = CreateCompatibleDC(dc);
        let bitmap = CreateCompatibleBitmap(dc, area.right, area.bottom);
        let old_bitmap = SelectObject(memory, bitmap);
        let background = CreateSolidBrush(BACKGROUND);
        FillRect(memory, &area, background);
        let mut text_area = RECT { left: scaled(18, content.dpi), ..area };
        if content.dot {
            let (size, middle) = (scaled(10, content.dpi), area.bottom / 2);
            let red = CreateSolidBrush(RED);
            let old_brush = SelectObject(memory, red);
            let old_pen = SelectObject(memory, GetStockObject(NULL_PEN));
            let (left, top) = (text_area.left, middle - size / 2);
            _ = Ellipse(memory, left, top, left + size + 1, top + size + 1);
            SelectObject(memory, old_pen);
            SelectObject(memory, old_brush);
            _ = DeleteObject(red);
            text_area.left += scaled(18, content.dpi);
        }
        let old_font = SelectObject(memory, content.font);
        SetBkMode(memory, TRANSPARENT);
        SetTextColor(memory, TEXT);
        DrawTextW(memory, &mut content.text, &mut text_area, FORMAT);
        SelectObject(memory, old_font);
        _ = BitBlt(dc, 0, 0, area.right, area.bottom, memory, 0, 0, SRCCOPY);
        SelectObject(memory, old_bitmap);
        _ = DeleteObject(background);
        _ = DeleteObject(bitmap);
        _ = DeleteDC(memory);
    }
}
