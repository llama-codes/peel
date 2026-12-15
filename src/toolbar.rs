use rune::{Beat, Color, Cursor, El, Sequence, Shadow, el};

use crate::cutout::{CutoutState, Feedback};
use crate::icons::{self, Icon};

pub const WIDTH: f32 = 192.0;
pub const HEIGHT: f32 = 48.0;
const BUTTON_SIZE: f32 = 40.0;

const FEEDBACK_FADE: &[Beat] = &[
    Beat::new(0.0).opacity(1.0),
    Beat::new(1.0).opacity(0.78),
    Beat::new(1.6).opacity(0.0),
];

const BAR: Color = Color { r: 0.019, g: 0.016, b: 0.036, a: 0.98 };
const BAR_BORDER: Color = Color { r: 0.45, g: 0.40, b: 0.63, a: 0.6 };
const EDIT: Color = Color { r: 0.20, g: 0.085, b: 0.64, a: 1.0 };
const SUCCESS: Color = Color { r: 0.22, g: 0.57, b: 0.40, a: 1.0 };
const FAILURE: Color = Color { r: 0.68, g: 0.25, b: 0.34, a: 1.0 };
const ICON: Color = Color { r: 0.93, g: 0.91, b: 1.0, a: 1.0 };
const SHADOW: Shadow = Shadow {
    x: 0.0,
    y: 4.0,
    blur: 12.0,
    spread: 0.0,
    color: Color { r: 0.0, g: 0.0, b: 0.0, a: 0.34 },
    inset: false,
};

pub fn view(state: &CutoutState, origin: (f32, f32), scale: f32) -> El {
    let (edit_label, edit_help, edit_icon) = if state.editing {
        ("Done", "Done", Icon::Check)
    } else {
        ("Edit", "Edit screenshot", Icon::Wand)
    };
    let mut dock = el()
        .key("peel-toolbar")
        .absolute(origin.0, origin.1)
        .size(WIDTH * scale, HEIGHT * scale)
        .radius(16.0 * scale)
        .fill(BAR)
        .border(1.0 * scale, BAR_BORDER)
        .box_shadow(SHADOW);

    let mut edit = button(
        "peel-toolbar-edit",
        edit_label,
        edit_help,
        edit_icon,
        4.0 * scale,
        EDIT,
        scale,
        if state.editing { CutoutState::finish_editing } else { CutoutState::begin_editing },
    );
    if state.feedback == Some(Feedback::Failed) {
        edit = edit.child(feedback_mark(false, state.feedback_generation, scale));
    }
    dock = dock.child(edit);

    let mut copy = button(
        "peel-toolbar-copy",
        "Copy",
        "Copy to clipboard",
        Icon::Copy,
        52.0 * scale,
        Color::TRANSPARENT,
        scale,
        CutoutState::copy_current,
    );
    if state.feedback == Some(Feedback::Copied) {
        copy = copy.child(feedback_mark(true, state.feedback_generation, scale));
    } else if state.feedback == Some(Feedback::CopyFailed) {
        copy = copy.child(feedback_mark(false, state.feedback_generation, scale));
    }
    dock = dock.child(copy);

    let mut save = button(
        "peel-toolbar-save",
        "Save PNG",
        "Save as PNG",
        Icon::Save,
        100.0 * scale,
        Color::TRANSPARENT,
        scale,
        CutoutState::save_current,
    );
    if state.feedback == Some(Feedback::Saved) {
        save = save.child(feedback_mark(true, state.feedback_generation, scale));
    } else if state.feedback == Some(Feedback::SaveFailed) {
        save = save.child(feedback_mark(false, state.feedback_generation, scale));
    }
    dock = dock.child(save);

    let annotate_fill = if state.annotate.open { EDIT } else { Color::TRANSPARENT };
    let annotate = button(
        "peel-toolbar-annotate",
        "Annotate",
        "Add an overall note",
        Icon::Annotate,
        148.0 * scale,
        annotate_fill,
        scale,
        CutoutState::toggle_annotating,
    );
    dock.child(annotate)
}

fn button(
    key: &'static str,
    label: &'static str,
    help: &'static str,
    icon: Icon,
    x: f32,
    fill: Color,
    scale: f32,
    action: fn(&mut CutoutState),
) -> El {
    let icon_color = if matches!(icon, Icon::Wand | Icon::Annotate) {
        Color { r: 0.86, g: 0.78, b: 1.0, a: 1.0 }
    } else {
        ICON
    };
    el()
        .key(key)
        .absolute(x, 4.0 * scale)
        .size(BUTTON_SIZE * scale, BUTTON_SIZE * scale)
        .radius(12.0 * scale)
        .fill(fill)
        .hover_fill(Color { r: 0.18, g: 0.12, b: 0.38, a: 1.0 })
        .press_fill(Color { r: 0.10, g: 0.065, b: 0.21, a: 1.0 })
        .hit()
        .role("button")
        .label(label)
        .help(help)
        .focusable(true)
        .press_on_return()
        .cursor(Cursor::Pointer)
        .on_press(action)
        .child(icons::view(icon, icon_color, 22.0 * scale).absolute(9.0 * scale, 9.0 * scale))
}

fn feedback_mark(success: bool, generation: u64, scale: f32) -> El {
    let (fill, icon) = if success { (SUCCESS, Icon::Check) } else { (FAILURE, Icon::Close) };
    el()
        .key(format!("peel-toolbar-feedback-{generation}"))
        .absolute(27.0 * scale, 27.0 * scale)
        .size(12.0 * scale, 12.0 * scale)
        .radius(6.0 * scale)
        .fill(fill)
        .border(1.0 * scale, BAR)
        .sequence(Sequence::new(FEEDBACK_FADE))
        .child(icons::view(icon, Color::WHITE, 7.0 * scale).absolute(2.5 * scale, 2.5 * scale))
}
