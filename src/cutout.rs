use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex};

use rune::{
    Beat, Color, Cursor, Cx, DisplayTarget, Easing, El, NativeDisplayId, OverlayHandle,
    OverlayInput, Pixels, Shadow, ShadowBeat, ShadowSequence, Sequence, Spring, SurfaceFit,
    Tx, el,
};

use crate::annotate::{self, State as AnnotateState};
use crate::composition::{self, AspectRatio, Background, Settings};
use crate::editor::{self, EditorLayout};
use crate::native::{Monitor, Point, RectPx};
use crate::{export, magic, native, toolbar};

static LIFT: LazyLock<[Beat; 43]> = LazyLock::new(|| {
    let spring = Spring::new(0.32, 0.25);
    // Normalize the spring's impulse so the peak reaches the intended 4% lift.
    let peak = (1..=42)
        .map(|i| spring.sample(0.0, 1.0, 0.0, i as f32 / 120.0).0)
        .fold(f32::EPSILON, f32::max);
    std::array::from_fn(|i| {
        let t = i as f32 / 120.0;
        let lift = if i == 42 { 0.0 } else { spring.sample(0.0, 1.0, 0.0, t).0 / peak };
        Beat::new(t as f64)
            .scale(1.0 + lift * 0.04)
            .translate(0.0, -8.0 * lift)
            .rotate(0.028 * lift)
            .easing(Easing::LINEAR)
    })
});

const LIFT_SHADOW: &[ShadowBeat] = &[
    ShadowBeat::new(0.0).offset(0.0, 8.0).blur(18.0).alpha(1.0),
    ShadowBeat::new(0.06)
        .offset(0.0, 12.0)
        .blur(24.0)
        .alpha(1.35)
        .easing(Easing::EASE_OUT),
    ShadowBeat::new(0.3)
        .offset(0.0, 9.0)
        .blur(20.0)
        .alpha(1.08)
        .easing(Easing::EASE_OUT),
    ShadowBeat::new(0.35).offset(0.0, 8.0).blur(18.0).alpha(1.0),
];

const SHADOW: Shadow = Shadow {
    x: 0.0,
    y: 8.0,
    blur: 18.0,
    spread: 0.0,
    color: Color { r: 0.0, g: 0.0, b: 0.0, a: 0.28 },
    inset: false,
};

const SHADOW_PADDING: f32 = 36.0;
const CLOSE_SIZE: f32 = 24.0;
const CLOSE_GAP: f32 = 5.0;
const CONTROL_GAP: f32 = 8.0;
const FRAME_RADIUS: f32 = 8.0;
const IMAGE_INSET: f32 = 1.5;
const RESULT_MARGIN: f32 = 20.0;
const MAGIC_PADDING: f32 = 84.0;
struct ComposedImage {
    preview: Pixels,
    export: Option<Pixels>,
    source_rect: composition::ImageRect,
}

struct PinDrag {
    index: usize,
    origin: Point,
    last_cursor: Point,
    preview: (u32, u32),
    frame: RectPx,
    moved: bool,
    heading: (f32, f32),
}

#[derive(Clone, Copy, Default)]
struct PinVisualState {
    id: u64,
    place_serial: Option<u64>,
    note_save_serial: u64,
    move_serial: u64,
    previous_number: Option<usize>,
    number_serial: u64,
    entry_serial: u64,
}

#[derive(Clone, Copy)]
struct PinDeletion {
    id: u64,
    position: (u32, u32),
    number: usize,
    serial: u64,
}

struct CopyMagic {
    serial: u64,
    pin_positions: Vec<(u32, u32)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Feedback {
    Copied,
    Saved,
    CopyFailed,
    SaveFailed,
    Failed,
}

#[derive(Clone, Copy)]
pub struct CutoutLayout {
    pub placement: rune::OverlayPlacement,
    pub frame_size: (f32, f32),
    pub image_origin: (f32, f32),
    pub image_size: (f32, f32),
    pub image_center: (f32, f32),
    pub close_origin: (f32, f32),
    pub close_size: (f32, f32),
    pub toolbar_origin: (f32, f32),
    pub toolbar_scale: f32,
    pub frame_rect: RectPx,
    pub editor: Option<EditorLayout>,
    pub monitor: Monitor,
    pub magic_enabled: bool,
    pub magic_corner: usize,
}

impl CutoutLayout {
    pub fn new(monitor: Monitor, selection: RectPx, release_point: Point, reduced_motion: bool) -> Option<Self> {
        let selection = selection.intersect(monitor.bounds())?;
        let (scale_x, scale_y) = monitor.scale();
        let bounds = monitor.bounds();
        let close_width_px = points_to_pixels(CLOSE_SIZE, scale_x).min(monitor.width);
        let close_height_px = points_to_pixels(CLOSE_SIZE, scale_y).min(monitor.height);
        let (monitor_width, monitor_height) = monitor.logical_size();
        let toolbar_scale = (monitor_width / toolbar::WIDTH)
            .min(monitor_height / toolbar::HEIGHT)
            .min(1.0);
        let toolbar_width_px = points_to_pixels(toolbar::WIDTH * toolbar_scale, scale_x).min(monitor.width);
        let toolbar_height_px = points_to_pixels(toolbar::HEIGHT * toolbar_scale, scale_y).min(monitor.height);
        let magic_padding_x = if reduced_motion { 0 } else { points_to_pixels(MAGIC_PADDING, scale_x) };
        let magic_padding_y = if reduced_motion { 0 } else { points_to_pixels(MAGIC_PADDING, scale_y) };
        let shadow_x_px = points_to_pixels(SHADOW_PADDING, scale_x) + magic_padding_x + selection.width() / 50;
        let shadow_y_px = points_to_pixels(SHADOW_PADDING, scale_y) + magic_padding_y + selection.height() / 50;
        let close_gap_px = points_to_pixels(CLOSE_GAP, scale_y);
        let close = close_rect(bounds, selection, close_width_px, close_height_px, close_gap_px);
        let toolbar = toolbar_rect(
            bounds,
            selection,
            close,
            toolbar_width_px,
            toolbar_height_px,
            points_to_pixels(CONTROL_GAP, scale_x),
            points_to_pixels(CONTROL_GAP, scale_y),
        );
        let toolbar_shadow_x = points_to_pixels(16.0, scale_x);
        let toolbar_shadow_y = points_to_pixels(16.0, scale_y);
        let frame_left = selection
            .left
            .saturating_sub(shadow_x_px)
            .min(close.left)
            .min(toolbar.left.saturating_sub(toolbar_shadow_x))
            .max(bounds.left);
        let frame_right = selection
            .right
            .saturating_add(shadow_x_px)
            .max(close.right)
            .max(toolbar.right.saturating_add(toolbar_shadow_x))
            .min(bounds.right);
        let frame_top = selection
            .top
            .saturating_sub(shadow_y_px)
            .min(close.top)
            .min(toolbar.top.saturating_sub(toolbar_shadow_y))
            .max(bounds.top);
        let frame_bottom = selection
            .bottom
            .saturating_add(shadow_y_px)
            .max(close.bottom)
            .max(toolbar.bottom.saturating_add(toolbar_shadow_y))
            .min(bounds.bottom);
        let frame_rect = RectPx { left: frame_left, top: frame_top, right: frame_right, bottom: frame_bottom };
        let frame_width = frame_rect.width();
        let frame_height = frame_rect.height();
        if frame_width <= 0 || frame_height <= 0 {
            return None;
        }

        let crop_origin = (
            (selection.left - frame_left) as f32 / scale_x,
            (selection.top - frame_top) as f32 / scale_y,
        );
        let crop_size = (selection.width() as f32 / scale_x, selection.height() as f32 / scale_y);
        let image_origin = (crop_origin.0 - IMAGE_INSET, crop_origin.1 - IMAGE_INSET);
        let image_size = (crop_size.0 + IMAGE_INSET * 2.0, crop_size.1 + IMAGE_INSET * 2.0);
        Some(Self {
            placement: placement_for(monitor, frame_rect),
            frame_size: (frame_width as f32 / scale_x, frame_height as f32 / scale_y),
            image_origin,
            image_size,
            image_center: (crop_origin.0 + crop_size.0 * 0.5, crop_origin.1 + crop_size.1 * 0.5),
            close_origin: ((close.left - frame_left) as f32 / scale_x, (close.top - frame_top) as f32 / scale_y),
            close_size: (close_width_px as f32 / scale_x, close_height_px as f32 / scale_y),
            toolbar_origin: ((toolbar.left - frame_left) as f32 / scale_x, (toolbar.top - frame_top) as f32 / scale_y),
            toolbar_scale,
            frame_rect,
            editor: None,
            monitor,
            magic_enabled: !reduced_motion,
            magic_corner: usize::from(release_point.x >= selection.left + selection.width() / 2)
                + 2 * usize::from(release_point.y >= selection.top + selection.height() / 2),
        })
    }

    fn editor(monitor: Monitor, center: Point, editor: EditorLayout) -> Option<Self> {
        let (scale_x, scale_y) = monitor.scale();
        let width_px = points_to_pixels(editor.window_size.0, scale_x).min(monitor.width);
        let height_px = points_to_pixels(editor.window_size.1, scale_y).min(monitor.height);
        let preferred_left = (center.x as f32 - editor.composition_center.0 * scale_x).round() as i32;
        let preferred_top = (center.y as f32 - editor.composition_center.1 * scale_y).round() as i32;
        let frame_rect = clamped_frame(monitor, preferred_left, preferred_top, width_px, height_px);
        Some(Self {
            placement: placement_for(monitor, frame_rect),
            frame_size: (frame_rect.width() as f32 / scale_x, frame_rect.height() as f32 / scale_y),
            image_origin: editor.preview_rect.into_origin(),
            image_size: (editor.preview_rect.2, editor.preview_rect.3),
            image_center: editor.composition_center,
            close_origin: editor.close_origin,
            close_size: editor.close_size,
            toolbar_origin: editor.toolbar_origin,
            toolbar_scale: editor.toolbar_scale,
            frame_rect,
            editor: Some(editor),
            monitor,
            magic_enabled: false,
            magic_corner: 0,
        })
    }

    fn result(monitor: Monitor, center: Point, image_width: u32, image_height: u32) -> Option<Self> {
        let (scale_x, scale_y) = monitor.scale();
        let (monitor_width, monitor_height) = monitor.logical_size();
        let edge_margin = 8.0;
        let maximum_width = (monitor_width - edge_margin * 2.0).max(1.0);
        let maximum_height = (monitor_height - edge_margin * 2.0).max(1.0);
        let width_scale = if maximum_width >= 294.0 {
            ((maximum_width - 74.0) / (toolbar::WIDTH + 28.0)).max(0.0)
        } else {
            ((maximum_width - 92.0) / toolbar::WIDTH).max(0.0)
        };
        let height_scale = ((maximum_height - 53.0) / toolbar::HEIGHT).max(0.0);
        let toolbar_scale = width_scale.min(height_scale).min(1.0).max(0.1);
        let toolbar_width = toolbar::WIDTH * toolbar_scale;
        let toolbar_height = toolbar::HEIGHT * toolbar_scale;
        let close_size = (28.0 * toolbar_scale).max(18.0);
        let source_width = image_width as f32 / scale_x;
        let source_height = image_height as f32 / scale_y;
        let content_max_width = (maximum_width - RESULT_MARGIN * 2.0 - IMAGE_INSET * 2.0).max(1.0);
        let content_max_height = (maximum_height - toolbar_height - 53.0).max(1.0);
        let display_scale = (content_max_width / source_width)
            .min(content_max_height / source_height)
            .min(1.0);
        let content_width = source_width * display_scale;
        let content_height = source_height * display_scale;
        let image_width = content_width + IMAGE_INSET * 2.0;
        let image_height = content_height + IMAGE_INSET * 2.0;
        let frame_width = image_width.max(toolbar_width + close_size + 34.0) + RESULT_MARGIN * 2.0;
        let frame_height = toolbar_height + 16.0 + image_height + 34.0;
        let image_origin = ((frame_width - image_width) * 0.5, toolbar_height + 16.0);
        let image_center = (image_origin.0 + image_width * 0.5, image_origin.1 + image_height * 0.5);
        let width_px = points_to_pixels(frame_width.min(maximum_width), scale_x).min(monitor.width);
        let height_px = points_to_pixels(frame_height.min(maximum_height), scale_y).min(monitor.height);
        let preferred_left = (center.x as f32 - image_center.0 * scale_x).round() as i32;
        let preferred_top = (center.y as f32 - image_center.1 * scale_y).round() as i32;
        let frame_rect = clamped_frame(monitor, preferred_left, preferred_top, width_px, height_px);
        let toolbar_origin = (RESULT_MARGIN, 6.0);
        let close_origin = (frame_width - close_size - 8.0, 6.0);
        Some(Self {
            placement: placement_for(monitor, frame_rect),
            frame_size: (frame_rect.width() as f32 / scale_x, frame_rect.height() as f32 / scale_y),
            image_origin,
            image_size: (image_width, image_height),
            image_center,
            close_origin,
            close_size: (close_size, close_size),
            toolbar_origin,
            toolbar_scale,
            frame_rect,
            editor: None,
            monitor,
            magic_enabled: false,
            magic_corner: 0,
        })
    }

    fn relocate(mut self, monitor: Monitor, frame_rect: RectPx) -> Self {
        let (scale_x, scale_y) = monitor.scale();
        self.monitor = monitor;
        self.frame_rect = frame_rect;
        self.frame_size = (frame_rect.width() as f32 / scale_x, frame_rect.height() as f32 / scale_y);
        self.placement = placement_for(monitor, frame_rect);
        self
    }

    fn expand_for_annotation(mut self, panel_height: f32) -> Self {
        let (scale_x, scale_y) = self.monitor.scale();
        let original = self.frame_rect;
        let expanded = clamped_frame(
            self.monitor,
            original.left,
            original.top,
            original.width(),
            original.height().saturating_add(points_to_pixels(panel_height, scale_y)),
        );
        let shifted_y = (original.top - expanded.top) as f32 / scale_y;
        self.image_origin.1 += shifted_y;
        self.image_center.1 += shifted_y;
        self.toolbar_origin.1 += shifted_y;
        self.close_origin.1 += shifted_y;
        self.frame_rect = expanded;
        self.frame_size = (expanded.width() as f32 / scale_x, expanded.height() as f32 / scale_y);
        self.placement = placement_for(self.monitor, expanded);
        self
    }

    fn translate_frame(self, dx: i32, dy: i32) -> Self {
        let frame = RectPx {
            left: self.frame_rect.left.saturating_add(dx),
            top: self.frame_rect.top.saturating_add(dy),
            right: self.frame_rect.right.saturating_add(dx),
            bottom: self.frame_rect.bottom.saturating_add(dy),
        };
        self.relocate(self.monitor, frame)
    }
}

pub struct CutoutState {
    image: Option<Pixels>,
    composition: Option<ComposedImage>,
    layout: Option<CutoutLayout>,
    generation: u64,
    pub(crate) editing: bool,
    toolbar_visible: bool,
    pub(crate) feedback: Option<Feedback>,
    pub(crate) feedback_generation: u64,
    pub(crate) settings: Settings,
    pub(crate) annotate: AnnotateState,
    monitor: Monitor,
    monitors: Vec<Monitor>,
    dismiss_handle: Arc<Mutex<Option<OverlayHandle<CutoutState>>>>,
    note_editor: Arc<Mutex<Option<native::NoteEditor>>>,
    visible: Arc<AtomicBool>,
    pointer_active: Arc<AtomicBool>,
    undo_active: Arc<AtomicBool>,
    annotate_base_layout: Option<CutoutLayout>,
    annotate_open_frame: Option<RectPx>,
    pin_drag: Option<PinDrag>,
    pointer_left_down: bool,
    pin_visuals: Vec<PinVisualState>,
    next_pin_visual_id: u64,
    pin_deletion: Option<PinDeletion>,
    next_pin_effect_serial: u64,
    annotate_entry_serial: u64,
    next_annotate_entry_serial: u64,
    copy_magic: Option<CopyMagic>,
    next_copy_magic_serial: u64,
}

impl CutoutState {
    pub fn new(
        dismiss_handle: Arc<Mutex<Option<OverlayHandle<CutoutState>>>>,
        note_editor: Arc<Mutex<Option<native::NoteEditor>>>,
        visible: Arc<AtomicBool>,
        pointer_active: Arc<AtomicBool>,
        undo_active: Arc<AtomicBool>,
        monitor: Monitor,
        monitors: Vec<Monitor>,
    ) -> Self {
        Self {
            image: None,
            composition: None,
            layout: None,
            generation: 0,
            editing: false,
            toolbar_visible: false,
            feedback: None,
            feedback_generation: 0,
            settings: Settings::default(),
            annotate: AnnotateState::default(),
            monitor,
            monitors,
            dismiss_handle,
            note_editor,
            visible,
            pointer_active,
            undo_active,
            annotate_base_layout: None,
            annotate_open_frame: None,
            pin_drag: None,
            pointer_left_down: false,
            pin_visuals: Vec::new(),
            next_pin_visual_id: 1,
            pin_deletion: None,
            next_pin_effect_serial: 1,
            annotate_entry_serial: 0,
            next_annotate_entry_serial: 1,
            copy_magic: None,
            next_copy_magic_serial: 1,
        }
    }

    pub fn present(&mut self, image: Pixels, layout: CutoutLayout) {
        self.generation = self.generation.wrapping_add(1);
        self.image = Some(image);
        self.composition = None;
        self.layout = Some(layout);
        self.monitor = layout.monitor;
        self.settings = Settings::default();
        self.annotate = AnnotateState::default();
        self.undo_active.store(false, Ordering::Release);
        self.pin_drag = None;
        self.pointer_left_down = false;
        self.pin_visuals.clear();
        self.next_pin_visual_id = 1;
        self.pin_deletion = None;
        self.next_pin_effect_serial = 1;
        self.annotate_entry_serial = 0;
        self.next_annotate_entry_serial = 1;
        self.copy_magic = None;
        self.next_copy_magic_serial = 1;
        self.annotate_base_layout = None;
        self.annotate_open_frame = None;
        self.editing = false;
        self.toolbar_visible = true;
        self.set_feedback(None);
    }

    pub fn clear(&mut self) {
        self.close_note_editor();
        self.image = None;
        self.composition = None;
        self.layout = None;
        self.editing = false;
        self.toolbar_visible = false;
        self.settings = Settings::default();
        self.annotate = AnnotateState::default();
        self.undo_active.store(false, Ordering::Release);
        self.pin_drag = None;
        self.pointer_left_down = false;
        self.pin_visuals.clear();
        self.next_pin_visual_id = 1;
        self.pin_deletion = None;
        self.next_pin_effect_serial = 1;
        self.annotate_entry_serial = 0;
        self.next_annotate_entry_serial = 1;
        self.copy_magic = None;
        self.next_copy_magic_serial = 1;
        self.annotate_base_layout = None;
        self.annotate_open_frame = None;
        self.set_feedback(None);
        self.generation = self.generation.wrapping_add(1);
    }

    pub(crate) fn begin_editing(&mut self) {
        if self.editing || self.image.is_none() {
            return;
        }
        if self.annotate.open {
            self.close_annotate();
        }
        self.rebuild_composition();
        let Some(old_layout) = self.layout else { return };
        let (frame_rect, monitor) = self.current_frame_and_monitor(old_layout);
        let center = center_for(old_layout, frame_rect, monitor);
        let (monitor_width, monitor_height) = monitor.logical_size();
        let editor_layout = EditorLayout::new(monitor_width, monitor_height);
        let Some(layout) = CutoutLayout::editor(monitor, center, editor_layout) else { return };
        self.apply_layout(layout, monitor);
        self.editing = true;
        self.toolbar_visible = true;
        self.set_feedback(None);
    }

    pub(crate) fn finish_editing(&mut self) {
        if !self.editing {
            return;
        }
        let Some(old_layout) = self.layout else { return };
        let (frame_rect, monitor) = self.current_frame_and_monitor(old_layout);
        let center = center_for(old_layout, frame_rect, monitor);
        let Some(image) = self.current_image() else { return };
        let (width, height) = image.size();
        let Some(layout) = CutoutLayout::result(monitor, center, width, height) else { return };
        self.apply_layout(layout, monitor);
        self.editing = false;
        self.toolbar_visible = true;
    }

    pub(crate) fn set_background(&mut self, background: Background) {
        if background == Background::Original {
            self.reset_original();
            return;
        }
        if self.settings == Settings::default() {
            self.settings.padding = 32;
            self.settings.corners = 12;
            self.settings.shadow = 8;
        }
        self.settings.background = background;
        self.settings_changed();
    }

    pub(crate) fn set_aspect(&mut self, aspect: AspectRatio) {
        self.settings.aspect = aspect;
        self.settings_changed();
    }

    pub(crate) fn decrease_padding(&mut self) {
        self.settings.padding = self.settings.padding.saturating_sub(8);
        self.settings_changed();
    }

    pub(crate) fn increase_padding(&mut self) {
        self.settings.padding = (self.settings.padding + 8).min(96);
        self.settings_changed();
    }

    pub(crate) fn decrease_corners(&mut self) {
        self.settings.corners = self.settings.corners.saturating_sub(4);
        self.settings_changed();
    }

    pub(crate) fn increase_corners(&mut self) {
        self.settings.corners = (self.settings.corners + 4).min(48);
        self.settings_changed();
    }

    pub(crate) fn decrease_shadow(&mut self) {
        self.settings.shadow = self.settings.shadow.saturating_sub(8);
        self.settings_changed();
    }

    pub(crate) fn increase_shadow(&mut self) {
        self.settings.shadow = (self.settings.shadow + 8).min(32);
        self.settings_changed();
    }

    pub(crate) fn reset_original(&mut self) {
        self.settings = Settings::default();
        self.set_feedback(None);
        self.rebuild_composition();
    }

    pub(crate) fn copy_current(&mut self) {
        self.close_note_editor();
        if self.annotate.cancel_editing() {
            self.sync_pin_visual_count();
            self.rebuild_composition();
            self.resize_annotation_panel();
        }
        self.trigger_copy_magic();
        let result = self
            .export_image()
            .and_then(|image| image.with_rgba(|width, height, rgba| native::write_clipboard_rgba(width, height, rgba)));
        match result.unwrap_or_else(|| Err("Composition pixels are unavailable".into())) {
            Ok(()) => self.set_feedback(Some(Feedback::Copied)),
            Err(error) => {
                eprintln!("Peel: clipboard copy failed: {error}");
                self.set_feedback(Some(Feedback::CopyFailed));
            }
        }
    }

    pub(crate) fn save_current(&mut self) {
        self.close_note_editor();
        if self.annotate.cancel_editing() {
            self.sync_pin_visual_count();
            self.rebuild_composition();
            self.resize_annotation_panel();
        }
        let result = self.export_image().map(export::save_png).unwrap_or_else(|| Err("Composition pixels are unavailable".into()));
        match result {
            Ok(true) => self.set_feedback(Some(Feedback::Saved)),
            Ok(false) => self.set_feedback(None),
            Err(error) => {
                eprintln!("Peel: PNG save failed: {error}");
                self.set_feedback(Some(Feedback::SaveFailed));
            }
        }
    }

    fn settings_changed(&mut self) {
        self.set_feedback(None);
        self.rebuild_composition();
    }

    fn rebuild_composition(&mut self) {
        if self.settings == Settings::default() && !self.annotate.has_annotations() {
            self.composition = None;
            return;
        }
        let Some(image) = self.image.as_ref() else { return };
        let result = image.with_rgba(|width, height, rgba| {
            composition::compose(
                width,
                height,
                rgba,
                self.settings,
                &self.annotate.overall_note,
                &self.annotate.pins,
            )
        });
        match result {
            Some(Ok(composed)) => {
                self.composition = Some(ComposedImage {
                    preview: Pixels::from_rgba(composed.preview.width, composed.preview.height, composed.preview.rgba),
                    export: composed.export.map(|image| Pixels::from_rgba(image.width, image.height, image.rgba)),
                    source_rect: composed.source_rect,
                });
            }
            Some(Err(error)) => {
                eprintln!("Peel: composition update failed: {error}");
                self.settings = Settings::default();
                self.composition = None;
                self.set_feedback(Some(Feedback::Failed));
            }
            None => {
                eprintln!("Peel: source screenshot pixels are unavailable");
                self.settings = Settings::default();
                self.composition = None;
                self.set_feedback(Some(Feedback::Failed));
            }
        }
    }

    fn current_image(&self) -> Option<&Pixels> {
        self.composition.as_ref().map(|composition| &composition.preview).or(self.image.as_ref())
    }

    fn export_image(&self) -> Option<&Pixels> {
        if let Some(composition) = &self.composition {
            Some(composition.export.as_ref().unwrap_or(&composition.preview))
        } else if self.settings != Settings::default() || self.annotate.has_annotations() {
            None
        } else {
            self.image.as_ref()
        }
    }

    fn fitted_screenshot_rect(&self, layout: CutoutLayout) -> Option<(f32, f32, f32, f32)> {
        let image = self.current_image()?;
        let (display_width, display_height) = image.size();
        let image_inset = if layout.image_size.0 >= IMAGE_INSET * 2.0 + 2.0
            && layout.image_size.1 >= IMAGE_INSET * 2.0 + 2.0
        {
            IMAGE_INSET
        } else {
            0.0
        };
        let inner_width = (layout.image_size.0 - image_inset * 2.0).max(0.1);
        let inner_height = (layout.image_size.1 - image_inset * 2.0).max(0.1);
        let aspect = display_width as f32 / display_height.max(1) as f32;
        let fitted_width = inner_width.min(inner_height * aspect);
        let fitted_height = (fitted_width / aspect).min(inner_height);
        let fitted_left = (inner_width - fitted_width) * 0.5;
        let fitted_top = (inner_height - fitted_height) * 0.5;
        let source_rect = self.composition.as_ref().map_or(
            composition::ImageRect { left: 0.0, top: 0.0, width: display_width as f64, height: display_height as f64 },
            |composition| composition.source_rect,
        );
        Some((
            layout.image_origin.0 + image_inset + fitted_left + source_rect.left as f32 / display_width.max(1) as f32 * fitted_width,
            layout.image_origin.1 + image_inset + fitted_top + source_rect.top as f32 / display_height.max(1) as f32 * fitted_height,
            source_rect.width as f32 / display_width.max(1) as f32 * fitted_width,
            source_rect.height as f32 / display_height.max(1) as f32 * fitted_height,
        ))
    }

    fn new_pin_visual(&mut self, placed: bool) -> PinVisualState {
        let id = self.next_pin_visual_id.max(1);
        self.next_pin_visual_id = id.wrapping_add(1).max(1);
        PinVisualState { id, place_serial: placed.then_some(id), ..PinVisualState::default() }
    }

    fn reset_pin_visuals(&mut self) {
        self.pin_visuals.clear();
        let pin_count = self.annotate.pins.len();
        for _ in 0..pin_count {
            let visual = self.new_pin_visual(false);
            self.pin_visuals.push(visual);
        }
        self.pin_deletion = None;
    }

    fn sync_pin_visual_count(&mut self) {
        self.pin_visuals.truncate(self.annotate.pins.len());
        while self.pin_visuals.len() < self.annotate.pins.len() {
            let visual = self.new_pin_visual(false);
            self.pin_visuals.push(visual);
        }
    }

    fn trigger_copy_magic(&mut self) {
        if !self.pin_animations_enabled() || !self.annotate.has_annotations() {
            self.copy_magic = None;
            return;
        }
        let serial = self.next_copy_magic_serial.max(1);
        self.next_copy_magic_serial = serial.wrapping_add(1).max(1);
        self.copy_magic = Some(CopyMagic {
            serial,
            pin_positions: self.annotate.pins.iter().map(|pin| (pin.x, pin.y)).collect(),
        });
    }

    fn pin_animations_enabled(&self) -> bool {
        self.layout.is_some_and(|layout| layout.magic_enabled)
    }

    fn point_center_in_image(&self, position: (u32, u32), layout: CutoutLayout) -> Option<(f32, f32)> {
        let (source_width, source_height) = self.image.as_ref()?.size();
        let (left, top, width, height) = self.fitted_screenshot_rect(layout)?;
        Some((
            left - layout.image_origin.0
                + (position.0.min(source_width.saturating_sub(1)) as f32 + 0.5)
                    / source_width.max(1) as f32
                    * width,
            top - layout.image_origin.1
                + (position.1.min(source_height.saturating_sub(1)) as f32 + 0.5)
                    / source_height.max(1) as f32
                    * height,
        ))
    }

    fn pin_center_in_image(&self, index: usize, layout: CutoutLayout) -> Option<(f32, f32)> {
        let pin = self.annotate.pins.get(index)?;
        let position = self
            .pin_drag
            .as_ref()
            .filter(|drag| drag.index == index && drag.moved)
            .map_or((pin.x, pin.y), |drag| drag.preview);
        self.point_center_in_image(position, layout)
    }

    fn trigger_pin_note_saved(&mut self, index: usize) {
        self.sync_pin_visual_count();
        if let Some(visual) = self.pin_visuals.get_mut(index) {
            visual.note_save_serial = visual.note_save_serial.wrapping_add(1).max(1);
        }
    }

    fn trigger_pin_moved(&mut self, index: usize) {
        self.sync_pin_visual_count();
        if let Some(visual) = self.pin_visuals.get_mut(index) {
            visual.move_serial = visual.move_serial.wrapping_add(1).max(1);
        }
    }

    fn delete_pin_with_effect(&mut self, index: usize) -> bool {
        self.sync_pin_visual_count();
        let Some(pin) = self.annotate.pins.get(index) else { return false };
        let position = (pin.x, pin.y);
        let Some(visual) = self.pin_visuals.get(index) else { return false };
        let deletion = PinDeletion {
            id: visual.id,
            position,
            number: index + 1,
            serial: self.next_pin_effect_serial,
        };
        if !self.annotate.delete_pin(index) {
            return false;
        }
        self.pin_visuals.remove(index);
        if self.pin_animations_enabled() {
            self.next_pin_effect_serial = self.next_pin_effect_serial.wrapping_add(1).max(1);
            self.pin_deletion = Some(deletion);
            for (new_index, visual) in self.pin_visuals.iter_mut().enumerate().skip(index) {
                visual.previous_number = Some(new_index + 2);
                visual.number_serial = deletion.serial;
            }
        } else {
            self.pin_deletion = None;
        }
        true
    }

    fn current_frame_and_monitor(&self, old_layout: CutoutLayout) -> (RectPx, Monitor) {
        let frame = native::window_rect_under_cursor().unwrap_or(old_layout.frame_rect);
        let cursor = native::cursor_position().ok();
        let monitor = cursor
            .and_then(|point| self.monitors.iter().copied().find(|monitor| monitor.bounds().contains(point)))
            .unwrap_or_else(|| nearest_monitor(&self.monitors, frame, self.monitor));
        (frame, monitor)
    }

    fn apply_layout(&mut self, layout: CutoutLayout, monitor: Monitor) {
        if let Some(handle) = self.overlay_handle() {
            if monitor.handle != self.monitor.handle {
                handle.set_display(DisplayTarget::Native(NativeDisplayId::Windows(monitor.handle)));
            }
            handle.set_placement(Some(layout.placement));
        }
        self.monitor = monitor;
        self.layout = Some(layout);
    }

    fn overlay_handle(&self) -> Option<OverlayHandle<CutoutState>> {
        self.dismiss_handle
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    pub(crate) fn toggle_annotating(&mut self) {
        if self.annotate.open {
            self.close_annotate();
            return;
        }
        if self.editing {
            return;
        }
        let Some(old_layout) = self.layout else { return };
        let (frame_rect, monitor) = self.current_frame_and_monitor(old_layout);
        let base_layout = old_layout.relocate(monitor, frame_rect);
        let layout = base_layout.expand_for_annotation(annotate::reserve_height(&self.annotate, base_layout));
        self.annotate_base_layout = Some(base_layout);
        self.annotate_open_frame = Some(layout.frame_rect);
        self.apply_layout(layout, monitor);
        self.sync_pin_visual_count();
        if self.pin_animations_enabled() {
            let serial = self.next_annotate_entry_serial.max(1);
            self.next_annotate_entry_serial = serial.wrapping_add(1).max(1);
            self.annotate_entry_serial = serial;
            for visual in &mut self.pin_visuals {
                visual.place_serial = None;
                visual.note_save_serial = 0;
                visual.move_serial = 0;
                visual.previous_number = None;
                visual.number_serial = 0;
                visual.entry_serial = serial;
            }
        } else {
            self.annotate_entry_serial = 0;
            for visual in &mut self.pin_visuals {
                visual.entry_serial = 0;
            }
        }
        self.annotate.open = true;
        self.sync_undo_active();
        self.toolbar_visible = true;
    }

    fn close_annotate(&mut self) {
        self.undo_active.store(false, Ordering::Release);
        self.annotate.open = false;
        self.annotate_entry_serial = 0;
        self.close_note_editor();
        if self.annotate.cancel_editing() {
            self.sync_pin_visual_count();
            self.rebuild_composition();
        }
        let (Some(base_layout), Some(open_frame)) = (self.annotate_base_layout.take(), self.annotate_open_frame.take()) else {
            return;
        };
        let current = native::window_rect_under_cursor().unwrap_or_else(|| self.layout.map_or(open_frame, |layout| layout.frame_rect));
        let layout = base_layout.translate_frame(current.left - open_frame.left, current.top - open_frame.top);
        self.apply_layout(layout, layout.monitor);
    }

    pub(crate) fn open_overall_note(&mut self, _tx: &mut Tx) {
        if !self.annotate.open || self.annotate.editing {
            return;
        }
        let Some(layout) = self.layout else { return };
        let Some(overlay) = self.overlay_handle() else { return };
        self.undo_active.store(false, Ordering::Release);
        let frame_rect = native::window_rect_under_cursor().unwrap_or(layout.frame_rect);
        let (scale_x, scale_y) = layout.monitor.scale();
        let (field_x, field_y, field_width, field_height) = annotate::field_rect(layout);
        let mut field = RectPx {
            left: frame_rect.left.saturating_add((field_x * scale_x).round() as i32),
            top: frame_rect.top.saturating_add((field_y * scale_y).round() as i32),
            right: frame_rect.left.saturating_add(((field_x + field_width) * scale_x).ceil() as i32),
            bottom: frame_rect.top.saturating_add(((field_y + field_height) * scale_y).ceil() as i32),
        };
        field.bottom = field.top.saturating_add(points_to_pixels(104.0, scale_y));

        let editor_slot = Arc::clone(&self.note_editor);
        let commit_handle = overlay.clone();
        let on_commit = move |note: String| {
            editor_slot.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take();
            commit_handle.update(move |state, _| {
                state.annotate.committed_overall(note);
                state.rebuild_composition();
                state.resize_annotation_panel();
                state.sync_undo_active();
            });
        };
        let editor_slot = Arc::clone(&self.note_editor);
        let cancel_handle = overlay;
        let on_cancel = move || {
            editor_slot.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take();
            cancel_handle.update(|state, _| {
                if state.annotate.cancel_editing() {
                    state.rebuild_composition();
                    state.resize_annotation_panel();
                }
                state.sync_undo_active();
            });
        };

        match native::open_note_editor(
            field,
            self.annotate.overall_note.clone(),
            scale_x,
            scale_y,
            None,
            on_commit,
            on_cancel,
            None,
        ) {
            Ok(editor) => {
                *self.note_editor.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(editor);
                self.annotate.begin_overall_edit();
                self.sync_undo_active();
            }
            Err(error) => {
                self.sync_undo_active();
                eprintln!("Peel: could not open overall note editor: {error}");
            }
        }
    }

    fn open_pin_note(&mut self, index: usize, is_new: bool, _tx: &mut Tx) {
        if !self.annotate.open || self.annotate.editing || index >= self.annotate.pins.len() {
            return;
        }
        let Some(layout) = self.layout else { return };
        let Some(overlay) = self.overlay_handle() else { return };
        let frame_rect = native::window_rect_under_cursor().unwrap_or(layout.frame_rect);
        let Some(field) = self.pin_editor_rect(layout, frame_rect, index) else { return };
        let (scale_x, scale_y) = layout.monitor.scale();
        let initial_note = self.annotate.pins[index].note.clone();
        self.undo_active.store(false, Ordering::Release);

        let editor_slot = Arc::clone(&self.note_editor);
        let commit_handle = overlay.clone();
        let on_commit = move |note: String| {
            let has_note = !note.trim().is_empty();
            editor_slot.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take();
            commit_handle.update(move |state, _| {
                if !is_new && !has_note {
                    state.delete_pin_with_effect(index);
                } else {
                    state.annotate.committed_pin(index, note, is_new);
                    if has_note {
                        state.trigger_pin_note_saved(index);
                    }
                }
                state.sync_pin_visual_count();
                state.rebuild_composition();
                state.resize_annotation_panel();
                state.sync_undo_active();
            });
        };
        let editor_slot = Arc::clone(&self.note_editor);
        let cancel_handle = overlay.clone();
        let on_cancel = move || {
            editor_slot.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take();
            cancel_handle.update(move |state, _| {
                if state.annotate.cancel_editing() {
                    if is_new {
                        state.sync_pin_visual_count();
                    }
                    state.rebuild_composition();
                    state.resize_annotation_panel();
                }
                state.sync_undo_active();
            });
        };

        let editor_slot = Arc::clone(&self.note_editor);
        let delete_handle = overlay.clone();
        let on_delete: native::NoteDelete = Arc::new(move || {
            editor_slot.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take();
            delete_handle.update(move |state, _| {
                if state.delete_pin_with_effect(index) {
                    state.rebuild_composition();
                    state.resize_annotation_panel();
                }
                state.sync_undo_active();
            });
        });

        match native::open_note_editor(
            field,
            initial_note,
            scale_x,
            scale_y,
            Some(index + 1),
            on_commit,
            on_cancel,
            Some(on_delete),
        ) {
            Ok(editor) => {
                *self.note_editor.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(editor);
                self.annotate.begin_pin_edit(index, is_new);
                self.sync_undo_active();
            }
            Err(error) => {
                eprintln!("Peel: could not open pin note editor: {error}");
                if is_new {
                    self.annotate.discard_added_pin(index);
                    self.sync_pin_visual_count();
                    self.rebuild_composition();
                    self.resize_annotation_panel();
                }
                self.sync_undo_active();
            }
        }
    }

    fn pin_editor_rect(&self, layout: CutoutLayout, frame: RectPx, index: usize) -> Option<RectPx> {
        let pin = self.annotate.pins.get(index)?;
        let (source_width, source_height) = self.image.as_ref()?.size();
        let (screen_x, screen_y, screen_width, screen_height) = self.fitted_screenshot_rect(layout)?;
        let (scale_x, scale_y) = layout.monitor.scale();
        let (point_x, point_y) = (
            screen_x + ((pin.x.min(source_width.saturating_sub(1)) as f32 + 0.5) / source_width.max(1) as f32) * screen_width,
            screen_y + ((pin.y.min(source_height.saturating_sub(1)) as f32 + 0.5) / source_height.max(1) as f32) * screen_height,
        );
        let anchor_x = frame.left.saturating_add((point_x * scale_x).round() as i32);
        let anchor_y = frame.top.saturating_add((point_y * scale_y).round() as i32);
        let width = points_to_pixels(300.0, scale_x).min(layout.monitor.width);
        let height = points_to_pixels(104.0, scale_y).min(layout.monitor.height);
        let gap = points_to_pixels(10.0, scale_x);
        let preferred_left = if anchor_x.saturating_add(gap).saturating_add(width) <= layout.monitor.bounds().right {
            anchor_x.saturating_add(gap)
        } else {
            anchor_x.saturating_sub(gap).saturating_sub(width)
        };
        let preferred_top = anchor_y.saturating_sub(height / 2);
        Some(clamped_frame(layout.monitor, preferred_left, preferred_top, width, height))
    }

    pub(crate) fn add_pin_at_cursor(&mut self, tx: &mut Tx) {
        if !self.annotate.open || self.annotate.editing {
            return;
        }
        let Some(layout) = self.layout else { return };
        let Some(source) = self.image.as_ref() else { return };
        let (source_width, source_height) = source.size();
        let (scale_x, scale_y) = layout.monitor.scale();
        let frame = native::window_rect_under_cursor().unwrap_or(layout.frame_rect);
        let Ok(cursor) = native::cursor_position() else { return };
        let Some((left, top, width, height)) = self.fitted_screenshot_rect(layout) else { return };
        let local_x = (cursor.x - frame.left) as f32 / scale_x;
        let local_y = (cursor.y - frame.top) as f32 / scale_y;
        if local_x < left || local_y < top || local_x >= left + width || local_y >= top + height {
            return;
        }
        let source_x = (((local_x - left) / width) * source_width as f32).floor().clamp(0.0, source_width.saturating_sub(1) as f32) as u32;
        let source_y = (((local_y - top) / height) * source_height as f32).floor().clamp(0.0, source_height.saturating_sub(1) as f32) as u32;
        let index = self.annotate.add_pin(annotate::Pin { x: source_x, y: source_y, note: String::new() });
        let visual = self.new_pin_visual(true);
        self.pin_visuals.push(visual);
        self.rebuild_composition();
        self.resize_annotation_panel();
        self.open_pin_note(index, true, tx);
    }

    pub(crate) fn handle_annotation_pointer(&mut self, cursor: Point, left_down: bool, tx: &mut Tx) -> bool {
        let pressed = left_down && !self.pointer_left_down;
        let released = !left_down && self.pointer_left_down;
        self.pointer_left_down = left_down;

        if let Some(mut drag) = self.pin_drag.take() {
            let cursor_dx = i64::from(cursor.x) - i64::from(drag.last_cursor.x);
            let cursor_dy = i64::from(cursor.y) - i64::from(drag.last_cursor.y);
            if cursor_dx != 0 || cursor_dy != 0 {
                let length = ((cursor_dx * cursor_dx + cursor_dy * cursor_dy) as f64).sqrt() as f32;
                if length > 0.0 {
                    drag.heading = (cursor_dx as f32 / length, cursor_dy as f32 / length);
                }
            }
            drag.last_cursor = cursor;
            let dx = i64::from(cursor.x) - i64::from(drag.origin.x);
            let dy = i64::from(cursor.y) - i64::from(drag.origin.y);
            let crossed_drag_threshold = !drag.moved && dx * dx + dy * dy >= 16;
            if crossed_drag_threshold {
                drag.moved = true;
            }
            let mut preview_changed = crossed_drag_threshold;
            if drag.moved {
                if let Some(layout) = self.layout {
                    if let Some(position) = self.source_position_at_cursor(layout, drag.frame, cursor) {
                        preview_changed |= drag.preview != position;
                        drag.preview = position;
                    }
                }
            }
            if left_down {
                self.pin_drag = Some(drag);
                return preview_changed;
            }

            if released {
                if drag.moved {
                    if self.annotate.move_pin(drag.index, drag.preview.0, drag.preview.1) {
                        self.trigger_pin_moved(drag.index);
                        self.rebuild_composition();
                        return true;
                    }
                } else {
                    self.open_pin_note(drag.index, false, tx);
                }
                return false;
            }

            self.pin_drag = Some(drag);
            return false;
        }

        if pressed && self.annotate.open && !self.annotate.editing {
            if let Some((index, frame)) = self.pin_at_screen_position(cursor) {
                let pin = &self.annotate.pins[index];
                self.pin_drag = Some(PinDrag {
                    index,
                    origin: cursor,
                    last_cursor: cursor,
                    preview: (pin.x, pin.y),
                    frame,
                    moved: false,
                    heading: (1.0, 0.0),
                });
                return false;
            }
        }
        false
    }

    pub(crate) fn undo_annotations(&mut self) {
        if self.annotate.undo() {
            self.pin_drag = None;
            self.reset_pin_visuals();
            self.rebuild_composition();
            self.resize_annotation_panel();
        }
    }

    fn pin_at_screen_position(&self, cursor: Point) -> Option<(usize, RectPx)> {
        let layout = self.layout?;
        let (source_width, source_height) = self.image.as_ref()?.size();
        let (left, top, width, height) = self.fitted_screenshot_rect(layout)?;
        let frame = native::window_rect_under_cursor().unwrap_or(layout.frame_rect);
        let (scale_x, scale_y) = layout.monitor.scale();
        let radius_x = (magic::PIN_BADGE_SIZE * 0.5 + 4.0) * scale_x;
        let radius_y = (magic::PIN_BADGE_SIZE * 0.5 + 4.0) * scale_y;

        self.annotate.pins.iter().enumerate().find_map(|(index, pin)| {
            let center_x = frame.left as f32
                + (left + (pin.x.min(source_width.saturating_sub(1)) as f32 + 0.5)
                    / source_width.max(1) as f32
                    * width)
                    * scale_x;
            let center_y = frame.top as f32
                + (top + (pin.y.min(source_height.saturating_sub(1)) as f32 + 0.5)
                    / source_height.max(1) as f32
                    * height)
                    * scale_y;
            let dx = (cursor.x as f32 - center_x) / radius_x.max(1.0);
            let dy = (cursor.y as f32 - center_y) / radius_y.max(1.0);
            (dx * dx + dy * dy <= 1.0).then_some((index, frame))
        })
    }

    fn source_position_at_cursor(&self, layout: CutoutLayout, frame: RectPx, cursor: Point) -> Option<(u32, u32)> {
        let (source_width, source_height) = self.image.as_ref()?.size();
        let (left, top, width, height) = self.fitted_screenshot_rect(layout)?;
        let (scale_x, scale_y) = layout.monitor.scale();
        let local_x = (cursor.x - frame.left) as f32 / scale_x;
        let local_y = (cursor.y - frame.top) as f32 / scale_y;
        let x = ((local_x - left) / width).clamp(0.0, 1.0) * source_width as f32;
        let y = ((local_y - top) / height).clamp(0.0, 1.0) * source_height as f32;
        Some((
            x.floor().min(source_width.saturating_sub(1) as f32) as u32,
            y.floor().min(source_height.saturating_sub(1) as f32) as u32,
        ))
    }

    fn resize_annotation_panel(&mut self) {
        if !self.annotate.open {
            return;
        }
        let (Some(layout), Some(base_layout), Some(open_frame)) =
            (self.layout, self.annotate_base_layout, self.annotate_open_frame)
        else {
            return;
        };
        let current = native::window_rect_under_cursor().unwrap_or(layout.frame_rect);
        let shifted_base = base_layout.translate_frame(current.left - open_frame.left, current.top - open_frame.top);
        let expanded = shifted_base.expand_for_annotation(annotate::reserve_height(&self.annotate, shifted_base));
        self.annotate_base_layout = Some(shifted_base);
        self.annotate_open_frame = Some(expanded.frame_rect);
        self.apply_layout(expanded, expanded.monitor);
    }

    fn close_note_editor(&mut self) {
        self.annotate.editing = false;
        let editor = self.note_editor.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take();
        if let Some(editor) = editor {
            native::close_note_editor(editor);
        }
        self.sync_undo_active();
    }

    fn sync_undo_active(&self) {
        self.undo_active.store(self.annotate.open && !self.annotate.editing, Ordering::Release);
    }

    fn set_feedback(&mut self, feedback: Option<Feedback>) {
        self.feedback = feedback;
        self.feedback_generation = self.feedback_generation.wrapping_add(1);
    }

    pub(crate) fn dismiss(&mut self) {
        self.close_note_editor();
        self.clear();
        self.pointer_active.store(false, Ordering::Release);
        let handle = self
            .dismiss_handle
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        if let Some(handle) = handle {
            let visible = Arc::clone(&self.visible);
            let pointer_active = Arc::clone(&self.pointer_active);
            handle.after_hidden(move |_, _| {
                visible.store(false, Ordering::Release);
                pointer_active.store(false, Ordering::Release);
            });
            handle.set_input(OverlayInput::None);
            handle.hide();
        }
    }
}

pub fn view(state: &CutoutState, _cx: &mut Cx<CutoutState>) -> El {
    let (Some(image), Some(layout)) = (state.current_image(), state.layout) else {
        return el();
    };
    if let Some(editor_layout) = layout.editor {
        let size = image.size();
        return editor::view(state, editor_layout, image, size);
    }

    let image_inset = if layout.image_size.0 >= IMAGE_INSET * 2.0 + 2.0
        && layout.image_size.1 >= IMAGE_INSET * 2.0 + 2.0
    {
        IMAGE_INSET
    } else {
        0.0
    };
    let inner_width = (layout.image_size.0 - image_inset * 2.0).max(0.1);
    let inner_height = (layout.image_size.1 - image_inset * 2.0).max(0.1);
    let mut image_element = el()
        .key(format!("peel-cutout-{}", state.generation))
        .absolute(layout.image_origin.0, layout.image_origin.1)
        .size(layout.image_size.0, layout.image_size.1)
        .radius(FRAME_RADIUS)
        .cursor(if state.annotate.open { Cursor::Crosshair } else { Cursor::Grab });
    if state.annotate.open {
        image_element = image_element.hit();
        if let Some((left, top, width, height)) = state.fitted_screenshot_rect(layout) {
            let relative = (
                left - layout.image_origin.0,
                top - layout.image_origin.1,
                width,
                height,
            );
            image_element = add_drag_regions(image_element, relative, layout.image_size);
        }
    } else {
        image_element = image_element.hit().window_drag();
    }
    // Rune stores a single animation track per element. Carry the shadow
    // inside the moving frame so it can deepen independently of the lift.
    let mut frame = el()
        .key("peel-result-frame")
        .absolute(0.0, 0.0)
        .size(layout.image_size.0, layout.image_size.1)
        .radius(FRAME_RADIUS)
        .border(image_inset, Color { r: 0.62, g: 0.53, b: 0.94, a: 1.0 })
        .box_shadow(SHADOW);
    if layout.magic_enabled {
        image_element = image_element.sequence(Sequence::new(&*LIFT).delay(0.15).release());
        frame = frame.shadow_sequence(ShadowSequence::new(LIFT_SHADOW).delay(0.15).release());
    }
    image_element = image_element
        .child(frame)
        .child(
            el()
                .key("peel-result-pixels")
                .absolute(image_inset, image_inset)
                .size(inner_width, inner_height)
                .radius((FRAME_RADIUS - image_inset).max(0.0))
                .clip_rounded((FRAME_RADIUS - image_inset).max(0.0))
                .pixels_fit(image, SurfaceFit::Fit),
        )
        .child(
            el()
                .key("peel-result-highlight")
                .absolute(0.8, 0.8)
                .size((layout.image_size.0 - 1.6).max(0.1), (layout.image_size.1 - 1.6).max(0.1))
                .radius((FRAME_RADIUS - 0.8).max(0.0))
                .border(0.7, Color { r: 0.95, g: 0.91, b: 1.0, a: 0.72 })
                .clip_rounded((FRAME_RADIUS - 0.8).max(0.0)),
        );
    if state.annotate.open {
        if let Some((left, top, width, height)) = state.fitted_screenshot_rect(layout) {
            let relative_left = left - layout.image_origin.0;
            let relative_top = top - layout.image_origin.1;
            let relative_screenshot = (relative_left, relative_top, width, height);
            image_element = image_element.child(
                el()
                    .key("peel-annotate-screenshot-hit")
                    .absolute(relative_left, relative_top)
                    .size(width, height)
                    .hit()
                    .cursor(Cursor::Crosshair)
                    .on_press(|state: &mut CutoutState, tx: &mut Tx| state.add_pin_at_cursor(tx)),
            );
            if layout.magic_enabled && state.annotate_entry_serial > 0 {
                image_element = image_element.child(magic::annotate_entry_view(
                    state.annotate_entry_serial,
                    layout.image_size,
                    relative_screenshot,
                ));
                let corner_radius = state.image.as_ref().map_or(0.0, |source| {
                    let (source_width, _) = source.size();
                    (state.settings.corners as f32 * width / source_width.max(1) as f32)
                        .min(width.min(height) * 0.5)
                });
                image_element = image_element.child(magic::annotate_border_idle_view(
                    state.annotate_entry_serial,
                    layout.image_size,
                    relative_screenshot,
                    corner_radius,
                ));
            }
            for index in 0..state.annotate.pins.len() {
                if let (Some(center), Some(visual)) = (state.pin_center_in_image(index, layout), state.pin_visuals.get(index)) {
                    let drag = state.pin_drag.as_ref().filter(|drag| drag.index == index && drag.moved);
                    image_element = image_element.child(magic::pin_view(
                        index + 1,
                        visual.id,
                        center,
                        visual.place_serial,
                        visual.note_save_serial,
                        visual.move_serial,
                        visual.previous_number,
                        visual.number_serial,
                        visual.entry_serial,
                        index as f64 * 0.06,
                        drag.is_some(),
                        drag.map(|drag| drag.heading),
                        layout.magic_enabled,
                    ));
                }
            }
            if let Some(deletion) = state.pin_deletion {
                if let Some(center) = state.point_center_in_image(deletion.position, layout) {
                    image_element = image_element.child(magic::pin_deletion_view(
                        deletion.number,
                        deletion.id,
                        center,
                        deletion.serial,
                    ));
                }
            }
        }
    }
    if layout.magic_enabled {
        if let Some(copy_magic) = &state.copy_magic {
            if let Some((left, top, width, height)) = state.fitted_screenshot_rect(layout) {
                let relative_screenshot = (
                    left - layout.image_origin.0,
                    top - layout.image_origin.1,
                    width,
                    height,
                );
                image_element = image_element.child(magic::copy_sweep_view(
                    copy_magic.serial,
                    layout.image_size,
                    relative_screenshot,
                ));
                for (index, position) in copy_magic.pin_positions.iter().copied().enumerate() {
                    if let Some(center) = state.point_center_in_image(position, layout) {
                        image_element = image_element.child(magic::copy_pin_flash(copy_magic.serial, index + 1, center));
                    }
                }
            }
        }
    }

    let close = close_button(layout.close_origin, layout.close_size);
    let mut root = el()
        .size(layout.frame_size.0, layout.frame_size.1)
        .on_hover_change(|state: &mut CutoutState, inside, _| {
            if inside {
                state.toolbar_visible = true;
            } else if !state.editing && !state.annotate.open {
                state.toolbar_visible = false;
                state.set_feedback(None);
            }
        })
        .child(image_element);
    if layout.magic_enabled {
        root = root.child(magic::view(
            state.generation,
            layout.frame_size,
            layout.image_origin,
            layout.image_size,
            layout.magic_corner,
        ));
    }
    root = root.child(close);
    if state.toolbar_visible {
        root = root.child(toolbar::view(state, layout.toolbar_origin, layout.toolbar_scale));
    }
    if state.annotate.open {
        root = root.child(annotate::view(state, layout));
    }
    if layout.magic_enabled {
        if let Some(copy_magic) = &state.copy_magic {
            let button_center = (
                layout.toolbar_origin.0 + 72.0 * layout.toolbar_scale,
                layout.toolbar_origin.1 + 24.0 * layout.toolbar_scale,
            );
            root = root.child(magic::copy_button_burst(copy_magic.serial, button_center, layout.toolbar_scale));
        }
    }
    root
}

fn add_drag_regions(
    mut root: El,
    screenshot: (f32, f32, f32, f32),
    image_size: (f32, f32),
) -> El {
    let (left, top, width, height) = screenshot;
    root = add_drag_region(root, "peel-annotate-drag-top", 0.0, 0.0, image_size.0, top);
    root = add_drag_region(
        root,
        "peel-annotate-drag-bottom",
        0.0,
        top + height,
        image_size.0,
        image_size.1 - top - height,
    );
    root = add_drag_region(root, "peel-annotate-drag-left", 0.0, top, left, height);
    add_drag_region(
        root,
        "peel-annotate-drag-right",
        left + width,
        top,
        image_size.0 - left - width,
        height,
    )
}

fn add_drag_region(root: El, key: &'static str, x: f32, y: f32, width: f32, height: f32) -> El {
    if width <= 0.5 || height <= 0.5 {
        return root;
    }
    root.child(
        el()
            .key(key)
            .absolute(x, y)
            .size(width, height)
            .hit()
            .window_drag()
            .cursor(Cursor::Grab),
    )
}

fn close_button(origin: (f32, f32), size: (f32, f32)) -> El {
    el()
        .key("peel-result-close")
        .absolute(origin.0, origin.1)
        .size(size.0, size.1)
        .radius(size.0.min(size.1) / 2.0)
        .fill(Color { r: 0.12, g: 0.11, b: 0.16, a: 0.96 })
        .border(1.0, Color { r: 0.76, g: 0.73, b: 0.86, a: 0.9 })
        .hit()
        .role("button")
        .label("Close cutout")
        .help("Dismiss the cutout")
        .focusable(true)
        .press_on_return()
        .cursor(Cursor::Pointer)
        .on_press(|state: &mut CutoutState| state.dismiss())
        .child(crate::icons::view(crate::icons::Icon::Close, Color::WHITE, size.0 * 0.6)
            .absolute(size.0 * 0.2, size.1 * 0.2))
}

fn center_for(layout: CutoutLayout, frame: RectPx, monitor: Monitor) -> Point {
    let (scale_x, scale_y) = monitor.scale();
    Point {
        x: (frame.left as f32 + layout.image_center.0 * scale_x).round() as i32,
        y: (frame.top as f32 + layout.image_center.1 * scale_y).round() as i32,
    }
}

fn nearest_monitor(monitors: &[Monitor], frame: RectPx, fallback: Monitor) -> Monitor {
    let center = Point { x: frame.left + frame.width() / 2, y: frame.top + frame.height() / 2 };
    monitors
        .iter()
        .copied()
        .min_by_key(|monitor| {
            let bounds = monitor.bounds();
            let dx = if center.x < bounds.left { bounds.left - center.x } else if center.x >= bounds.right { center.x - bounds.right + 1 } else { 0 };
            let dy = if center.y < bounds.top { bounds.top - center.y } else if center.y >= bounds.bottom { center.y - bounds.bottom + 1 } else { 0 };
            (dx as i64 * dx as i64 + dy as i64 * dy as i64) as u64
        })
        .unwrap_or(fallback)
}

fn placement_for(monitor: Monitor, frame: RectPx) -> rune::OverlayPlacement {
    let (scale_x, scale_y) = monitor.scale();
    rune::OverlayPlacement::Rect {
        x: (frame.left - monitor.left) as f32 / scale_x,
        y: (frame.top - monitor.top) as f32 / scale_y,
        width: frame.width() as f32 / scale_x,
        height: frame.height() as f32 / scale_y,
    }
}

fn clamped_frame(monitor: Monitor, left: i32, top: i32, width: i32, height: i32) -> RectPx {
    let bounds = monitor.bounds();
    let width = width.clamp(1, monitor.width.max(1));
    let height = height.clamp(1, monitor.height.max(1));
    let left = left.clamp(bounds.left, bounds.right.saturating_sub(width));
    let top = top.clamp(bounds.top, bounds.bottom.saturating_sub(height));
    RectPx { left, top, right: left.saturating_add(width), bottom: top.saturating_add(height) }
}

fn points_to_pixels(points: f32, scale: f32) -> i32 {
    (points * scale).ceil().max(1.0) as i32
}

fn close_rect(bounds: RectPx, selection: RectPx, width: i32, height: i32, gap: i32) -> RectPx {
    let candidates = [
        rect(selection.right.saturating_sub(width), selection.top.saturating_sub(height).saturating_sub(gap), width, height),
        rect(selection.right.saturating_add(gap), selection.top, width, height),
        rect(selection.right.saturating_sub(width), selection.bottom.saturating_add(gap), width, height),
        rect(selection.left.saturating_sub(width).saturating_sub(gap), selection.top, width, height),
        rect(selection.left, selection.top.saturating_sub(height).saturating_sub(gap), width, height),
        rect(selection.left, selection.bottom.saturating_add(gap), width, height),
    ];
    candidates
        .into_iter()
        .find(|candidate| within(bounds, *candidate))
        .unwrap_or_else(|| {
            let left = selection.right.saturating_sub(width).clamp(bounds.left, bounds.right - width);
            let top = selection.top.clamp(bounds.top, bounds.bottom - height);
            rect(left, top, width, height)
        })
}

fn toolbar_rect(
    bounds: RectPx,
    selection: RectPx,
    close: RectPx,
    width: i32,
    height: i32,
    gap_x: i32,
    gap_y: i32,
) -> RectPx {
    let candidates = [
        rect(selection.left, selection.top.saturating_sub(height).saturating_sub(gap_y), width, height),
        rect(selection.right.saturating_sub(width), selection.top.saturating_sub(height).saturating_sub(gap_y), width, height),
        rect(selection.left, selection.bottom.saturating_add(gap_y), width, height),
        rect(selection.right.saturating_sub(width), selection.bottom.saturating_add(gap_y), width, height),
        rect(selection.right.saturating_add(gap_x), selection.top, width, height),
        rect(selection.left.saturating_sub(width).saturating_sub(gap_x), selection.top, width, height),
        rect(selection.right.saturating_add(gap_x), selection.bottom.saturating_sub(height), width, height),
        rect(selection.left.saturating_sub(width).saturating_sub(gap_x), selection.bottom.saturating_sub(height), width, height),
    ];
    candidates
        .iter()
        .copied()
        .find(|candidate| within(bounds, *candidate) && !overlaps(selection, *candidate) && !overlaps(close, *candidate))
        .or_else(|| candidates.iter().copied().find(|candidate| within(bounds, *candidate) && !overlaps(close, *candidate)))
        .unwrap_or_else(|| {
            let left = selection.left.clamp(bounds.left, bounds.right - width);
            let top = selection.top.clamp(bounds.top, bounds.bottom - height);
            rect(left, top, width, height)
        })
}

fn within(bounds: RectPx, rect: RectPx) -> bool {
    rect.left >= bounds.left && rect.top >= bounds.top && rect.right <= bounds.right && rect.bottom <= bounds.bottom
}

fn overlaps(a: RectPx, b: RectPx) -> bool {
    a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom
}

fn rect(left: i32, top: i32, width: i32, height: i32) -> RectPx {
    RectPx { left, top, right: left.saturating_add(width), bottom: top.saturating_add(height) }
}

trait EditorRect {
    fn into_origin(self) -> (f32, f32);
}

impl EditorRect for (f32, f32, f32, f32) {
    fn into_origin(self) -> (f32, f32) { (self.0, self.1) }
}
