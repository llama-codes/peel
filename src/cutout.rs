use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex};

use rune::{
    Beat, Color, Cursor, Cx, Easing, El, OverlayHandle, OverlayInput, Pixels, Shadow,
    ShadowBeat, ShadowSequence, Sequence, Spring, el,
};

use crate::native::{Monitor, RectPx};

// Sample one upward impulse once. Rune interpolates these poses on its render clock.
static LIFT: LazyLock<[Beat; 49]> = LazyLock::new(|| {
    let spring = Spring::new(0.32, 0.25);
    std::array::from_fn(|i| {
        let t = i as f64 / 120.0;
        let (lift, _) = spring.sample(0.0, 1.6, 0.0, t as f32);
        Beat::new(t)
            .scale(1.0 + lift)
            .translate(0.0, -64.0 * lift)
            .easing(Easing::LINEAR)
    })
});

const LIFT_SHADOW: &[ShadowBeat] = &[
    ShadowBeat::new(0.0).offset(0.0, 4.0).blur(10.0).alpha(0.22),
    ShadowBeat::new(0.06)
        .offset(0.0, 12.0)
        .blur(24.0)
        .alpha(0.48)
        .easing(Easing::EASE_OUT),
    ShadowBeat::new(0.3)
        .offset(0.0, 8.0)
        .blur(18.0)
        .alpha(0.34)
        .easing(Easing::EASE_OUT),
];

const SHADOW: Shadow = Shadow {
    x: 0.0,
    y: 8.0,
    blur: 18.0,
    spread: 0.0,
    color: Color::BLACK,
    inset: false,
};

const SHADOW_PADDING: f32 = 36.0;
const CLOSE_SIZE: f32 = 24.0;
const CLOSE_GAP: f32 = 5.0;

#[derive(Clone, Copy)]
pub struct CutoutLayout {
    pub placement: rune::OverlayPlacement,
    pub frame_size: (f32, f32),
    pub image_origin: (f32, f32),
    pub image_size: (f32, f32),
    pub close_origin: (f32, f32),
    pub close_size: (f32, f32),
}

impl CutoutLayout {
    pub fn new(monitor: Monitor, selection: RectPx) -> Option<Self> {
        let selection = selection.intersect(monitor.bounds())?;
        let (scale_x, scale_y) = monitor.scale();
        let bounds = monitor.bounds();
        let close_width_px = points_to_pixels(CLOSE_SIZE, scale_x).min(monitor.width);
        let close_height_px = points_to_pixels(CLOSE_SIZE, scale_y).min(monitor.height);
        // Leave room for the spring's scale overshoot on each edge.
        let shadow_x_px = points_to_pixels(SHADOW_PADDING, scale_x) + selection.width() / 50;
        let shadow_y_px = points_to_pixels(SHADOW_PADDING, scale_y) + selection.height() / 50;
        let close_gap_px = points_to_pixels(CLOSE_GAP, scale_y);
        let close = close_rect(
            bounds,
            selection,
            close_width_px,
            close_height_px,
            close_gap_px,
        );
        let frame_left = selection
            .left
            .saturating_sub(shadow_x_px)
            .min(close.left)
            .max(bounds.left);
        let frame_right = selection
            .right
            .saturating_add(shadow_x_px)
            .max(close.right)
            .min(bounds.right);
        let frame_top = selection
            .top
            .saturating_sub(shadow_y_px)
            .min(close.top)
            .max(bounds.top);
        let frame_bottom = selection
            .bottom
            .saturating_add(shadow_y_px)
            .max(close.bottom)
            .min(bounds.bottom);

        let frame_width = frame_right - frame_left;
        let frame_height = frame_bottom - frame_top;
        if frame_width <= 0 || frame_height <= 0 {
            return None;
        }

        let image_x = selection.left - frame_left;
        let image_y = selection.top - frame_top;
        let image_width = selection.width();
        let image_height = selection.height();

        Some(Self {
            placement: rune::OverlayPlacement::Rect {
                x: (frame_left - monitor.left) as f32 / scale_x,
                y: (frame_top - monitor.top) as f32 / scale_y,
                width: frame_width as f32 / scale_x,
                height: frame_height as f32 / scale_y,
            },
            frame_size: (frame_width as f32 / scale_x, frame_height as f32 / scale_y),
            image_origin: (image_x as f32 / scale_x, image_y as f32 / scale_y),
            image_size: (image_width as f32 / scale_x, image_height as f32 / scale_y),
            close_origin: (
                (close.left - frame_left) as f32 / scale_x,
                (close.top - frame_top) as f32 / scale_y,
            ),
            close_size: (close_width_px as f32 / scale_x, close_height_px as f32 / scale_y),
        })
    }
}

pub struct CutoutState {
    image: Option<Pixels>,
    layout: Option<CutoutLayout>,
    generation: u64,
    dismiss_handle: Arc<Mutex<Option<OverlayHandle<CutoutState>>>>,
    visible: Arc<AtomicBool>,
}

impl CutoutState {
    pub fn new(
        dismiss_handle: Arc<Mutex<Option<OverlayHandle<CutoutState>>>>,
        visible: Arc<AtomicBool>,
    ) -> Self {
        Self {
            image: None,
            layout: None,
            generation: 0,
            dismiss_handle,
            visible,
        }
    }

    pub fn present(&mut self, image: Pixels, layout: CutoutLayout) {
        self.generation = self.generation.wrapping_add(1);
        self.image = Some(image);
        self.layout = Some(layout);
    }

    pub fn clear(&mut self) {
        self.image = None;
        self.layout = None;
        self.generation = self.generation.wrapping_add(1);
    }

    fn dismiss(&mut self) {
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
    let (Some(image), Some(layout)) = (&state.image, state.layout) else {
        return el();
    };

    // Rune has one sequence slot per element. Transform the shadow and image together.
    let image_element = el()
        .key(format!("peel-cutout-{}", state.generation))
        .absolute(layout.image_origin.0, layout.image_origin.1)
        .size(layout.image_size.0, layout.image_size.1)
        .hit()
        .window_drag()
        .cursor(Cursor::Grab)
        .sequence(Sequence::new(&*LIFT).release())
        .child(
            el()
                .size(layout.image_size.0, layout.image_size.1)
                .pixels(image)
                .box_shadow(SHADOW)
                .shadow_sequence(ShadowSequence::new(LIFT_SHADOW)),
        );

    let close_size = layout.close_size;
    let close = el()
        .absolute(layout.close_origin.0, layout.close_origin.1)
        .size(close_size.0, close_size.1)
        .radius(close_size.0.min(close_size.1) / 2.0)
        .fill(Color { r: 0.12, g: 0.11, b: 0.16, a: 0.96 })
        .border(1.0, Color { r: 0.76, g: 0.73, b: 0.86, a: 0.9 })
        .hit()
        .cursor(Cursor::Pointer)
        .on_press(|state: &mut CutoutState| state.dismiss())
        .child(
            el()
                .absolute(close_size.0 * 0.29, close_size.1 * 0.46)
                .size(close_size.0 * 0.42, 1.6)
                .radius(1.0)
                .fill(Color::WHITE)
                .rotate(std::f32::consts::FRAC_PI_4),
        )
        .child(
            el()
                .absolute(close_size.0 * 0.29, close_size.1 * 0.46)
                .size(close_size.0 * 0.42, 1.6)
                .radius(1.0)
                .fill(Color::WHITE)
                .rotate(-std::f32::consts::FRAC_PI_4),
        );

    el()
        .size(layout.frame_size.0, layout.frame_size.1)
        .child(image_element)
        .child(close)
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
        .find(|candidate| {
            candidate.left >= bounds.left
                && candidate.top >= bounds.top
                && candidate.right <= bounds.right
                && candidate.bottom <= bounds.bottom
        })
        .unwrap_or_else(|| {
            let left = selection.right.saturating_sub(width).clamp(bounds.left, bounds.right - width);
            let top = selection.top.clamp(bounds.top, bounds.bottom - height);
            rect(left, top, width, height)
        })
}

fn rect(left: i32, top: i32, width: i32, height: i32) -> RectPx {
    RectPx {
        left,
        top,
        right: left.saturating_add(width),
        bottom: top.saturating_add(height),
    }
}
