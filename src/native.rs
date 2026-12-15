use std::ffi::{OsString, c_void};
use std::mem::{size_of, zeroed};
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use windows_sys::Win32::Foundation::{GlobalFree, HGLOBAL, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BI_BITFIELDS, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BITMAPV5HEADER, BitBlt, CAPTUREBLT,
    CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW, CreateSolidBrush, DIB_RGB_COLORS, DeleteDC, DeleteObject,
    EnumDisplayMonitors, GetDIBits, GetMonitorInfoW, GetDC, HDC, HMONITOR, LCS_GM_IMAGES,
    HBRUSH, HFONT, HGDIOBJ, MONITORINFO, ReleaseDC, SRCCOPY, SelectObject, SetBkColor, SetBkMode,
    SetTextColor, ANTIALIASED_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH,
    FF_DONTCARE, FW_NORMAL, OUT_DEFAULT_PRECIS,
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
    GetAsyncKeyState, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, RegisterHotKey, SetFocus,
    UnregisterHotKey, VK_ESCAPE, VK_LBUTTON, VK_RETURN,
};
use windows_sys::Win32::UI::Controls::Dialogs::{
    CommDlgExtendedError, GetSaveFileNameW, OPENFILENAMEW, OFN_EXPLORER, OFN_NOCHANGEDIR,
    OFN_OVERWRITEPROMPT, OFN_PATHMUSTEXIST,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallWindowProcW, CreateWindowExW, DestroyWindow, DispatchMessageW, GetCursorPos,
    DefWindowProcW, GetForegroundWindow, GetWindowLongPtrW, GetWindowRect, GetWindowTextLengthW,
    GetWindowTextW, MSG, PeekMessageW, PM_REMOVE, SendMessageW, SetForegroundWindow,
    SetWindowLongPtrW, SetWindowPos, SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
    TranslateMessage, WNDPROC,
    WM_CLOSE, WM_HOTKEY, WM_KEYDOWN, WM_KILLFOCUS, WM_NCDESTROY, WindowFromPoint,
    ES_AUTOHSCROLL, GWLP_USERDATA, GWLP_WNDPROC, HWND_MESSAGE, HWND_TOPMOST, SWP_SHOWWINDOW,
    WS_CHILD, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, WS_TABSTOP, WS_VISIBLE,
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

struct NoteEditorData {
    host_proc: isize,
    edit_proc: isize,
    host_hwnd: isize,
    edit_hwnd: isize,
    previous_foreground: isize,
    on_commit: NoteCommit,
    on_cancel: NoteCancel,
    brush: HBRUSH,
    font: HFONT,
    closing: bool,
}

pub fn open_note_editor(
    rect: RectPx,
    initial_text: String,
    font_scale: f32,
    scale_x: f32,
    scale_y: f32,
    on_commit: impl Fn(String) + Send + Sync + 'static,
    on_cancel: impl Fn() + Send + Sync + 'static,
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
    let host = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            STATIC_CLASS.as_ptr(),
            [0u16].as_ptr(),
            WS_POPUP,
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

    let brush = unsafe { CreateSolidBrush(colorref(19, 16, 29)) };
    let font_height = ((12.0 * font_scale * scale_y).round() as i32).max(1);
    let font = create_note_font(font_height);
    if brush.is_null() || font.is_null() {
        unsafe {
            if !brush.is_null() { DeleteObject(brush as HGDIOBJ); }
            if !font.is_null() { DeleteObject(font as HGDIOBJ); }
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
        brush,
        font,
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
            DestroyWindow(host);
        }
        return Err(last_error("SetWindowLongPtrW note editor"));
    }
    unsafe { (*data_ptr).host_proc = host_proc; }

    let window_text: Vec<u16> = initial_text.encode_utf16().chain(std::iter::once(0)).collect();
    let edit = unsafe {
        CreateWindowExW(
            0,
            EDIT_CLASS.as_ptr(),
            window_text.as_ptr(),
            (WS_CHILD | WS_VISIBLE | WS_TABSTOP | ES_AUTOHSCROLL as u32) as _,
            0,
            0,
            rect.width().max(1),
            rect.height().max(1),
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
        SetWindowPos(
            host,
            HWND_TOPMOST,
            rect.left,
            rect.top,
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
        let margin = ((8.0 * font_scale * scale_x).round() as i32).max(1);
        let margins = (margin as u32 | ((margin as u32) << 16)) as isize;
        SendMessageW(edit, EM_SETMARGINS, 0x0003, margins);
        SetFocus(edit);
        SendMessageW(edit, EM_SETSEL, 0, -1);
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
    let data_ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut NoteEditorData };
    if data_ptr.is_null() {
        return unsafe { DefWindowProcW(hwnd, message, wparam, lparam) };
    }

    match message {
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
            unsafe { finish_note_editor(data_ptr, false, true); }
            0
        }
        WM_NCDESTROY => {
            let original_proc = unsafe { (*data_ptr).host_proc };
            unsafe {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                SetWindowLongPtrW(hwnd, GWLP_WNDPROC, original_proc);
                let result = call_original_proc(original_proc, hwnd, message, wparam, lparam);
                DeleteObject((*data_ptr).brush as HGDIOBJ);
                DeleteObject((*data_ptr).font as HGDIOBJ);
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
        WM_KEYDOWN if wparam == VK_RETURN as usize => {
            unsafe { finish_note_editor(data_ptr, true, true); }
            0
        }
        WM_KEYDOWN if wparam == VK_ESCAPE as usize => {
            unsafe { finish_note_editor(data_ptr, false, true); }
            0
        }
        WM_KILLFOCUS if !unsafe { (*data_ptr).closing } => {
            unsafe { finish_note_editor(data_ptr, false, false); }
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

unsafe fn finish_note_editor(data_ptr: *mut NoteEditorData, commit: bool, restore_focus: bool) {
    let data = unsafe { &mut *data_ptr };
    if data.closing {
        return;
    }
    data.closing = true;
    let previous_foreground = data.previous_foreground as HWND;
    if commit {
        let edit = data.edit_hwnd as HWND;
        let length = unsafe { GetWindowTextLengthW(edit) }.max(0) as usize;
        let mut text = vec![0u16; length.saturating_add(1)];
        let written = unsafe { GetWindowTextW(edit, text.as_mut_ptr(), text.len() as i32) }.max(0) as usize;
        (Arc::clone(&data.on_commit))(String::from_utf16_lossy(&text[..written.min(text.len())]));
    } else {
        (Arc::clone(&data.on_cancel))();
    }
    unsafe { DestroyWindow(data.host_hwnd as HWND); }
    if restore_focus && !previous_foreground.is_null() {
        unsafe { SetForegroundWindow(previous_foreground); }
    }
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
