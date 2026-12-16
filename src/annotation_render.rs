use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr::null_mut;

use windows_sys::Win32::Foundation::{GetLastError, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    ANTIALIASED_QUALITY, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CLIP_DEFAULT_PRECIS,
    CreateCompatibleDC, CreateDIBSection, CreateFontW, DIB_RGB_COLORS, DEFAULT_CHARSET,
    DEFAULT_PITCH, DeleteDC, DeleteObject, DrawTextW, FF_DONTCARE, FW_BOLD, FW_NORMAL,
    GdiFlush, GetDC, OUT_DEFAULT_PRECIS, ReleaseDC,
    SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows_sys::Win32::Graphics::Gdi::{HDC, HFONT, HGDIOBJ};

use crate::annotate::Pin;

const DT_CENTER: u32 = 0x0000_0001;
const DT_VCENTER: u32 = 0x0000_0004;
const DT_WORDBREAK: u32 = 0x0000_0010;
const DT_SINGLELINE: u32 = 0x0000_0020;
const DT_CALCRECT: u32 = 0x0000_0400;
const DT_NOPREFIX: u32 = 0x0000_0800;

#[derive(Clone)]
struct NoteRow {
    number: Option<usize>,
    text: Vec<u16>,
    top: i32,
    height: i32,
    text_top: i32,
    text_left: i32,
    text_width: i32,
}

pub(crate) struct NotesLayout {
    pub(crate) height: u32,
    font_size: i32,
    badge_diameter: i32,
    margin: i32,
    rows: Vec<NoteRow>,
}

pub(crate) struct RenderedPixels {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) rgba: Vec<u8>,
}

pub(crate) fn measure_notes(width: u32, overall_note: &str, pins: &[Pin]) -> Result<NotesLayout, String> {
    let width = i32::try_from(width).map_err(|_| "The composition is too wide to annotate")?;
    let font_size = ((width as f32 / 52.0).round() as i32).max(18);
    let badge_diameter = ((font_size as f32 * 1.72).round() as i32).max(31);
    let margin = ((font_size as f32 * 1.1).round() as i32).max(18);
    let gap = ((font_size as f32 * 0.55).round() as i32).max(10);
    let row_padding = ((font_size as f32 * 0.42).round() as i32).max(8);
    let row_gap = ((font_size as f32 * 0.3).round() as i32).max(6);
    let body_width = (width - margin * 2).max(1);
    let pin_text_width = (body_width - badge_diameter - gap).max(1);

    let screen_dc = unsafe { GetDC(null_mut()) };
    if screen_dc.is_null() {
        return Err("Could not create a GDI context for note measurement".into());
    }
    let dc = unsafe { CreateCompatibleDC(screen_dc) };
    if dc.is_null() {
        unsafe { ReleaseDC(null_mut(), screen_dc) };
        return Err("Could not create a GDI context for note measurement".into());
    }
    let font = create_font(font_size, FW_NORMAL as i32);
    if font.is_null() {
        unsafe {
            DeleteDC(dc);
            ReleaseDC(null_mut(), screen_dc);
        }
        return Err("Could not create the annotation font".into());
    }
    let previous_font = unsafe { SelectObject(dc, font as HGDIOBJ) };
    unsafe { SetBkMode(dc, TRANSPARENT as i32); }

    let mut rows = Vec::with_capacity(pins.len() + usize::from(!overall_note.trim().is_empty()));
    let mut y = margin;
    if !overall_note.trim().is_empty() {
        let text = utf16(overall_note);
        let text_height = measure_text(dc, &text, body_width).max(font_size + 4);
        let height = text_height + row_padding * 2;
        rows.push(NoteRow {
            number: None,
            text,
            top: y,
            height,
            text_top: row_padding,
            text_left: margin,
            text_width: body_width,
        });
        y += height + row_gap;
    }

    for (index, pin) in pins.iter().enumerate() {
        let text = utf16(&pin.note);
        let text_height = if pin.note.trim().is_empty() {
            0
        } else {
            measure_text(dc, &text, pin_text_width).max(font_size + 4)
        };
        let height = text_height.max(badge_diameter) + row_padding * 2;
        rows.push(NoteRow {
            number: Some(index + 1),
            text,
            top: y,
            height,
            text_top: row_padding,
            text_left: margin + badge_diameter + gap,
            text_width: pin_text_width,
        });
        y += height + row_gap;
    }

    unsafe {
        SelectObject(dc, previous_font);
        DeleteObject(font as HGDIOBJ);
        DeleteDC(dc);
        ReleaseDC(null_mut(), screen_dc);
    }

    if rows.is_empty() {
        return Err("An annotation strip needs at least one note or pin".into());
    }
    y = y.saturating_sub(row_gap).saturating_add(margin);
    Ok(NotesLayout {
        height: u32::try_from(y.max(1)).map_err(|_| "The annotation strip is too tall")?,
        font_size,
        badge_diameter,
        margin,
        rows,
    })
}

pub(crate) fn render(
    width: u32,
    base_height: u32,
    base_rgba: &[u8],
    source_width: u32,
    source_height: u32,
    source_rect: (f64, f64, f64, f64),
    pins: &[Pin],
    notes: Option<&NotesLayout>,
) -> Result<RenderedPixels, String> {
    let base_bytes = (width as usize)
        .checked_mul(base_height as usize)
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or_else(|| "Annotated image dimensions are too large".to_owned())?;
    if width == 0 || base_height == 0 || base_rgba.len() != base_bytes {
        return Err("Composition pixels do not match their dimensions".into());
    }
    if pins.is_empty() && notes.is_none() {
        return Ok(RenderedPixels { width, height: base_height, rgba: base_rgba.to_vec() });
    }

    let height = base_height
        .checked_add(notes.map_or(0, |notes| notes.height))
        .ok_or_else(|| "Annotated image dimensions are too large".to_owned())?;
    let output_bytes = (width as usize)
        .checked_mul(height as usize)
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or_else(|| "Annotated image dimensions are too large".to_owned())?;
    let mut rgba = Vec::new();
    rgba.try_reserve_exact(output_bytes)
        .map_err(|_| "Not enough memory to render the annotations".to_owned())?;
    rgba.extend_from_slice(base_rgba);
    rgba.resize(output_bytes, 0);
    if notes.is_some() {
        rgba[base_bytes..].chunks_exact_mut(4).for_each(|pixel| pixel[3] = 255);
    }

    let screen_dc = unsafe { GetDC(null_mut()) };
    if screen_dc.is_null() {
        return Err("Could not create a GDI context for annotations".into());
    }
    let dc = unsafe { CreateCompatibleDC(screen_dc) };
    if dc.is_null() {
        unsafe { ReleaseDC(null_mut(), screen_dc) };
        return Err("Could not create a GDI context for annotations".into());
    }

    let mut bitmap_info: BITMAPINFO = unsafe { zeroed() };
    bitmap_info.bmiHeader = BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: width as i32,
        biHeight: -(height as i32),
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB,
        biSizeImage: 0,
        biXPelsPerMeter: 0,
        biYPelsPerMeter: 0,
        biClrUsed: 0,
        biClrImportant: 0,
    };
    let mut dib_bits: *mut c_void = null_mut();
    let bitmap = unsafe { CreateDIBSection(dc, &bitmap_info, DIB_RGB_COLORS, &mut dib_bits, null_mut(), 0) };
    if bitmap.is_null() || dib_bits.is_null() {
        unsafe {
            if !bitmap.is_null() { DeleteObject(bitmap as HGDIOBJ); }
            DeleteDC(dc);
            ReleaseDC(null_mut(), screen_dc);
        }
        return Err(format!("Could not allocate the annotation bitmap ({})", unsafe { GetLastError() }));
    }

    let old_bitmap = unsafe { SelectObject(dc, bitmap as HGDIOBJ) };
    let dib = unsafe { std::slice::from_raw_parts_mut(dib_bits.cast::<u8>(), output_bytes) };
    for (pixel, rgba_pixel) in dib.chunks_exact_mut(4).zip(rgba.chunks_exact(4)) {
        pixel[0] = rgba_pixel[2];
        pixel[1] = rgba_pixel[1];
        pixel[2] = rgba_pixel[0];
        pixel[3] = 0;
    }

    let mut canvas = Canvas { pixels: &mut *dib, width: width as i32, height: height as i32 };
    let result = draw_annotations(dc, &mut canvas, width, base_height, source_width, source_height, source_rect, pins, notes);
    unsafe { GdiFlush(); }
    if result.is_ok() {
        for (rgba_pixel, pixel) in rgba.chunks_exact_mut(4).zip(dib.chunks_exact(4)) {
            rgba_pixel[0] = pixel[2];
            rgba_pixel[1] = pixel[1];
            rgba_pixel[2] = pixel[0];
        }
    }

    unsafe {
        SelectObject(dc, old_bitmap);
        DeleteObject(bitmap as HGDIOBJ);
        DeleteDC(dc);
        ReleaseDC(null_mut(), screen_dc);
    }
    result?;
    Ok(RenderedPixels { width, height, rgba })
}

fn draw_annotations(
    dc: HDC,
    canvas: &mut Canvas,
    width: u32,
    base_height: u32,
    source_width: u32,
    source_height: u32,
    source_rect: (f64, f64, f64, f64),
    pins: &[Pin],
    notes: Option<&NotesLayout>,
) -> Result<(), String> {
    unsafe { SetBkMode(dc, TRANSPARENT as i32); }
    let screenshot_badge = ((width as f64 / 26.0).round() as i32).clamp(34, 84);
    let screenshot_font = ((screenshot_badge as f32 * 0.52).round() as i32).max(14);
    let bold_font = create_font(screenshot_font, FW_BOLD as i32);
    if bold_font.is_null() {
        return Err("Could not create the pin label font".into());
    }
    let old_font = unsafe { SelectObject(dc, bold_font as HGDIOBJ) };
    let mut badge_error = None;
    for (index, pin) in pins.iter().enumerate() {
        let center_x = source_rect.0 + ((pin.x.min(source_width.saturating_sub(1)) as f64 + 0.5) / source_width.max(1) as f64) * source_rect.2;
        let center_y = source_rect.1 + ((pin.y.min(source_height.saturating_sub(1)) as f64 + 0.5) / source_height.max(1) as f64) * source_rect.3;
        if let Err(error) = draw_badge(dc, canvas, center_x, center_y, screenshot_badge, index + 1) {
            badge_error = Some(error);
            break;
        }
    }
    unsafe {
        SelectObject(dc, old_font);
        DeleteObject(bold_font as HGDIOBJ);
    }
    if let Some(error) = badge_error {
        return Err(error);
    }

    let Some(notes) = notes else { return Ok(()) };
    let strip_top = base_height as i32;
    let strip_bottom = strip_top.saturating_add(notes.height as i32);
    let divider_height = (notes.font_size as f64 * 0.16).clamp(2.5, 6.5);
    unsafe { GdiFlush(); }
    canvas.fill_horizontal_gradient(
        0,
        strip_top,
        width as i32,
        strip_bottom,
        (255, 250, 246),
        (247, 247, 255),
        1.0,
    );
    canvas.fill_gradient_line(
        0,
        strip_top as f64 + 0.25,
        width as i32,
        divider_height,
        (157, 94, 255),
        (57, 137, 255),
    );

    let font = create_font(notes.font_size, FW_NORMAL as i32);
    let bold_font = create_font(((notes.badge_diameter as f32 * 0.52).round() as i32).max(14), FW_BOLD as i32);
    if font.is_null() || bold_font.is_null() {
        unsafe {
            if !font.is_null() { DeleteObject(font as HGDIOBJ); }
            if !bold_font.is_null() { DeleteObject(bold_font as HGDIOBJ); }
        }
        return Err("Could not create the notes strip font".into());
    }

    unsafe { SetTextColor(dc, colorref(34, 31, 39)); }
    let draw_rows = (|| -> Result<(), String> {
        for row in &notes.rows {
            let row_top = strip_top.saturating_add(row.top);
            if let Some(number) = row.number {
                let center_x = notes.margin as f64 + notes.badge_diameter as f64 / 2.0;
                let center_y = row_top as f64 + row.height as f64 / 2.0;
                unsafe { SelectObject(dc, bold_font as HGDIOBJ); }
                draw_badge(dc, canvas, center_x, center_y, notes.badge_diameter, number)?;
                unsafe {
                    SelectObject(dc, font as HGDIOBJ);
                    SetTextColor(dc, colorref(34, 31, 39));
                }
            }
            if !row.text.is_empty() {
                let mut text_rect = RECT {
                    left: row.text_left,
                    top: row_top + row.text_top,
                    right: row.text_left.saturating_add(row.text_width),
                    bottom: row_top.saturating_add(row.height),
                };
                unsafe {
                    DrawTextW(dc, row.text.as_ptr(), -1, &mut text_rect, DT_WORDBREAK | DT_NOPREFIX);
                }
            }
        }
        Ok(())
    })();
    unsafe {
        SelectObject(dc, font as HGDIOBJ);
        DeleteObject(font as HGDIOBJ);
        DeleteObject(bold_font as HGDIOBJ);
    }
    draw_rows
}

struct Canvas<'a> {
    pixels: &'a mut [u8],
    width: i32,
    height: i32,
}

impl Canvas<'_> {
    fn fill_horizontal_gradient(
        &mut self,
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
        start: (u8, u8, u8),
        end: (u8, u8, u8),
        opacity: f64,
    ) {
        let left = left.max(0);
        let right = right.min(self.width);
        let top = top.max(0);
        let bottom = bottom.min(self.height);
        let span = (right - left).max(1) as f64;
        for y in top..bottom {
            for x in left..right {
                let amount = ((x as f64 + 0.5 - left as f64) / span).clamp(0.0, 1.0);
                let color = interpolate_color(start, end, amount);
                self.blend_pixel(x, y, color, opacity);
            }
        }
    }

    fn fill_gradient_line(
        &mut self,
        left: i32,
        top: f64,
        right: i32,
        thickness: f64,
        start: (u8, u8, u8),
        end: (u8, u8, u8),
    ) {
        let line_top = top;
        let line_bottom = line_top + thickness.max(1.0);
        let top = line_top.floor() as i32;
        let bottom = line_bottom.ceil() as i32;
        let left = left.max(0);
        let right = right.min(self.width);
        for y in top.max(0)..bottom.min(self.height) {
            let pixel_top = y as f64;
            let coverage = (line_bottom.min(pixel_top + 1.0) - line_top.max(pixel_top)).clamp(0.0, 1.0);
            for x in left..right {
                let amount = ((x as f64 + 0.5 - left as f64) / (right - left).max(1) as f64).clamp(0.0, 1.0);
                let color = interpolate_color(start, end, amount);
                self.blend_pixel(x, y, color, coverage);
            }
        }
    }

    fn fill_circle(&mut self, center_x: f64, center_y: f64, radius: f64, feather: f64, color: (u8, u8, u8), opacity: f64) {
        let reach = radius + feather;
        let left = ((center_x - reach).floor() as i32).max(0);
        let right = ((center_x + reach).ceil() as i32).min(self.width);
        let top = ((center_y - reach).floor() as i32).max(0);
        let bottom = ((center_y + reach).ceil() as i32).min(self.height);
        for y in top..bottom {
            for x in left..right {
                let dx = x as f64 + 0.5 - center_x;
                let dy = y as f64 + 0.5 - center_y;
                let distance = (dx * dx + dy * dy).sqrt();
                let coverage = ((radius + feather / 2.0 - distance) / feather).clamp(0.0, 1.0) * opacity;
                if coverage <= 0.0 {
                    continue;
                }
                self.blend_pixel(x, y, color, coverage);
            }
        }
    }

    fn blend_pixel(&mut self, x: i32, y: i32, color: (u8, u8, u8), opacity: f64) {
        if opacity <= 0.0 {
            return;
        }
        let index = ((y * self.width + x) * 4) as usize;
        let pixel = &mut self.pixels[index..index + 3];
        for (channel, value) in pixel.iter_mut().zip([color.2, color.1, color.0]) {
            *channel = (value as f64 * opacity + *channel as f64 * (1.0 - opacity)).round() as u8;
        }
    }
}

fn interpolate_color(start: (u8, u8, u8), end: (u8, u8, u8), amount: f64) -> (u8, u8, u8) {
    let interpolate = |from: u8, to: u8| {
        (from as f64 + (to as f64 - from as f64) * amount).round() as u8
    };
    (interpolate(start.0, end.0), interpolate(start.1, end.1), interpolate(start.2, end.2))
}

fn draw_badge(dc: HDC, canvas: &mut Canvas, center_x: f64, center_y: f64, diameter: i32, number: usize) -> Result<(), String> {
    let diameter_f = diameter as f64;
    let radius = diameter_f / 2.0;
    let ring = (diameter_f * 0.09).max(2.0);
    unsafe { GdiFlush(); }
    canvas.fill_circle(center_x, center_y, radius, diameter_f * 0.52, (255, 90, 31), 0.18);
    canvas.fill_circle(center_x, center_y + diameter_f * 0.06, radius + diameter_f * 0.02, diameter_f * 0.16, (20, 12, 30), 0.32);
    canvas.fill_circle(center_x, center_y, radius, 1.0, (255, 255, 255), 1.0);
    canvas.fill_circle(center_x, center_y, radius - ring, 1.0, (255, 90, 31), 1.0);

    let outer_left = (center_x - radius).round() as i32;
    let outer_top = (center_y - radius).round() as i32;
    let number_text = utf16(&number.to_string());
    let mut text_rect = RECT {
        left: outer_left,
        top: outer_top,
        right: outer_left.saturating_add(diameter),
        bottom: outer_top.saturating_add(diameter),
    };
    unsafe {
        SetTextColor(dc, colorref(255, 255, 255));
        DrawTextW(dc, number_text.as_ptr(), -1, &mut text_rect, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
    }
    Ok(())
}

fn measure_text(dc: HDC, text: &[u16], width: i32) -> i32 {
    let mut rect = RECT { left: 0, top: 0, right: width.max(1), bottom: 0 };
    unsafe {
        DrawTextW(dc, text.as_ptr(), -1, &mut rect, DT_CALCRECT | DT_WORDBREAK | DT_NOPREFIX);
    }
    (rect.bottom - rect.top).max(1)
}

fn create_font(height: i32, weight: i32) -> HFONT {
    const SEGOE_UI: [u16; 9] = [83, 101, 103, 111, 101, 32, 85, 73, 0];
    unsafe {
        CreateFontW(
            -height.max(1),
            0,
            0,
            0,
            weight,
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

fn utf16(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

const fn colorref(red: u8, green: u8, blue: u8) -> u32 {
    red as u32 | ((green as u32) << 8) | ((blue as u32) << 16)
}
