use rune::{Color, Cursor, Cx, El, Pixels, el, text};

use crate::native::{Monitor, Point, RectPx};
use crate::magic;

#[derive(Clone)]
pub struct SelectorState {
    pub monitor: Monitor,
    pub screenshot: Option<Pixels>,
    pub selection: Option<RectPx>,
    pub cursor: Point,
    pub drag_start: Option<Point>,
    pub charge_enabled: bool,
    pub charge_elapsed: f32,
}

pub fn view(state: &SelectorState, _cx: &mut Cx<SelectorState>) -> El {
    // Prewarm a transparent surface. Only dim a complete frozen frame.
    let Some(screenshot) = &state.screenshot else { return el() };
    let monitor = state.monitor;
    let (scale_x, scale_y) = monitor.scale();
    let (width, height) = monitor.logical_size();
    let mut root = el()
        .size(width, height)
        .hit()
        .cursor(Cursor::Crosshair)
        .child(
            el()
                .absolute(0.0, 0.0)
                .size(width, height)
                .pixels(screenshot),
        );

    let Some(selection) = state.selection.and_then(|rect| rect.intersect(monitor.bounds())) else {
        return add_dim(root, 0.0, 0.0, width, height);
    };

    let local_left = (selection.left - monitor.left) as f32 / scale_x;
    let local_top = (selection.top - monitor.top) as f32 / scale_y;
    let local_right = (selection.right - monitor.left) as f32 / scale_x;
    let local_bottom = (selection.bottom - monitor.top) as f32 / scale_y;
    root = add_dim(root, 0.0, 0.0, local_left, height);
    root = add_dim(root, local_left, 0.0, local_right - local_left, local_top);
    root = add_dim(root, local_right, 0.0, width - local_right, height);
    root = add_dim(root, local_left, local_bottom, local_right - local_left, height - local_bottom);

    if state.charge_enabled {
        if let Some(start) = state.drag_start {
            let active_corner = usize::from(state.cursor.x >= start.x)
                | (usize::from(state.cursor.y >= start.y) << 1);
            root = root.child(magic::charge_view(
                (width, height),
                (local_left, local_top),
                (local_right - local_left, local_bottom - local_top),
                active_corner,
                state.charge_elapsed,
            ));
        }
    }

    let accent = Color { r: 0.73, g: 0.66, b: 1.0, a: 1.0 };
    let stroke_x = (1.0 / scale_x).max(0.7);
    let stroke_y = (1.0 / scale_y).max(0.7);
    let selection_width = (local_right - local_left).max(stroke_x);
    let selection_height = (local_bottom - local_top).max(stroke_y);
    root = root
        .child(rect(local_left, local_top, selection_width, stroke_y, accent))
        .child(rect(local_left, local_bottom - stroke_y, selection_width, stroke_y, accent))
        .child(rect(local_left, local_top, stroke_x, selection_height, accent))
        .child(rect(local_right - stroke_x, local_top, stroke_x, selection_height, accent));

    let (cursor_x, cursor_y) = (
        (state.cursor.x - monitor.left) as f32 / scale_x,
        (state.cursor.y - monitor.top) as f32 / scale_y,
    );
    if cursor_x >= 0.0 && cursor_y >= 0.0 && cursor_x < width && cursor_y < height {
        let label = format!("{} × {} px", selection.width(), selection.height());
        // Prefer the outside of the moving edge, keeping room for the corner star.
        let gap = if state.charge_enabled { 54.0 } else { 14.0 };
        let left = cursor_x - gap - 112.0;
        let right = cursor_x + gap;
        let prefer_left = state.drag_start.is_some_and(|start| state.cursor.x < start.x);
        let use_left = left >= 8.0 && (prefer_left || right + 120.0 > width);
        let label_x = (if use_left { left } else { right }).min((width - 120.0).max(8.0));
        let label_y = (cursor_y + 14.0).min((height - 42.0).max(8.0));
        root = root.child(
            el()
                .absolute(label_x, label_y)
                .padding(7.0)
                .radius(6.0)
                .fill(Color { r: 0.08, g: 0.07, b: 0.12, a: 0.92 })
                .child(text(label).color(Color::WHITE)),
        );
    }

    root
}

fn add_dim(root: El, x: f32, y: f32, width: f32, height: f32) -> El {
    if width <= 0.0 || height <= 0.0 {
        return root;
    }
    root.child(rect(x, y, width, height, Color::BLACK.alpha(0.48)))
}

fn rect(x: f32, y: f32, width: f32, height: f32, color: Color) -> El {
    el().absolute(x, y).size(width, height).fill(color)
}
