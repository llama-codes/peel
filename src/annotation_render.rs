use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr::null_mut;

use windows_sys::Win32::Foundation::{GetLastError, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    ANTIALIASED_QUALITY, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CLIP_DEFAULT_PRECIS,
    CreateCompatibleDC, CreateDIBSection, CreateFontW, CreatePen, CreateSolidBrush,
    DIB_RGB_COLORS, DEFAULT_CHARSET, DEFAULT_PITCH, DeleteDC, DeleteObject, DrawTextW, Ellipse,
    FF_DONTCARE, FillRect, FW_BOLD, FW_NORMAL, GetDC, OUT_DEFAULT_PRECIS, PS_SOLID, ReleaseDC,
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

    let result = draw_annotations(dc, width, base_height, source_width, source_height, source_rect, pins, notes);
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
        if let Err(error) = draw_badge(dc, center_x.round() as i32, center_y.round() as i32, screenshot_badge, index + 1) {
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
    let strip = RECT {
        left: 0,
        top: strip_top,
        right: width as i32,
        bottom: strip_top.saturating_add(notes.height as i32),
    };
    let background = unsafe { CreateSolidBrush(colorref(247, 246, 243)) };
    if background.is_null() {
        return Err("Could not create the notes strip background".into());
    }
    let divider_height = (notes.font_size / 8).max(2);
    let divider_rect = RECT { left: 0, top: strip_top, right: width as i32, bottom: strip_top + divider_height };
    let divider = unsafe { CreateSolidBrush(colorref(196, 190, 205)) };
    if divider.is_null() {
        unsafe { DeleteObject(background as HGDIOBJ); }
        return Err("Could not create the notes strip divider".into());
    }
    unsafe {
        FillRect(dc, &strip, background);
        FillRect(dc, &divider_rect, divider);
        DeleteObject(background as HGDIOBJ);
        DeleteObject(divider as HGDIOBJ);
    }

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
                let center_x = notes.margin + notes.badge_diameter / 2;
                let center_y = row_top + row.height / 2;
                unsafe { SelectObject(dc, bold_font as HGDIOBJ); }
                draw_badge(dc, center_x, center_y, notes.badge_diameter, number)?;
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

fn draw_badge(dc: HDC, center_x: i32, center_y: i32, diameter: i32, number: usize) -> Result<(), String> {
    let outer_left = center_x - diameter / 2;
    let outer_top = center_y - diameter / 2;
    let outer_right = outer_left.saturating_add(diameter);
    let outer_bottom = outer_top.saturating_add(diameter);
    let white_brush = unsafe { CreateSolidBrush(colorref(255, 255, 255)) };
    let white_pen = unsafe { CreatePen(PS_SOLID, 1, colorref(255, 255, 255)) };
    let red_brush = unsafe { CreateSolidBrush(colorref(255, 90, 31)) };
    let red_pen = unsafe { CreatePen(PS_SOLID, 1, colorref(255, 90, 31)) };
    if white_brush.is_null() || white_pen.is_null() || red_brush.is_null() || red_pen.is_null() {
        unsafe {
            if !white_brush.is_null() { DeleteObject(white_brush as HGDIOBJ); }
            if !white_pen.is_null() { DeleteObject(white_pen as HGDIOBJ); }
            if !red_brush.is_null() { DeleteObject(red_brush as HGDIOBJ); }
            if !red_pen.is_null() { DeleteObject(red_pen as HGDIOBJ); }
        }
        return Err("Could not create a pin badge".into());
    }
    let edge_brush = unsafe { CreateSolidBrush(colorref(58, 36, 30)) };
    let edge_pen = unsafe { CreatePen(PS_SOLID, 1, colorref(58, 36, 30)) };
    if edge_brush.is_null() || edge_pen.is_null() {
        unsafe {
            if !edge_brush.is_null() { DeleteObject(edge_brush as HGDIOBJ); }
            if !edge_pen.is_null() { DeleteObject(edge_pen as HGDIOBJ); }
            DeleteObject(white_brush as HGDIOBJ);
            DeleteObject(white_pen as HGDIOBJ);
            DeleteObject(red_brush as HGDIOBJ);
            DeleteObject(red_pen as HGDIOBJ);
        }
        return Err("Could not create a pin badge".into());
    }
    let edge = (diameter / 22).max(1);
    let old_brush = unsafe { SelectObject(dc, edge_brush as HGDIOBJ) };
    let old_pen = unsafe { SelectObject(dc, edge_pen as HGDIOBJ) };
    unsafe { Ellipse(dc, outer_left - edge, outer_top - edge, outer_right + edge, outer_bottom + edge); }
    unsafe {
        SelectObject(dc, white_brush as HGDIOBJ);
        SelectObject(dc, white_pen as HGDIOBJ);
        Ellipse(dc, outer_left, outer_top, outer_right, outer_bottom);
        SelectObject(dc, red_brush as HGDIOBJ);
        SelectObject(dc, red_pen as HGDIOBJ);
    }
    let inset = (diameter as f32 * 0.12).round() as i32;
    unsafe {
        Ellipse(
            dc,
            outer_left + inset,
            outer_top + inset,
            outer_right - inset,
            outer_bottom - inset,
        );
    }
    unsafe {
        SelectObject(dc, old_pen);
        SelectObject(dc, old_brush);
        DeleteObject(white_brush as HGDIOBJ);
        DeleteObject(white_pen as HGDIOBJ);
        DeleteObject(red_brush as HGDIOBJ);
        DeleteObject(red_pen as HGDIOBJ);
        DeleteObject(edge_brush as HGDIOBJ);
        DeleteObject(edge_pen as HGDIOBJ);
    }

    let number_text = utf16(&number.to_string());
    let mut text_rect = RECT { left: outer_left, top: outer_top, right: outer_right, bottom: outer_bottom };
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
