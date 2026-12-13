use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use windows_sys::Win32::Foundation::{GlobalFree, HGLOBAL, LPARAM, POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CAPTUREBLT, CreateCompatibleBitmap, CreateCompatibleDC,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, EnumDisplayMonitors, GetDIBits, GetMonitorInfoW,
    GetDC, HDC, HMONITOR, MONITORINFO, ReleaseDC, SRCCOPY, SelectObject,
};
use windows_sys::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
use windows_sys::Win32::System::Memory::{
    GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock,
};
use windows_sys::Win32::System::Ole::CF_DIB;
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, MDT_EFFECTIVE_DPI, GetDpiForMonitor,
    SetProcessDpiAwarenessContext,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, RegisterHotKey, UnregisterHotKey,
    VK_ESCAPE, VK_LBUTTON,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, DispatchMessageW, MSG, PeekMessageW, PM_REMOVE,
    TranslateMessage, WM_HOTKEY, GetCursorPos, HWND_MESSAGE,
};
use windows_sys::core::BOOL;

const HOTKEY_ID: i32 = 0x5045;
const VK_4: u32 = b'4' as u32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RectPx {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl RectPx {
    pub fn from_points(a: Point, b: Point) -> Self {
        Self {
            left: a.x.min(b.x),
            top: a.y.min(b.y),
            right: a.x.max(b.x).saturating_add(1),
            bottom: a.y.max(b.y).saturating_add(1),
        }
    }

    pub fn width(self) -> i32 {
        self.right - self.left
    }

    pub fn height(self) -> i32 {
        self.bottom - self.top
    }

    pub fn intersect(self, other: Self) -> Option<Self> {
        let rect = Self {
            left: self.left.max(other.left),
            top: self.top.max(other.top),
            right: self.right.min(other.right),
            bottom: self.bottom.min(other.bottom),
        };
        (rect.right > rect.left && rect.bottom > rect.top).then_some(rect)
    }

    pub fn contains(self, point: Point) -> bool {
        point.x >= self.left && point.x < self.right && point.y >= self.top && point.y < self.bottom
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Monitor {
    pub handle: isize,
    pub left: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
    pub dpi_x: u32,
    pub dpi_y: u32,
}

impl Monitor {
    pub fn bounds(self) -> RectPx {
        RectPx {
            left: self.left,
            top: self.top,
            right: self.left + self.width,
            bottom: self.top + self.height,
        }
    }

    pub fn logical_size(self) -> (f32, f32) {
        (
            self.width as f32 * 96.0 / self.dpi_x.max(1) as f32,
            self.height as f32 * 96.0 / self.dpi_y.max(1) as f32,
        )
    }

    pub fn scale(self) -> (f32, f32) {
        (self.dpi_x.max(1) as f32 / 96.0, self.dpi_y.max(1) as f32 / 96.0)
    }
}

#[derive(Clone, Debug)]
pub struct DesktopCapture {
    pub monitor: Monitor,
    pub rgba: Vec<u8>,
}

#[derive(Clone, Copy, Debug)]
pub struct InputSample {
    pub cursor: Point,
    pub left_down: bool,
    pub escape_down: bool,
}

impl DesktopCapture {
    pub fn capture(monitor: Monitor) -> Result<Self, String> {
        Ok(Self { monitor, rgba: capture_monitor(monitor)? })
    }

    pub fn crop(&self, selection: RectPx) -> Result<(u32, u32, Vec<u8>), String> {
        let selection = selection.intersect(self.monitor.bounds()).ok_or("Selection is outside the monitor")?;
        let width = usize::try_from(selection.width()).map_err(|_| "Invalid selection width")?;
        let height = usize::try_from(selection.height()).map_err(|_| "Invalid selection height")?;
        let byte_len = width
            .checked_mul(height)
            .and_then(|n| n.checked_mul(4))
            .ok_or("Selection is too large")?;
        let mut crop = vec![0; byte_len];

        let source_width = self.monitor.width as usize;
        let row_bytes = width * 4;
        let source_x = (selection.left - self.monitor.left) as usize;
        for row in 0..height {
            let source_y = (selection.top - self.monitor.top) as usize + row;
            let source_offset = (source_y * source_width + source_x) * 4;
            let target_offset = row * width * 4;
            crop[target_offset..target_offset + row_bytes]
                .copy_from_slice(&self.rgba[source_offset..source_offset + row_bytes]);
        }

        Ok((width as u32, height as u32, crop))
    }
}

pub fn set_dpi_awareness() {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

pub fn cursor_position() -> Result<Point, String> {
    let mut point: POINT = unsafe { zeroed() };
    if unsafe { GetCursorPos(&mut point) } == 0 {
        return Err(last_error("GetCursorPos"));
    }
    Ok(Point { x: point.x, y: point.y })
}

pub fn enumerate_monitors() -> Result<Vec<Monitor>, String> {
    let mut monitors = Vec::new();
    let result = unsafe {
        EnumDisplayMonitors(
            null_mut(),
            null(),
            Some(collect_monitor),
            (&mut monitors as *mut Vec<Monitor>) as LPARAM,
        )
    };
    if result == 0 || monitors.is_empty() {
        return Err("Windows did not return any display monitors".into());
    }
    Ok(monitors)
}

unsafe extern "system" fn collect_monitor(
    handle: HMONITOR,
    _dc: HDC,
    _rect: *mut RECT,
    data: LPARAM,
) -> BOOL {
    let monitors = unsafe { &mut *(data as *mut Vec<Monitor>) };
    let mut info: MONITORINFO = unsafe { zeroed() };
    info.cbSize = size_of::<MONITORINFO>() as u32;
    if unsafe { GetMonitorInfoW(handle, &mut info) } == 0 {
        return 1;
    }

    let rect = info.rcMonitor;
    let mut dpi_x = 96;
    let mut dpi_y = 96;
    unsafe {
        GetDpiForMonitor(handle, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);
    }
    monitors.push(Monitor {
        handle: handle as isize,
        left: rect.left,
        top: rect.top,
        width: rect.right - rect.left,
        height: rect.bottom - rect.top,
        dpi_x,
        dpi_y,
    });
    1
}

fn capture_monitor(monitor: Monitor) -> Result<Vec<u8>, String> {
    if monitor.width <= 0 || monitor.height <= 0 {
        return Err("Windows returned an empty monitor".into());
    }
    let byte_len = (monitor.width as usize)
        .checked_mul(monitor.height as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or("Monitor dimensions are too large")?;
    let mut bgra = vec![0u8; byte_len];

    unsafe {
        let screen = GetDC(null_mut());
        if screen.is_null() {
            return Err(last_error("GetDC"));
        }
        let memory = CreateCompatibleDC(screen);
        if memory.is_null() {
            ReleaseDC(null_mut(), screen);
            return Err(last_error("CreateCompatibleDC"));
        }
        let bitmap = CreateCompatibleBitmap(screen, monitor.width, monitor.height);
        if bitmap.is_null() {
            DeleteDC(memory);
            ReleaseDC(null_mut(), screen);
            return Err(last_error("CreateCompatibleBitmap"));
        }

        let previous = SelectObject(memory, bitmap);
        let copied = BitBlt(
            memory,
            0,
            0,
            monitor.width,
            monitor.height,
            screen,
            monitor.left,
            monitor.top,
            SRCCOPY | CAPTUREBLT,
        );
        SelectObject(memory, previous);
        if copied == 0 {
            let message = last_error("BitBlt");
            DeleteObject(bitmap);
            DeleteDC(memory);
            ReleaseDC(null_mut(), screen);
            return Err(message);
        }

        let mut info: BITMAPINFO = zeroed();
        info.bmiHeader = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: monitor.width,
            biHeight: -monitor.height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            biSizeImage: u32::try_from(byte_len).unwrap_or(u32::MAX),
            ..Default::default()
        };
        let rows = GetDIBits(
            screen,
            bitmap,
            0,
            monitor.height as u32,
            bgra.as_mut_ptr().cast::<c_void>(),
            &mut info,
            DIB_RGB_COLORS,
        );
        let message = if rows != monitor.height {
            Some(last_error("GetDIBits"))
        } else {
            None
        };
        DeleteObject(bitmap);
        DeleteDC(memory);
        ReleaseDC(null_mut(), screen);
        if let Some(message) = message {
            return Err(message);
        }
    }

    for pixel in bgra.chunks_exact_mut(4) {
        pixel.swap(0, 2);
        pixel[3] = 255;
    }
    Ok(bgra)
}

pub fn write_clipboard_dib(width: u32, height: u32, rgba: &[u8]) -> Result<(), String> {
    let width_i32 = i32::try_from(width).map_err(|_| "Crop is too wide")?;
    let height_i32 = i32::try_from(height).map_err(|_| "Crop is too tall")?;
    let width_usize = width as usize;
    let height_usize = height as usize;
    if width == 0
        || height == 0
        || width_usize
            .checked_mul(height_usize)
            .and_then(|n| n.checked_mul(4))
            != Some(rgba.len())
    {
        return Err("Crop pixel buffer does not match its dimensions".into());
    }

    let row_bytes = width_usize.checked_mul(3).ok_or("Crop is too wide")?;
    let stride = row_bytes.checked_add(3).ok_or("Crop is too wide")? & !3;
    let image_bytes = stride.checked_mul(height_usize).ok_or("Crop is too large")?;
    let header = BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: width_i32,
        biHeight: height_i32,
        biPlanes: 1,
        biBitCount: 24,
        biCompression: BI_RGB,
        biSizeImage: u32::try_from(image_bytes).map_err(|_| "Crop is too large")?,
        ..Default::default()
    };
    let mut dib = vec![0u8; size_of::<BITMAPINFOHEADER>() + image_bytes];
    unsafe {
        std::ptr::copy_nonoverlapping(
            (&header as *const BITMAPINFOHEADER).cast::<u8>(),
            dib.as_mut_ptr(),
            size_of::<BITMAPINFOHEADER>(),
        );
    }
    for y in 0..height_usize {
        let source_y = height_usize - y - 1;
        let source = source_y * width_usize * 4;
        let target = size_of::<BITMAPINFOHEADER>() + y * stride;
        for x in 0..width_usize {
            let src = source + x * 4;
            let dst = target + x * 3;
            dib[dst..dst + 3].copy_from_slice(&[rgba[src + 2], rgba[src + 1], rgba[src]]);
        }
    }

    let global: HGLOBAL = unsafe { GlobalAlloc(GMEM_MOVEABLE, dib.len()) };
    if global.is_null() {
        return Err(last_error("GlobalAlloc"));
    }
    let destination = unsafe { GlobalLock(global) };
    if destination.is_null() {
        let error = last_error("GlobalLock");
        unsafe { GlobalFree(global); }
        return Err(error);
    }
    unsafe {
        std::ptr::copy_nonoverlapping(dib.as_ptr(), destination.cast::<u8>(), dib.len());
        GlobalUnlock(global);
    }

    let owner_window = unsafe {
        const STATIC_CLASS: [u16; 7] = [83, 84, 65, 84, 73, 67, 0];
        const EMPTY_TITLE: [u16; 1] = [0];
        CreateWindowExW(
            0,
            STATIC_CLASS.as_ptr(),
            EMPTY_TITLE.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            null_mut(),
            null_mut(),
            null(),
        )
    };
    if owner_window.is_null() {
        let error = last_error("CreateWindowExW clipboard owner");
        unsafe { GlobalFree(global); }
        return Err(error);
    }

    let mut opened = false;
    for _ in 0..10 {
        if unsafe { OpenClipboard(owner_window) } != 0 {
            opened = true;
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    if !opened {
        let error = last_error("OpenClipboard");
        unsafe { GlobalFree(global); }
        unsafe { DestroyWindow(owner_window); }
        return Err(error);
    }

    if unsafe { EmptyClipboard() } == 0 {
        let error = last_error("EmptyClipboard");
        unsafe {
            CloseClipboard();
            GlobalFree(global);
            DestroyWindow(owner_window);
        }
        return Err(error);
    }

    let result = unsafe { SetClipboardData(CF_DIB as u32, global as _) };
    if result.is_null() {
        let error = last_error("SetClipboardData");
        unsafe {
            CloseClipboard();
            GlobalFree(global);
            DestroyWindow(owner_window);
        }
        return Err(error);
    }

    let closed = unsafe { CloseClipboard() } != 0;
    let close_error = if closed { None } else { Some(last_error("CloseClipboard")) };
    unsafe { DestroyWindow(owner_window); }
    if let Some(error) = close_error {
        return Err(error);
    }
    Ok(())
}

pub fn spawn_input_monitor<F, H>(
    stop: Arc<AtomicBool>,
    capture_active: Arc<AtomicBool>,
    mut on_sample: F,
    on_hotkey: H,
)
where
    F: FnMut(InputSample) + Send + 'static,
    H: Fn() + Send + Sync + 'static,
{
    thread::spawn(move || {
        let registered = unsafe {
            RegisterHotKey(
                null_mut(),
                HOTKEY_ID,
                MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT,
                VK_4,
            )
        } != 0;
        if !registered {
            eprintln!("Peel: could not register Ctrl+Shift+4; check for another app using it");
        }

        while !stop.load(Ordering::Acquire) {
            if registered {
                let mut message: MSG = unsafe { zeroed() };
                while unsafe { PeekMessageW(&mut message, null_mut(), 0, 0, PM_REMOVE) } != 0 {
                    if message.message == WM_HOTKEY && message.wParam == HOTKEY_ID as usize {
                        on_hotkey();
                    } else {
                        unsafe {
                            TranslateMessage(&message);
                            DispatchMessageW(&message);
                        }
                    }
                }
            }

            if capture_active.load(Ordering::Acquire) {
                if let Ok(cursor) = cursor_position() {
                    on_sample(InputSample {
                        cursor,
                        left_down: unsafe { GetAsyncKeyState(VK_LBUTTON as i32) < 0 },
                        escape_down: unsafe { GetAsyncKeyState(VK_ESCAPE as i32) < 0 },
                    });
                }
            }
            thread::sleep(Duration::from_millis(8));
        }

        if registered {
            unsafe { UnregisterHotKey(null_mut(), HOTKEY_ID); }
        }
    });
}

pub fn left_button_down() -> bool {
    unsafe { GetAsyncKeyState(VK_LBUTTON as i32) < 0 }
}

fn last_error(operation: &str) -> String {
    format!("{operation} failed with Windows error {}", std::io::Error::last_os_error())
}
