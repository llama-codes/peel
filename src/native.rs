use std::ffi::{OsString, c_void};
use std::mem::{size_of, size_of_val, zeroed};
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{GlobalFree, HGLOBAL, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
};
use windows_sys::Win32::Graphics::Gdi::{
    BI_BITFIELDS, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BITMAPV5HEADER, BeginPaint, BitBlt, CAPTUREBLT,
    CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW, CreateSolidBrush, DIB_RGB_COLORS, DeleteDC, DeleteObject,
    DrawTextW, Ellipse, EndPaint, EnumDisplayMonitors, FillRect, GetDIBits, GetMonitorInfoW, GetDC,
    HDC, HMONITOR, LCS_GM_IMAGES, HBRUSH, HFONT, HGDIOBJ, LineTo, MONITORINFO, MoveToEx,
    PAINTSTRUCT, PS_SOLID, Rectangle, ReleaseDC, SRCCOPY, SelectObject, SetBkColor, SetBkMode,
    SetTextColor, CreatePen, ANTIALIASED_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET,
    DEFAULT_PITCH, DT_CENTER, DT_LEFT, DT_SINGLELINE, DT_VCENTER, FF_DONTCARE, FW_NORMAL,
    InvalidateRect, OUT_DEFAULT_PRECIS,
};
use windows_sys::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
use windows_sys::Win32::System::Memory::{
    GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock,
};
use windows_sys::Win32::System::Ole::{CF_DIB, CF_DIBV5};
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, MDT_EFFECTIVE_DPI, GetDpiForMonitor,
    SetProcessDpiAwarenessContext,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    EnableWindow, GetAsyncKeyState, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, RegisterHotKey, SetFocus,
    UnregisterHotKey, VK_CONTROL, VK_DELETE, VK_ESCAPE, VK_LBUTTON, VK_RETURN,
};
use windows_sys::Win32::UI::Controls::Dialogs::{
    CommDlgExtendedError, GetSaveFileNameW, OPENFILENAMEW, OFN_EXPLORER, OFN_NOCHANGEDIR,
    OFN_OVERWRITEPROMPT, OFN_PATHMUSTEXIST,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallWindowProcW, CreateWindowExW, DestroyWindow, DispatchMessageW, GetClientRect, GetCursorPos,
    DefWindowProcW, GetForegroundWindow, GetWindowLongPtrW, GetWindowRect, GetWindowTextLengthW,
    GetWindowTextW, GetWindowThreadProcessId, MSG, PeekMessageW, PM_REMOVE, SendMessageW, SetForegroundWindow,
    SetLayeredWindowAttributes, SetTimer, KillTimer, SetWindowLongPtrW, SetWindowPos,
    SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
    TranslateMessage, WNDPROC,
    WM_CHAR, WM_CLOSE, WM_ERASEBKGND, WM_HOTKEY, WM_KEYDOWN, WM_KILLFOCUS, WM_NCDESTROY, WM_PAINT, WM_TIMER,
    IsWindowVisible, WindowFromPoint, ES_AUTOHSCROLL, GWL_EXSTYLE, GWLP_USERDATA, GWLP_WNDPROC, HWND_MESSAGE,
    HWND_TOPMOST, LWA_ALPHA, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW,
    WS_BORDER, WS_CHILD, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, WS_TABSTOP,
    WS_VISIBLE,
};
use windows_sys::core::BOOL;

const HOTKEY_ID: i32 = 0x5045;
const UNDO_HOTKEY_ID: i32 = 0x5046;
const VK_4: u32 = b'4' as u32;
const VK_Z: u32 = b'Z' as u32;
const NOTE_EDITOR_TIMER_ID: usize = 1;
const NOTE_EDITOR_ANIMATION: Duration = Duration::from_millis(140);
const NOTE_EDITOR_CLOSE_ANIMATION: Duration = Duration::from_millis(90);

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

pub struct NoteEditor {
    hwnd: isize,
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

pub fn reduced_motion() -> bool {
    let mut animations = 1i32;
    // SAFETY: SPI_GETCLIENTAREAANIMATION writes one BOOL to this aligned local value.
    unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            (&mut animations as *mut i32).cast(),
            0,
        ) != 0
            && animations == 0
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
    publish_clipboard(vec![(CF_DIB as u32, dib24(width, height, rgba)?)])
}

pub fn write_clipboard_rgba(width: u32, height: u32, rgba: &[u8]) -> Result<(), String> {
    publish_clipboard(vec![
        (CF_DIBV5 as u32, dibv5(width, height, rgba)?),
        (CF_DIB as u32, dib24(width, height, rgba)?),
    ])
}

fn validate_rgba(width: u32, height: u32, rgba: &[u8]) -> Result<(i32, i32), String> {
    let width_i32 = i32::try_from(width).map_err(|_| "Image is too wide")?;
    let height_i32 = i32::try_from(height).map_err(|_| "Image is too tall")?;
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or("Image is too large")?;
    if width == 0 || height == 0 || expected != rgba.len() {
        return Err("Image pixel buffer does not match its dimensions".into());
    }
    Ok((width_i32, height_i32))
}

fn dib24(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, String> {
    let (width_i32, height_i32) = validate_rgba(width, height, rgba)?;
    let width = width as usize;
    let height = height as usize;
    let row_bytes = width.checked_mul(3).ok_or("Image is too wide")?;
    let stride = row_bytes.checked_add(3).ok_or("Image is too wide")? & !3;
    let image_bytes = stride.checked_mul(height).ok_or("Image is too large")?;
    let header = BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: width_i32,
        biHeight: height_i32,
        biPlanes: 1,
        biBitCount: 24,
        biCompression: BI_RGB,
        biSizeImage: u32::try_from(image_bytes).map_err(|_| "Image is too large")?,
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
    for y in 0..height {
        let source_y = height - y - 1;
        let source = source_y * width * 4;
        let target = size_of::<BITMAPINFOHEADER>() + y * stride;
        for x in 0..width {
            let src = source + x * 4;
            let dst = target + x * 3;
            dib[dst..dst + 3].copy_from_slice(&[rgba[src + 2], rgba[src + 1], rgba[src]]);
        }
    }
    Ok(dib)
}

fn dibv5(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, String> {
    let (width_i32, height_i32) = validate_rgba(width, height, rgba)?;
    let image_bytes = (width as usize)
        .checked_mul(height as usize)
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or("Image is too large")?;
    let header_size = size_of::<BITMAPV5HEADER>();
    let header = BITMAPV5HEADER {
        bV5Size: header_size as u32,
        bV5Width: width_i32,
        bV5Height: height_i32,
        bV5Planes: 1,
        bV5BitCount: 32,
        bV5Compression: BI_BITFIELDS,
        bV5SizeImage: u32::try_from(image_bytes).map_err(|_| "Image is too large")?,
        bV5RedMask: 0x00ff0000,
        bV5GreenMask: 0x0000ff00,
        bV5BlueMask: 0x000000ff,
        bV5AlphaMask: 0xff000000,
        bV5CSType: 0x7352_4742,
        bV5Intent: LCS_GM_IMAGES as u32,
        ..Default::default()
    };
    let mut dib = vec![0u8; header_size + image_bytes];
    unsafe {
        std::ptr::copy_nonoverlapping(
            (&header as *const BITMAPV5HEADER).cast::<u8>(),
            dib.as_mut_ptr(),
            header_size,
        );
    }
    for y in 0..height as usize {
        let source_y = height as usize - y - 1;
        let source = source_y * width as usize * 4;
        let target = header_size + y * width as usize * 4;
        for x in 0..width as usize {
            let src = source + x * 4;
            let dst = target + x * 4;
            dib[dst..dst + 4].copy_from_slice(&[rgba[src + 2], rgba[src + 1], rgba[src], rgba[src + 3]]);
        }
    }
    Ok(dib)
}

fn publish_clipboard(formats: Vec<(u32, Vec<u8>)>) -> Result<(), String> {
    let mut pending: Vec<(u32, HGLOBAL)> = Vec::with_capacity(formats.len());
    for (format, bytes) in formats {
        let global: HGLOBAL = unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes.len()) };
        if global.is_null() {
            free_clipboard_globals(&pending);
            return Err(last_error("GlobalAlloc"));
        }
        let destination = unsafe { GlobalLock(global) };
        if destination.is_null() {
            let error = last_error("GlobalLock");
            unsafe { GlobalFree(global); }
            free_clipboard_globals(&pending);
            return Err(error);
        }
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), destination.cast::<u8>(), bytes.len());
            GlobalUnlock(global);
        }
        pending.push((format, global));
    }

    let owner_window = unsafe {
        const STATIC_CLASS: [u16; 7] = [83, 84, 65, 84, 73, 67, 0];
        const EMPTY_TITLE: [u16; 1] = [0];
        CreateWindowExW(0, STATIC_CLASS.as_ptr(), EMPTY_TITLE.as_ptr(), 0, 0, 0, 0, 0, HWND_MESSAGE, null_mut(), null_mut(), null())
    };
    if owner_window.is_null() {
        free_clipboard_globals(&pending);
        return Err(last_error("CreateWindowExW clipboard owner"));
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
        unsafe { DestroyWindow(owner_window); }
        free_clipboard_globals(&pending);
        return Err(error);
    }

    if unsafe { EmptyClipboard() } == 0 {
        let error = last_error("EmptyClipboard");
        unsafe {
            CloseClipboard();
            DestroyWindow(owner_window);
        }
        free_clipboard_globals(&pending);
        return Err(error);
    }

    let mut transferred = false;
    let mut last_failure = None;
    for (format, global) in &mut pending {
        if unsafe { SetClipboardData(*format, *global as _) }.is_null() {
            last_failure = Some(last_error("SetClipboardData"));
        } else {
            *global = null_mut();
            transferred = true;
        }
    }
    let closed = unsafe { CloseClipboard() } != 0;
    let close_error = if closed { None } else { Some(last_error("CloseClipboard")) };
    unsafe { DestroyWindow(owner_window); }
    free_clipboard_globals(&pending);
    if let Some(error) = close_error {
        return Err(error);
    }
    if !transferred {
        return Err(last_failure.unwrap_or_else(|| "No clipboard image format was accepted".into()));
    }
    Ok(())
}

fn free_clipboard_globals(globals: &[(u32, HGLOBAL)]) {
    for (_, global) in globals {
        if !global.is_null() {
            unsafe { GlobalFree(*global); }
        }
    }
}

pub fn window_rect_under_cursor() -> Option<RectPx> {
    let mut cursor: POINT = unsafe { zeroed() };
    if unsafe { GetCursorPos(&mut cursor) } == 0 {
        return None;
    }
    let window = unsafe { WindowFromPoint(cursor) };
    if window.is_null() {
        return None;
    }
    let mut rect: RECT = unsafe { zeroed() };
    if unsafe { GetWindowRect(window, &mut rect) } == 0 || rect.right <= rect.left || rect.bottom <= rect.top {
        return None;
    }
    Some(RectPx { left: rect.left, top: rect.top, right: rect.right, bottom: rect.bottom })
}

pub fn save_png_path() -> Result<Option<PathBuf>, String> {
    let filter: Vec<u16> = "PNG Image\0*.png\0\0".encode_utf16().collect();
    let title: Vec<u16> = "Save Peel cutout as PNG\0".encode_utf16().collect();
    let default_extension: Vec<u16> = "png\0".encode_utf16().collect();
    let mut file_name = vec![0u16; 32_768];
    let mut dialog = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        // This runs from a Rune hit region; owning the dialog keeps it above the topmost overlay.
        hwndOwner: window_under_cursor(),
        lpstrFilter: filter.as_ptr(),
        nFilterIndex: 1,
        lpstrFile: file_name.as_mut_ptr(),
        nMaxFile: file_name.len() as u32,
        lpstrTitle: title.as_ptr(),
        Flags: OFN_EXPLORER | OFN_PATHMUSTEXIST | OFN_OVERWRITEPROMPT | OFN_NOCHANGEDIR,
        lpstrDefExt: default_extension.as_ptr(),
        ..Default::default()
    };

    if unsafe { GetSaveFileNameW(&mut dialog) } == 0 {
        let error = unsafe { CommDlgExtendedError() };
        return if error == 0 {
            Ok(None)
        } else {
            Err(format!("Windows Save As dialog failed with error 0x{error:08x}"))
        };
    }

    let length = file_name.iter().position(|unit| *unit == 0).unwrap_or(file_name.len());
    if length == 0 {
        return Err("Windows Save As dialog returned an empty path".into());
    }
    let path = PathBuf::from(OsString::from_wide(&file_name[..length]));
    if !path
        .extension()
        .is_some_and(|extension| extension.to_string_lossy().eq_ignore_ascii_case("png"))
    {
        return Err("Choose a filename with the .png extension".into());
    }
    Ok(Some(path))
}

type NoteCommit = Arc<dyn Fn(String) + Send + Sync>;
type NoteCancel = Arc<dyn Fn() + Send + Sync>;
pub type NoteDelete = Arc<dyn Fn() + Send + Sync>;

#[derive(Clone, Copy)]
enum NoteAnimation {
    Enter { started: Instant, start_top: i32 },
    Exit { started: Instant, start_alpha: u8 },
}

struct NoteEditorData {
    host_proc: isize,
    edit_proc: isize,
    host_hwnd: isize,
    edit_hwnd: isize,
    previous_foreground: isize,
    on_commit: NoteCommit,
    on_cancel: NoteCancel,
    on_delete: Option<NoteDelete>,
    brush: HBRUSH,
    font: HFONT,
    hint_font: HFONT,
    badge_number: Option<usize>,
    scale_x: f32,
    scale_y: f32,
    edit_margin: i32,
    target_rect: RectPx,
    animation: Option<NoteAnimation>,
    animation_allowed: bool,
    alpha: u8,
    closing: bool,
}

pub fn open_note_editor(
    rect: RectPx,
    initial_text: String,
    scale_x: f32,
    scale_y: f32,
    badge_number: Option<usize>,
    on_commit: impl Fn(String) + Send + Sync + 'static,
    on_cancel: impl Fn() + Send + Sync + 'static,
    on_delete: Option<NoteDelete>,
) -> Result<NoteEditor, String> {
    let owner = window_under_cursor();
    if owner.is_null() {
        return Err("Could not find the cutout window to own the note editor".into());
    }

    let previous_foreground = unsafe { GetForegroundWindow() };
    const STATIC_CLASS: [u16; 7] = [83, 84, 65, 84, 73, 67, 0];
    const EDIT_CLASS: [u16; 5] = [69, 68, 73, 84, 0];
    const WM_SETFONT: u32 = 0x0030;
    const EM_SETMARGINS: u32 = 0x00D3;
    const EM_SETSEL: u32 = 0x00B1;
    let mut animation_allowed = !reduced_motion();
    let layered_style = if animation_allowed { WS_EX_LAYERED } else { 0 };
    let host = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | layered_style,
            STATIC_CLASS.as_ptr(),
            [0u16].as_ptr(),
            WS_POPUP | WS_BORDER,
            rect.left,
            rect.top,
            rect.width().max(1),
            rect.height().max(1),
            owner,
            null_mut(),
            null_mut(),
            null(),
        )
    };
    if host.is_null() {
        return Err(last_error("CreateWindowExW note editor host"));
    }

    if animation_allowed && unsafe { SetLayeredWindowAttributes(host, 0, 0, LWA_ALPHA) } == 0 {
        animation_allowed = false;
        let ex_style = unsafe { GetWindowLongPtrW(host, GWL_EXSTYLE) };
        unsafe { SetWindowLongPtrW(host, GWL_EXSTYLE, ex_style & !(WS_EX_LAYERED as isize)); }
    }
    let corner = DWMWCP_ROUND;
    let border_color = colorref(139, 92, 246);
    unsafe {
        DwmSetWindowAttribute(
            host,
            DWMWA_WINDOW_CORNER_PREFERENCE as u32,
            (&corner as *const i32).cast::<c_void>(),
            size_of_val(&corner) as u32,
        );
        DwmSetWindowAttribute(
            host,
            DWMWA_BORDER_COLOR as u32,
            (&border_color as *const u32).cast::<c_void>(),
            size_of_val(&border_color) as u32,
        );
    }

    let brush = unsafe { CreateSolidBrush(colorref(19, 16, 29)) };
    let font_height = ((14.0 * scale_y).round() as i32).max(1);
    let hint_font_height = ((9.0 * scale_y).round() as i32).max(1);
    let font = create_note_font(font_height);
    let hint_font = create_note_font(hint_font_height);
    if brush.is_null() || font.is_null() || hint_font.is_null() {
        unsafe {
            if !brush.is_null() { DeleteObject(brush as HGDIOBJ); }
            if !font.is_null() { DeleteObject(font as HGDIOBJ); }
            if !hint_font.is_null() { DeleteObject(hint_font as HGDIOBJ); }
            DestroyWindow(host);
        }
        return Err("Could not create the note editor colors or font".into());
    }

    let data = Box::new(NoteEditorData {
        host_proc: 0,
        edit_proc: 0,
        host_hwnd: host as isize,
        edit_hwnd: 0,
        previous_foreground: previous_foreground as isize,
        on_commit: Arc::new(on_commit),
        on_cancel: Arc::new(on_cancel),
        on_delete,
        brush,
        font,
        hint_font,
        badge_number,
        scale_x,
        scale_y,
        edit_margin: points_to_pixels(5.0, scale_x),
        target_rect: rect,
        animation: None,
        animation_allowed,
        alpha: if animation_allowed { 0 } else { 255 },
        closing: false,
    });
    let data_ptr = Box::into_raw(data);
    unsafe {
        SetWindowLongPtrW(host, GWLP_USERDATA, data_ptr as isize);
    }
    let host_proc = unsafe {
        SetWindowLongPtrW(
            host,
            GWLP_WNDPROC,
            note_editor_host_proc as *const () as usize as isize,
        )
    };
    if host_proc == 0 {
        unsafe {
            SetWindowLongPtrW(host, GWLP_USERDATA, 0);
            drop(Box::from_raw(data_ptr));
            DeleteObject(brush as HGDIOBJ);
            DeleteObject(font as HGDIOBJ);
            DeleteObject(hint_font as HGDIOBJ);
            DestroyWindow(host);
        }
        return Err(last_error("SetWindowLongPtrW note editor"));
    }
    unsafe { (*data_ptr).host_proc = host_proc; }

    let window_text: Vec<u16> = initial_text.encode_utf16().chain(std::iter::once(0)).collect();
    let mut client_rect: RECT = unsafe { zeroed() };
    unsafe { GetClientRect(host, &mut client_rect); }
    let edit_left = points_to_pixels(56.0, scale_x);
    let edit_height = points_to_pixels(20.0, scale_y);
    let edit_top = points_to_pixels(17.0 + (34.0 - 20.0) * 0.5, scale_y);
    let edit_width = client_rect.right.saturating_sub(edit_left).saturating_sub(points_to_pixels(16.0, scale_x)).max(1);
    let edit = unsafe {
        CreateWindowExW(
            0,
            EDIT_CLASS.as_ptr(),
            window_text.as_ptr(),
            (WS_CHILD | WS_VISIBLE | WS_TABSTOP | ES_AUTOHSCROLL as u32) as _,
            edit_left,
            edit_top,
            edit_width,
            edit_height,
            host,
            null_mut(),
            null_mut(),
            null(),
        )
    };
    if edit.is_null() {
        unsafe { DestroyWindow(host); }
        return Err(last_error("CreateWindowExW note editor"));
    }
    unsafe {
        (*data_ptr).edit_hwnd = edit as isize;
        SetWindowLongPtrW(edit, GWLP_USERDATA, data_ptr as isize);
    }
    let edit_proc = unsafe {
        SetWindowLongPtrW(
            edit,
            GWLP_WNDPROC,
            note_editor_edit_proc as *const () as usize as isize,
        )
    };
    if edit_proc == 0 {
        unsafe {
            SetWindowLongPtrW(edit, GWLP_USERDATA, 0);
            DestroyWindow(host);
        }
        return Err(last_error("SetWindowLongPtrW note editor edit"));
    }
    unsafe { (*data_ptr).edit_proc = edit_proc; }

    if unsafe {
        let start_top = if animation_allowed {
            rect.top.saturating_add(points_to_pixels(6.0, scale_y))
        } else {
            rect.top
        };
        SetWindowPos(
            host,
            HWND_TOPMOST,
            rect.left,
            start_top,
            rect.width().max(1),
            rect.height().max(1),
            SWP_SHOWWINDOW,
        )
    } == 0
    {
        unsafe { DestroyWindow(host); }
        return Err(last_error("SetWindowPos note editor"));
    }
    if unsafe { SetForegroundWindow(host) } == 0 {
        unsafe { DestroyWindow(host); }
        return Err("Windows did not grant keyboard focus to the note editor".into());
    }

    unsafe {
        SendMessageW(edit, WM_SETFONT, font as usize, 1);
        let margin = points_to_pixels(5.0, scale_x);
        let margins = (margin as u32 | ((margin as u32) << 16)) as isize;
        SendMessageW(edit, EM_SETMARGINS, 0x0003, margins);
        SetFocus(edit);
        SendMessageW(edit, EM_SETSEL, 0, -1);
    }

    if animation_allowed {
        let start_top = rect.top.saturating_add(points_to_pixels(6.0, scale_y));
        unsafe {
            (*data_ptr).animation = Some(NoteAnimation::Enter { started: Instant::now(), start_top });
            if SetTimer(host, NOTE_EDITOR_TIMER_ID, 15, None) == 0 {
                (*data_ptr).animation = None;
                (*data_ptr).alpha = 255;
                SetLayeredWindowAttributes(host, 0, 255, LWA_ALPHA);
                remove_layered_style(host);
                SetWindowPos(
                    host,
                    HWND_TOPMOST,
                    rect.left,
                    rect.top,
                    rect.width().max(1),
                    rect.height().max(1),
                    SWP_FRAMECHANGED | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            }
        }
    }
    Ok(NoteEditor { hwnd: host as isize })
}

pub fn close_note_editor(editor: NoteEditor) {
    let hwnd = editor.hwnd as HWND;
    if !hwnd.is_null() {
        unsafe { SendMessageW(hwnd, WM_CLOSE, 0, 0); }
    }
}

unsafe extern "system" fn note_editor_host_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    const WM_CTLCOLOREDIT: u32 = 0x0133;
    const WM_COMMAND: u32 = 0x0111;
    const EN_CHANGE: usize = 0x0300;
    let data_ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut NoteEditorData };
    if data_ptr.is_null() {
        return unsafe { DefWindowProcW(hwnd, message, wparam, lparam) };
    }

    match message {
        WM_ERASEBKGND => 1,
        WM_COMMAND if (wparam >> 16) & 0xFFFF == EN_CHANGE => {
            unsafe { InvalidateRect((*data_ptr).edit_hwnd as HWND, null(), 1); }
            0
        }
        WM_PAINT => {
            let mut paint: PAINTSTRUCT = unsafe { zeroed() };
            let hdc = unsafe { BeginPaint(hwnd, &mut paint) };
            if !hdc.is_null() {
                unsafe { paint_note_card(hwnd, data_ptr, hdc); }
                unsafe { EndPaint(hwnd, &paint); }
            }
            0
        }
        WM_CTLCOLOREDIT => {
            let hdc = wparam as HDC;
            unsafe {
                SetTextColor(hdc, colorref(240, 238, 249));
                SetBkColor(hdc, colorref(19, 16, 29));
                SetBkMode(hdc, 2);
            }
            unsafe { (*data_ptr).brush as isize }
        }
        WM_CLOSE => {
            unsafe { finish_note_editor(data_ptr, false, false, true); }
            0
        }
        WM_TIMER if wparam == NOTE_EDITOR_TIMER_ID => {
            unsafe { advance_note_editor_animation(hwnd, data_ptr); }
            0
        }
        WM_NCDESTROY => {
            let original_proc = unsafe { (*data_ptr).host_proc };
            unsafe {
                KillTimer(hwnd, NOTE_EDITOR_TIMER_ID);
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                SetWindowLongPtrW(hwnd, GWLP_WNDPROC, original_proc);
                let result = call_original_proc(original_proc, hwnd, message, wparam, lparam);
                DeleteObject((*data_ptr).brush as HGDIOBJ);
                DeleteObject((*data_ptr).font as HGDIOBJ);
                DeleteObject((*data_ptr).hint_font as HGDIOBJ);
                drop(Box::from_raw(data_ptr));
                result
            }
        }
        _ => {
            let original_proc = unsafe { (*data_ptr).host_proc };
            unsafe { call_original_proc(original_proc, hwnd, message, wparam, lparam) }
        }
    }
}

unsafe extern "system" fn note_editor_edit_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let data_ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut NoteEditorData };
    if data_ptr.is_null() {
        return unsafe { DefWindowProcW(hwnd, message, wparam, lparam) };
    }

    match message {
        WM_PAINT => {
            let result = unsafe { call_original_proc((*data_ptr).edit_proc, hwnd, message, wparam, lparam) };
            if unsafe { GetWindowTextLengthW(hwnd) } == 0 && !unsafe { (*data_ptr).closing } {
                let hdc = unsafe { GetDC(hwnd) };
                if !hdc.is_null() {
                    let placeholder: Vec<u16> = "What should change here?".encode_utf16().collect();
                    let mut client: RECT = unsafe { zeroed() };
                    unsafe {
                        GetClientRect(hwnd, &mut client);
                        client.left = client.left.saturating_add((*data_ptr).edit_margin);
                        SetBkMode(hdc, 1);
                        SetTextColor(hdc, colorref(132, 126, 148));
                    }
                    let old_font = unsafe { SelectObject(hdc, (*data_ptr).font as HGDIOBJ) };
                    unsafe {
                        DrawTextW(
                            hdc,
                            placeholder.as_ptr(),
                            placeholder.len() as i32,
                            &mut client,
                            DT_LEFT | DT_SINGLELINE,
                        );
                        SelectObject(hdc, old_font);
                        ReleaseDC(hwnd, hdc);
                    }
                }
            }
            result
        }
        WM_CHAR if wparam == 0x0D || wparam == 0x1B => 0,
        WM_KEYDOWN if wparam == VK_RETURN as usize => {
            unsafe { finish_note_editor(data_ptr, true, false, true); }
            0
        }
        WM_KEYDOWN
            if wparam == VK_DELETE as usize
                && unsafe { GetAsyncKeyState(VK_CONTROL as i32) < 0 }
                && unsafe { (*data_ptr).on_delete.is_some() } =>
        {
            unsafe { finish_note_editor(data_ptr, false, true, true); }
            0
        }
        WM_KEYDOWN if wparam == VK_ESCAPE as usize => {
            unsafe { finish_note_editor(data_ptr, false, false, true); }
            0
        }
        WM_KILLFOCUS if !unsafe { (*data_ptr).closing } => {
            unsafe { finish_note_editor(data_ptr, false, false, false); }
            0
        }
        WM_NCDESTROY => {
            let original_proc = unsafe { (*data_ptr).edit_proc };
            unsafe {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                SetWindowLongPtrW(hwnd, GWLP_WNDPROC, original_proc);
                call_original_proc(original_proc, hwnd, message, wparam, lparam)
            }
        }
        _ => {
            let original_proc = unsafe { (*data_ptr).edit_proc };
            unsafe { call_original_proc(original_proc, hwnd, message, wparam, lparam) }
        }
    }
}

unsafe fn finish_note_editor(data_ptr: *mut NoteEditorData, commit: bool, delete: bool, restore_focus: bool) {
    let data = unsafe { &mut *data_ptr };
    if data.closing {
        return;
    }
    data.closing = true;
    let previous_foreground = data.previous_foreground as HWND;
    if delete {
        if let Some(on_delete) = data.on_delete.as_ref() {
            Arc::clone(on_delete)();
        }
    } else if commit {
        let edit = data.edit_hwnd as HWND;
        let length = unsafe { GetWindowTextLengthW(edit) }.max(0) as usize;
        let mut text = vec![0u16; length.saturating_add(1)];
        let written = unsafe { GetWindowTextW(edit, text.as_mut_ptr(), text.len() as i32) }.max(0) as usize;
        (Arc::clone(&data.on_commit))(String::from_utf16_lossy(&text[..written.min(text.len())]));
    } else {
        (Arc::clone(&data.on_cancel))();
    }
    if restore_focus && !previous_foreground.is_null() {
        unsafe { SetForegroundWindow(previous_foreground); }
    }

    let host = data.host_hwnd as HWND;
    if data.animation_allowed && unsafe { IsWindowVisible(host) } != 0 {
        let ex_style = unsafe { GetWindowLongPtrW(host, GWL_EXSTYLE) };
        if ex_style & WS_EX_LAYERED as isize == 0 {
            unsafe {
                SetWindowLongPtrW(host, GWL_EXSTYLE, ex_style | WS_EX_LAYERED as isize);
                SetWindowPos(host, null_mut(), 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER);
            }
        }
        if unsafe { SetLayeredWindowAttributes(host, 0, data.alpha, LWA_ALPHA) } != 0 {
            unsafe {
                EnableWindow(data.edit_hwnd as HWND, 0);
                KillTimer(host, NOTE_EDITOR_TIMER_ID);
                data.animation = Some(NoteAnimation::Exit { started: Instant::now(), start_alpha: data.alpha });
                if SetTimer(host, NOTE_EDITOR_TIMER_ID, 15, None) != 0 {
                    return;
                }
            }
        }
    }
    unsafe { DestroyWindow(host); }
}

unsafe fn paint_note_card(hwnd: HWND, data_ptr: *mut NoteEditorData, hdc: HDC) {
    let data = unsafe { &*data_ptr };
    let mut client: RECT = unsafe { zeroed() };
    unsafe { GetClientRect(hwnd, &mut client); }
    unsafe {
        FillRect(hdc, &client, data.brush);
        SetBkMode(hdc, 1);
    }

    let badge_left = points_to_pixels(16.0, data.scale_x);
    let badge_top = points_to_pixels(20.0, data.scale_y);
    let badge_width = points_to_pixels(28.0, data.scale_x);
    let badge_height = points_to_pixels(28.0, data.scale_y);
    if let Some(number) = data.badge_number {
        let badge_fill = unsafe { CreateSolidBrush(colorref(255, 90, 31)) };
        let badge_outline = unsafe { CreatePen(PS_SOLID, points_to_pixels(1.0, data.scale_x), colorref(255, 255, 255)) };
        if !badge_fill.is_null() && !badge_outline.is_null() {
            let old_brush = unsafe { SelectObject(hdc, badge_fill as HGDIOBJ) };
            let old_pen = unsafe { SelectObject(hdc, badge_outline as HGDIOBJ) };
            unsafe { Ellipse(hdc, badge_left, badge_top, badge_left + badge_width, badge_top + badge_height); }
            let label = number.to_string();
            let label_wide: Vec<u16> = label.encode_utf16().collect();
            let mut badge_rect = RECT {
                left: badge_left,
                top: badge_top,
                right: badge_left + badge_width,
                bottom: badge_top + badge_height,
            };
            let old_font = unsafe { SelectObject(hdc, data.font as HGDIOBJ) };
            unsafe {
                SetTextColor(hdc, colorref(255, 255, 255));
                DrawTextW(hdc, label_wide.as_ptr(), label_wide.len() as i32, &mut badge_rect, DT_CENTER | DT_SINGLELINE | DT_VCENTER);
                SelectObject(hdc, old_font);
                SelectObject(hdc, old_pen);
                SelectObject(hdc, old_brush);
                DeleteObject(badge_outline as HGDIOBJ);
                DeleteObject(badge_fill as HGDIOBJ);
            }
        } else {
            unsafe {
                if !badge_outline.is_null() { DeleteObject(badge_outline as HGDIOBJ); }
                if !badge_fill.is_null() { DeleteObject(badge_fill as HGDIOBJ); }
            }
        }
    } else {
        let glyph_pen = unsafe { CreatePen(PS_SOLID, points_to_pixels(1.2, data.scale_x), colorref(190, 175, 255)) };
        let glyph_fill = unsafe { CreateSolidBrush(colorref(19, 16, 29)) };
        if !glyph_pen.is_null() && !glyph_fill.is_null() {
            let old_brush = unsafe { SelectObject(hdc, glyph_fill as HGDIOBJ) };
            let old_pen = unsafe { SelectObject(hdc, glyph_pen as HGDIOBJ) };
            let left = badge_left + points_to_pixels(4.0, data.scale_x);
            let top = badge_top + points_to_pixels(3.0, data.scale_y);
            let right = left + points_to_pixels(19.0, data.scale_x);
            let bottom = top + points_to_pixels(22.0, data.scale_y);
            unsafe {
                Rectangle(hdc, left, top, right, bottom);
                MoveToEx(hdc, left + points_to_pixels(4.0, data.scale_x), top + points_to_pixels(7.0, data.scale_y), null_mut());
                LineTo(hdc, right - points_to_pixels(4.0, data.scale_x), top + points_to_pixels(7.0, data.scale_y));
                MoveToEx(hdc, left + points_to_pixels(4.0, data.scale_x), top + points_to_pixels(13.0, data.scale_y), null_mut());
                LineTo(hdc, right - points_to_pixels(4.0, data.scale_x), top + points_to_pixels(13.0, data.scale_y));
                SelectObject(hdc, old_pen);
                SelectObject(hdc, old_brush);
                DeleteObject(glyph_pen as HGDIOBJ);
                DeleteObject(glyph_fill as HGDIOBJ);
            }
        } else {
            unsafe {
                if !glyph_pen.is_null() { DeleteObject(glyph_pen as HGDIOBJ); }
                if !glyph_fill.is_null() { DeleteObject(glyph_fill as HGDIOBJ); }
            }
        }
    }

    let hint_left = points_to_pixels(56.0, data.scale_x);
    let mut hint_rect = RECT {
        left: hint_left,
        top: points_to_pixels(70.0, data.scale_y),
        right: client.right.saturating_sub(points_to_pixels(16.0, data.scale_x)),
        bottom: client.bottom.saturating_sub(points_to_pixels(12.0, data.scale_y)),
    };
    let hint = if data.badge_number.is_some() {
        "Enter save · Esc cancel · Ctrl+Del remove"
    } else {
        "Enter save · Esc cancel"
    };
    let hint_wide: Vec<u16> = hint.encode_utf16().collect();
    let old_font = unsafe { SelectObject(hdc, data.hint_font as HGDIOBJ) };
    unsafe {
        SetTextColor(hdc, colorref(126, 119, 145));
        DrawTextW(hdc, hint_wide.as_ptr(), hint_wide.len() as i32, &mut hint_rect, DT_LEFT | DT_SINGLELINE | DT_VCENTER);
        SelectObject(hdc, old_font);
    }
}

unsafe fn advance_note_editor_animation(hwnd: HWND, data_ptr: *mut NoteEditorData) {
    let data = unsafe { &mut *data_ptr };
    let Some(animation) = data.animation else { return };
    match animation {
        NoteAnimation::Enter { started, start_top } => {
            let progress = (started.elapsed().as_secs_f32() / NOTE_EDITOR_ANIMATION.as_secs_f32()).clamp(0.0, 1.0);
            let alpha = (progress * 255.0).round() as u8;
            let top = start_top - ((start_top - data.target_rect.top) as f32 * progress).round() as i32;
            unsafe {
                SetLayeredWindowAttributes(hwnd, 0, alpha, LWA_ALPHA);
                SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    data.target_rect.left,
                    top,
                    data.target_rect.width(),
                    data.target_rect.height(),
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            }
            data.alpha = alpha;
            if progress >= 1.0 {
                unsafe {
                    KillTimer(hwnd, NOTE_EDITOR_TIMER_ID);
                    remove_layered_style(hwnd);
                    SetWindowPos(
                        hwnd,
                        HWND_TOPMOST,
                        data.target_rect.left,
                        data.target_rect.top,
                        data.target_rect.width(),
                        data.target_rect.height(),
                        SWP_FRAMECHANGED | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    );
                }
                data.animation = None;
                data.alpha = 255;
            }
        }
        NoteAnimation::Exit { started, start_alpha } => {
            let progress = (started.elapsed().as_secs_f32() / NOTE_EDITOR_CLOSE_ANIMATION.as_secs_f32()).clamp(0.0, 1.0);
            let alpha = (f32::from(start_alpha) * (1.0 - progress)).round() as u8;
            unsafe { SetLayeredWindowAttributes(hwnd, 0, alpha, LWA_ALPHA); }
            data.alpha = alpha;
            if progress >= 1.0 {
                unsafe {
                    KillTimer(hwnd, NOTE_EDITOR_TIMER_ID);
                    DestroyWindow(hwnd);
                }
            }
        }
    }
}

unsafe fn remove_layered_style(hwnd: HWND) {
    let ex_style = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) };
    if ex_style & WS_EX_LAYERED as isize != 0 {
        unsafe {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex_style & !(WS_EX_LAYERED as isize));
            SetWindowPos(hwnd, null_mut(), 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER);
        }
    }
}

fn points_to_pixels(points: f32, scale: f32) -> i32 {
    (points * scale).ceil().max(1.0) as i32
}

fn create_note_font(height: i32) -> HFONT {
    const SEGOE_UI: [u16; 9] = [83, 101, 103, 111, 101, 32, 85, 73, 0];
    unsafe {
        CreateFontW(
            -height.max(1),
            0,
            0,
            0,
            FW_NORMAL as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            OUT_DEFAULT_PRECIS as u32,
            CLIP_DEFAULT_PRECIS as u32,
            ANTIALIASED_QUALITY as u32,
            (DEFAULT_PITCH | FF_DONTCARE) as u32,
            SEGOE_UI.as_ptr(),
        )
    }
}

const fn colorref(red: u8, green: u8, blue: u8) -> u32 {
    red as u32 | ((green as u32) << 8) | ((blue as u32) << 16)
}

unsafe fn call_original_proc(
    original_proc: isize,
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if original_proc == 0 {
        return unsafe { DefWindowProcW(hwnd, message, wparam, lparam) };
    }
    let procedure = unsafe { std::mem::transmute::<isize, WNDPROC>(original_proc) };
    unsafe { CallWindowProcW(procedure, hwnd, message, wparam, lparam) }
}

fn window_under_cursor() -> HWND {
    let mut cursor: POINT = unsafe { zeroed() };
    unsafe {
        if GetCursorPos(&mut cursor) == 0 {
            null_mut()
        } else {
            WindowFromPoint(cursor)
        }
    }
}

pub fn spawn_input_monitor<F, H>(
    stop: Arc<AtomicBool>,
    capture_active: Arc<AtomicBool>,
    pointer_active: Arc<AtomicBool>,
    undo_active: Arc<AtomicBool>,
    mut on_sample: F,
    on_hotkey: H,
    on_undo: impl Fn() + Send + Sync + 'static,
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
        let mut undo_registered = false;
        let mut undo_attempted = false;
        let mut last_cursor = None;
        let mut last_left_down = false;

        while !stop.load(Ordering::Acquire) {
            let mut message: MSG = unsafe { zeroed() };
            while unsafe { PeekMessageW(&mut message, null_mut(), 0, 0, PM_REMOVE) } != 0 {
                if message.message == WM_HOTKEY && message.wParam == HOTKEY_ID as usize {
                    on_hotkey();
                } else if message.message == WM_HOTKEY && message.wParam == UNDO_HOTKEY_ID as usize {
                    if undo_active.load(Ordering::Acquire) && cursor_over_current_process() {
                        on_undo();
                    }
                } else {
                    unsafe {
                        TranslateMessage(&message);
                        DispatchMessageW(&message);
                    }
                }
            }

            let wants_undo = undo_active.load(Ordering::Acquire) && cursor_over_current_process();
            if wants_undo && !undo_registered && !undo_attempted {
                undo_attempted = true;
                undo_registered = unsafe {
                    RegisterHotKey(
                        null_mut(),
                        UNDO_HOTKEY_ID,
                        MOD_CONTROL | MOD_NOREPEAT,
                        VK_Z,
                    )
                } != 0;
                if !undo_registered {
                    eprintln!("Peel: could not register Ctrl+Z for annotation undo");
                }
            } else if !wants_undo && undo_registered {
                unsafe { UnregisterHotKey(null_mut(), UNDO_HOTKEY_ID); }
                undo_registered = false;
                undo_attempted = false;
            } else if !wants_undo {
                undo_attempted = false;
            }

            let capturing = capture_active.load(Ordering::Acquire);
            let observing_pointer = pointer_active.load(Ordering::Acquire);
            if capturing || observing_pointer {
                if let Ok(cursor) = cursor_position() {
                    let left_down = unsafe { GetAsyncKeyState(VK_LBUTTON as i32) < 0 };
                    let changed = last_cursor != Some(cursor) || left_down != last_left_down;
                    if capturing || (observing_pointer && changed) {
                        on_sample(InputSample {
                            cursor,
                            left_down,
                            escape_down: unsafe { GetAsyncKeyState(VK_ESCAPE as i32) < 0 },
                        });
                    }
                    last_cursor = Some(cursor);
                    last_left_down = left_down;
                }
            }
            thread::sleep(Duration::from_millis(8));
        }

        if registered {
            unsafe { UnregisterHotKey(null_mut(), HOTKEY_ID); }
        }
        if undo_registered {
            unsafe { UnregisterHotKey(null_mut(), UNDO_HOTKEY_ID); }
        }
    });
}

fn cursor_over_current_process() -> bool {
    let window = window_under_cursor();
    if window.is_null() {
        return false;
    }
    let mut process_id = 0;
    unsafe { GetWindowThreadProcessId(window, &mut process_id) };
    process_id == std::process::id()
}

pub fn left_button_down() -> bool {
    unsafe { GetAsyncKeyState(VK_LBUTTON as i32) < 0 }
}

fn last_error(operation: &str) -> String {
    format!("{operation} failed with Windows error {}", std::io::Error::last_os_error())
}
