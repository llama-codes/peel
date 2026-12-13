use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex};

use rune::{
    Beat, Color, Cursor, Cx, DisplayTarget, Easing, El, NativeDisplayId, OverlayHandle,
    OverlayInput, Pixels, Shadow, ShadowBeat, ShadowSequence, Sequence, Spring, SurfaceFit, el,
};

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
}

pub struct CutoutState {
    image: Option<Pixels>,
    composition: Option<Pixels>,
    layout: Option<CutoutLayout>,
    generation: u64,
    pub(crate) editing: bool,
    toolbar_visible: bool,
    pub(crate) feedback: Option<Feedback>,
    pub(crate) feedback_generation: u64,
    pub(crate) settings: Settings,
    monitor: Monitor,
    monitors: Vec<Monitor>,
    dismiss_handle: Arc<Mutex<Option<OverlayHandle<CutoutState>>>>,
    visible: Arc<AtomicBool>,
}

impl CutoutState {
    pub fn new(
        dismiss_handle: Arc<Mutex<Option<OverlayHandle<CutoutState>>>>,
        visible: Arc<AtomicBool>,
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
            monitor,
            monitors,
            dismiss_handle,
            visible,
        }
    }

    pub fn present(&mut self, image: Pixels, layout: CutoutLayout) {
        self.generation = self.generation.wrapping_add(1);
        self.image = Some(image);
        self.composition = None;
        self.layout = Some(layout);
        self.monitor = layout.monitor;
        self.settings = Settings::default();
        self.editing = false;
        self.toolbar_visible = true;
        self.set_feedback(None);
    }

    pub fn clear(&mut self) {
        self.image = None;
        self.composition = None;
        self.layout = None;
        self.editing = false;
        self.toolbar_visible = false;
        self.settings = Settings::default();
        self.set_feedback(None);
        self.generation = self.generation.wrapping_add(1);
    }

    pub(crate) fn begin_editing(&mut self) {
        if self.editing || self.image.is_none() {
            return;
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
        self.composition = None;
        self.set_feedback(None);
    }

    pub(crate) fn copy_current(&mut self) {
        let result = self
            .current_image()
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
        let result = self.current_image().map(export::save_png).unwrap_or_else(|| Err("Composition pixels are unavailable".into()));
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
        if self.settings == Settings::default() {
            self.composition = None;
            return;
        }
        let Some(image) = self.image.as_ref() else { return };
        let result = image.with_rgba(|width, height, rgba| composition::compose(width, height, rgba, self.settings));
        match result {
            Some(Ok(composed)) => {
                self.composition = Some(Pixels::from_rgba(composed.width, composed.height, composed.rgba));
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
        self.composition.as_ref().or(self.image.as_ref())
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

    fn set_feedback(&mut self, feedback: Option<Feedback>) {
        self.feedback = feedback;
        self.feedback_generation = self.feedback_generation.wrapping_add(1);
    }

    pub(crate) fn dismiss(&mut self) {
        self.clear();
        let handle = self
            .dismiss_handle
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        if let Some(handle) = handle {
            let visible = Arc::clone(&self.visible);
            handle.after_hidden(move |_, _| visible.store(false, Ordering::Release));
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
        .hit()
        .window_drag()
        .cursor(Cursor::Grab);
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

    let close = close_button(layout.close_origin, layout.close_size);
    let mut root = el()
        .size(layout.frame_size.0, layout.frame_size.1)
        .on_hover_change(|state: &mut CutoutState, inside, _| {
            if inside {
                state.toolbar_visible = true;
            } else if !state.editing {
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
        root.child(toolbar::view(state, layout.toolbar_origin, layout.toolbar_scale))
    } else {
        root
    }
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
