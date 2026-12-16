use rune::{Color, Cursor, El, TextStyle, Tx, el, text};

use crate::cutout::{CutoutLayout, CutoutState};

const PANEL_GAP: f32 = 8.0;
const PANEL_BASE_HEIGHT: f32 = 68.0;
const PANEL_WIDTH: f32 = 340.0;
const NOTES_TOP: f32 = 72.0;
const NOTE_ROW_HEIGHT: f32 = 16.0;
const NOTE_ROW_GAP: f32 = 3.0;

const PANEL: Color = Color { r: 0.035, g: 0.030, b: 0.055, a: 0.985 };
const BORDER: Color = Color { r: 0.34, g: 0.29, b: 0.48, a: 0.78 };
const FIELD: Color = Color { r: 0.073, g: 0.063, b: 0.115, a: 1.0 };
const FIELD_BORDER: Color = Color { r: 0.28, g: 0.24, b: 0.39, a: 0.8 };
const TEXT: Color = Color { r: 0.94, g: 0.93, b: 0.98, a: 1.0 };
const MUTED: Color = Color { r: 0.68, g: 0.67, b: 0.76, a: 1.0 };

#[derive(Clone, Debug)]
pub(crate) struct Pin {
    pub(crate) x: u32,
    pub(crate) y: u32,
    pub(crate) note: String,
}

#[derive(Clone)]
struct Snapshot {
    overall_note: String,
    pins: Vec<Pin>,
}

#[derive(Default)]
pub(crate) struct State {
    pub(crate) open: bool,
    pub(crate) editing: bool,
    pub(crate) overall_note: String,
    pub(crate) pins: Vec<Pin>,
    undo: Vec<Snapshot>,
    editing_pin: Option<usize>,
    new_pin: Option<usize>,
}

impl State {
    pub(crate) fn has_annotations(&self) -> bool {
        !self.overall_note.trim().is_empty() || !self.pins.is_empty()
    }

    pub(crate) fn begin_overall_edit(&mut self) {
        self.editing = true;
        self.editing_pin = None;
        self.new_pin = None;
    }

    pub(crate) fn begin_pin_edit(&mut self, index: usize, is_new: bool) {
        self.editing = true;
        self.editing_pin = Some(index);
        self.new_pin = is_new.then_some(index);
    }

    pub(crate) fn committed_overall(&mut self, note: String) {
        if self.overall_note != note {
            self.save_undo();
            self.overall_note = note;
        }
        self.finish_editing();
    }

    pub(crate) fn committed_pin(&mut self, index: usize, note: String, is_new: bool) {
        let Some(pin) = self.pins.get(index) else {
            self.finish_editing();
            return;
        };
        if !is_new && note.trim().is_empty() {
            self.delete_pin(index);
            return;
        }
        if pin.note != note {
            self.save_undo();
            self.pins[index].note = note;
        }
        self.finish_editing();
    }

    pub(crate) fn add_pin(&mut self, pin: Pin) -> usize {
        self.save_undo();
        let index = self.pins.len();
        self.pins.push(pin);
        index
    }

    pub(crate) fn move_pin(&mut self, index: usize, x: u32, y: u32) -> bool {
        let Some(pin) = self.pins.get(index) else { return false };
        if (pin.x, pin.y) == (x, y) {
            return false;
        }
        self.save_undo();
        self.pins[index].x = x;
        self.pins[index].y = y;
        true
    }

    pub(crate) fn delete_pin(&mut self, index: usize) -> bool {
        if index >= self.pins.len() {
            return false;
        }
        self.save_undo();
        self.pins.remove(index);
        self.finish_editing();
        true
    }

    pub(crate) fn discard_added_pin(&mut self, index: usize) {
        if index < self.pins.len() {
            self.pins.remove(index);
            self.undo.pop();
        }
    }

    pub(crate) fn undo(&mut self) -> bool {
        if !self.open || self.editing {
            return false;
        }
        let Some(snapshot) = self.undo.pop() else { return false };
        self.overall_note = snapshot.overall_note;
        self.pins = snapshot.pins;
        true
    }

    fn save_undo(&mut self) {
        self.undo.push(Snapshot {
            overall_note: self.overall_note.clone(),
            pins: self.pins.clone(),
        });
    }

    pub(crate) fn cancel_editing(&mut self) -> bool {
        let removed = self.new_pin.take().is_some_and(|index| {
            if self.pins.get(index).is_some_and(|pin| pin.note.is_empty()) {
                self.pins.remove(index);
                self.undo.pop();
                true
            } else {
                false
            }
        });
        self.finish_editing();
        removed
    }

    fn finish_editing(&mut self) {
        self.editing = false;
        self.editing_pin = None;
        self.new_pin = None;
    }
}

pub(crate) fn panel_height(state: &State, frame_width: f32) -> f32 {
    let panel_width = frame_width.min(PANEL_WIDTH).max(120.0);
    let scale = panel_scale(frame_width);
    let note_width = (panel_width - 24.0 * scale).max(1.0);
    let rows_height = state
        .pins
        .iter()
        .enumerate()
        .map(|(index, pin)| {
            let chars_per_line = (note_width / (6.2 * scale).max(1.0)).max(1.0) as usize;
            let chars = pin.note.chars().count() + (index + 1).to_string().len() + 2;
            let lines = ((chars.max(1) + chars_per_line - 1) / chars_per_line).max(1);
            lines as f32 * NOTE_ROW_HEIGHT * scale + NOTE_ROW_GAP * scale
        })
        .sum::<f32>();
    (PANEL_BASE_HEIGHT * scale)
        .max(PANEL_BASE_HEIGHT)
        .max(NOTES_TOP * scale + rows_height)
}

pub(crate) fn panel_scale(frame_width: f32) -> f32 {
    (frame_width.min(PANEL_WIDTH).max(120.0) / PANEL_WIDTH).min(1.0)
}

pub(crate) fn reserve_height(state: &State, layout: CutoutLayout) -> f32 {
    PANEL_GAP + panel_height(state, layout.frame_size.0)
}

pub(crate) fn field_rect(layout: CutoutLayout) -> (f32, f32, f32, f32) {
    let panel_width = layout.frame_size.0.min(PANEL_WIDTH).max(120.0);
    let scale = panel_scale(layout.frame_size.0);
    let panel_x = (layout.frame_size.0 - panel_width) * 0.5;
    let panel_y = layout.image_origin.1 + layout.image_size.1 + PANEL_GAP;
    (
        panel_x + 12.0 * scale,
        panel_y + 29.0 * scale,
        panel_width - 24.0 * scale,
        30.0 * scale,
    )
}

pub(crate) fn view(state: &CutoutState, layout: CutoutLayout) -> El {
    if !state.annotate.open {
        return el();
    }

    let panel_width = layout.frame_size.0.min(PANEL_WIDTH).max(120.0);
    let scale = panel_scale(layout.frame_size.0);
    let panel_x = (layout.frame_size.0 - panel_width) * 0.5;
    let panel_y = layout.image_origin.1 + layout.image_size.1 + PANEL_GAP;
    let height = panel_height(&state.annotate, layout.frame_size.0);
    let (field_x, field_y, field_width, field_height) = field_rect(layout);
    let (value, value_color) = if state.annotate.overall_note.is_empty() {
        ("Click to write an overall note", MUTED)
    } else {
        (state.annotate.overall_note.as_str(), TEXT)
    };

    let mut panel = el()
        .key("peel-annotate-panel")
        .absolute(panel_x, panel_y)
        .size(panel_width, height)
        .radius(12.0 * scale)
        .fill(PANEL)
        .border(scale, BORDER)
        .child(
            text("Overall note")
                .font(TextStyle::new(12.0 * scale, 620.0))
                .color(TEXT)
                .absolute(12.0 * scale, 7.0 * scale)
                .size(panel_width - 24.0 * scale, 16.0 * scale),
        )
        .child(
            el()
                .key("peel-annotate-overall-note")
                .absolute(field_x - panel_x, field_y - panel_y)
                .size(field_width, field_height)
                .radius(7.0 * scale)
                .fill(FIELD)
                .border(scale, FIELD_BORDER)
                .hit()
                .role("button")
                .label("Edit overall note")
                .help("Edit the overall note; Enter saves and Escape cancels")
                .focusable(true)
                .press_on_return()
                .cursor(Cursor::Text)
                .on_press(|state: &mut CutoutState, tx: &mut Tx| state.open_overall_note(tx))
                .child(
                    text(value)
                        .font(TextStyle::new(12.0 * scale, 430.0))
                        .color(value_color)
                        .absolute(9.0 * scale, 6.0 * scale)
                        .size(field_width - 18.0 * scale, 18.0 * scale),
                ),
        );

    if state.annotate.editing && state.annotate.editing_pin.is_none() {
        panel = panel.child(
            text("Enter saves · Escape cancels")
                .font(TextStyle::new(9.0 * scale, 430.0))
                .color(MUTED)
                .absolute(12.0 * scale, 52.0 * scale)
                .size(panel_width - 24.0 * scale, 12.0 * scale),
        );
    }

    let mut note_y = NOTES_TOP * scale;
    for (index, pin) in state.annotate.pins.iter().enumerate() {
        let chars_per_line = ((panel_width - 24.0 * scale) / (6.2 * scale).max(1.0)).max(1.0) as usize;
        let chars = pin.note.chars().count() + (index + 1).to_string().len() + 2;
        let lines = ((chars.max(1) + chars_per_line - 1) / chars_per_line).max(1);
        let row_height = lines as f32 * NOTE_ROW_HEIGHT * scale;
        let value = if pin.note.is_empty() {
            format!("{}", index + 1)
        } else {
            format!("{}  {}", index + 1, pin.note)
        };
        panel = panel.child(
            text(value)
                .font(TextStyle::new(11.0 * scale, 450.0))
                .color(if pin.note.is_empty() { MUTED } else { TEXT })
                .absolute(12.0 * scale, note_y)
                .size(panel_width - 24.0 * scale, row_height),
        );
        note_y += row_height + NOTE_ROW_GAP * scale;
    }

    panel
}
