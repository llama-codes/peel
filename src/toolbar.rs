use rune::{Beat, Color, Cursor, El, Sequence, Shadow, TextStyle, el, text};

use crate::cutout::{CutoutState, Feedback};

pub const WIDTH: f32 = 314.0;
pub const HEIGHT: f32 = 42.0;

const FEEDBACK_FADE: &[Beat] = &[
    Beat::new(0.0).opacity(1.0),
    Beat::new(1.0).opacity(0.78),
    Beat::new(1.6).opacity(0.0),
];

const BAR: Color = Color { r: 0.075, g: 0.071, b: 0.105, a: 0.985 };
const BAR_BORDER: Color = Color { r: 0.62, g: 0.58, b: 0.73, a: 0.8 };
const TEXT: Color = Color { r: 0.96, g: 0.95, b: 1.0, a: 1.0 };
const BUTTON: Color = Color { r: 0.15, g: 0.14, b: 0.2, a: 0.98 };
const BUTTON_BORDER: Color = Color { r: 0.5, g: 0.47, b: 0.59, a: 0.45 };
const EDIT: Color = Color { r: 0.33, g: 0.28, b: 0.5, a: 1.0 };
const CLOSE: Color = Color { r: 0.34, g: 0.16, b: 0.22, a: 1.0 };
const SHADOW: Shadow = Shadow {
    x: 0.0,
    y: 4.0,
    blur: 12.0,
    spread: 0.0,
    color: Color { r: 0.0, g: 0.0, b: 0.0, a: 0.34 },
    inset: false,
};

pub fn view(state: &CutoutState, origin: (f32, f32), scale: f32) -> El {
    let status = match state.feedback {
        Some(Feedback::Copied) => ("Copied", Color { r: 0.7, g: 0.94, b: 0.82, a: 1.0 }),
        Some(Feedback::Saved) => ("Saved", Color { r: 0.7, g: 0.94, b: 0.82, a: 1.0 }),
        Some(Feedback::Failed) => ("Failed", Color { r: 1.0, g: 0.67, b: 0.69, a: 1.0 }),
        None if state.editing => ("Editing", Color { r: 0.82, g: 0.76, b: 1.0, a: 1.0 }),
        None => ("Peel", TEXT),
    };
    let mut status_slot = el()
        .key("peel-toolbar-status")
        .absolute(8.0 * scale, 14.0 * scale)
        .size(58.0 * scale, 14.0 * scale)
        .center()
        .child(text(status.0).font(TextStyle::new(12.0 * scale, 600.0)).color(status.1));
    if state.feedback.is_some() {
        status_slot = status_slot
            .key(format!("peel-toolbar-status-{}", state.feedback_generation))
            .sequence(Sequence::new(FEEDBACK_FADE));
    }

    let edit_label = if state.editing { "Done" } else { "Edit" };
    el()
        .key("peel-toolbar")
        .absolute(origin.0, origin.1)
        .size(WIDTH * scale, HEIGHT * scale)
        .radius(11.0 * scale)
        .fill(BAR)
        .border(1.0 * scale, BAR_BORDER)
        .box_shadow(SHADOW)
        .child(status_slot)
        .child(button(
            "peel-toolbar-edit",
            edit_label,
            72.0 * scale,
            7.0 * scale,
            48.0 * scale,
            28.0 * scale,
            EDIT,
            scale,
            if state.editing { CutoutState::finish_editing } else { CutoutState::begin_editing },
        ))
        .child(button("peel-toolbar-copy", "Copy", 123.0 * scale, 7.0 * scale, 48.0 * scale, 28.0 * scale, BUTTON, scale, CutoutState::copy_current))
        .child(button("peel-toolbar-save", "Save", 174.0 * scale, 7.0 * scale, 48.0 * scale, 28.0 * scale, BUTTON, scale, CutoutState::save_current))
        .child(button("peel-toolbar-close", "Close", 225.0 * scale, 7.0 * scale, 78.0 * scale, 28.0 * scale, CLOSE, scale, CutoutState::dismiss))
}

fn button(
    key: &'static str,
    label: &'static str,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    fill: Color,
    scale: f32,
    action: fn(&mut CutoutState),
) -> El {
    el()
        .key(key)
        .absolute(x, y)
        .size(width, height)
        .radius(7.0 * scale)
        .fill(fill)
        .border(1.0 * scale, BUTTON_BORDER)
        .hover_fill(Color::WHITE.alpha(0.16))
        .hover_border(Color { r: 0.87, g: 0.82, b: 1.0, a: 0.82 })
        .press_fill(Color::WHITE.alpha(0.24))
        .hit()
        .cursor(Cursor::Pointer)
        .on_press(action)
        .center()
        .child(
            text(label)
                .key(format!("{key}-label"))
                .font(TextStyle::new(12.5 * scale, 550.0))
                .color(TEXT),
        )
}
