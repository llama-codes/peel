use std::sync::LazyLock;

use rune::{Color, Cursor, El, Pixels, Shadow, SurfaceFit, TextStyle, el, text};

use crate::composition::{AspectRatio, Background};
use crate::cutout::CutoutState;
use crate::icons::{self, Icon};
use crate::toolbar;

const WIDTH: f32 = 820.0;
const HEIGHT: f32 = 520.0;
const PANEL_WIDTH: f32 = 246.0;
const PREVIEW_LEFT: f32 = 16.0;
const PREVIEW_TOP: f32 = 60.0;
const PREVIEW_WIDTH: f32 = 520.0;
const PREVIEW_HEIGHT: f32 = 444.0;

const PANEL: Color = Color { r: 0.035, g: 0.030, b: 0.055, a: 0.985 };
const PANEL_BORDER: Color = Color { r: 0.22, g: 0.19, b: 0.32, a: 0.72 };
const TEXT: Color = Color { r: 0.94, g: 0.93, b: 0.98, a: 1.0 };
const MUTED: Color = Color { r: 0.68, g: 0.67, b: 0.76, a: 1.0 };
const ACCENT: Color = Color { r: 0.69, g: 0.60, b: 1.0, a: 1.0 };
const CONTROL: Color = Color { r: 0.073, g: 0.063, b: 0.115, a: 1.0 };
const CONTROL_BORDER: Color = Color { r: 0.19, g: 0.17, b: 0.26, a: 0.50 };
const PREVIEW: Color = Color { r: 0.10, g: 0.095, b: 0.14, a: 1.0 };
static PREVIEW_CHECKER: LazyLock<Pixels> = LazyLock::new(|| {
    let mut rgba = vec![0u8; 32 * 32 * 4];
    for y in 0..32 {
        for x in 0..32 {
            let color = if (x / 16 + y / 16) % 2 == 0 { [48, 46, 61, 255] } else { [31, 30, 41, 255] };
            let offset = (y * 32 + x) * 4;
            rgba[offset..offset + 4].copy_from_slice(&color);
        }
    }
    Pixels::from_rgba(32, 32, rgba)
});
const IMAGE_SHADOW: Shadow = Shadow {
    x: 0.0,
    y: 9.0,
    blur: 20.0,
    spread: 0.0,
    color: Color { r: 0.0, g: 0.0, b: 0.0, a: 0.45 },
    inset: false,
};

#[derive(Clone, Copy)]
pub(crate) struct EditorLayout {
    pub window_size: (f32, f32),
    pub preview_rect: (f32, f32, f32, f32),
    pub toolbar_origin: (f32, f32),
    pub toolbar_scale: f32,
    pub close_origin: (f32, f32),
    pub close_size: (f32, f32),
    pub composition_center: (f32, f32),
    scale: f32,
}

impl EditorLayout {
    pub fn new(monitor_width: f32, monitor_height: f32) -> Self {
        let scale = (monitor_width / WIDTH)
            .min(monitor_height / HEIGHT)
            .min(1.0)
            .max(0.1);
        let width = WIDTH * scale;
        let height = HEIGHT * scale;
        let preview_rect = (
            PREVIEW_LEFT * scale,
            PREVIEW_TOP * scale,
            PREVIEW_WIDTH * scale,
            PREVIEW_HEIGHT * scale,
        );
        Self {
            window_size: (width, height),
            preview_rect,
            toolbar_origin: (16.0 * scale, 10.0 * scale),
            toolbar_scale: scale,
            close_origin: (width - 54.0 * scale, 22.0 * scale),
            close_size: (28.0 * scale, 28.0 * scale),
            composition_center: (
                preview_rect.0 + preview_rect.2 * 0.5,
                preview_rect.1 + preview_rect.3 * 0.5,
            ),
            scale,
        }
    }
}

pub(crate) fn view(
    state: &CutoutState,
    layout: EditorLayout,
    image: &Pixels,
    image_size: (u32, u32),
) -> El {
    let mut root = el()
        .size(layout.window_size.0, layout.window_size.1)
        .radius(18.0 * layout.scale)
        .fill(Color { r: 0.022, g: 0.019, b: 0.036, a: 1.0 })
        .border(layout.scale, PANEL_BORDER)
        .child(
            el()
                .key("peel-editor-drag")
                .absolute(0.0, 0.0)
                .size(layout.window_size.0, layout.window_size.1)
                .hit()
                .window_drag()
                .cursor(Cursor::Grab),
        );
    root = root.child(preview(layout, image, image_size, state.settings.background));
    root = root.child(settings_panel(state, layout));
    root = root.child(toolbar::view(state, layout.toolbar_origin, layout.toolbar_scale));
    root.child(close_button(layout.close_origin, layout.close_size))
}

fn preview(layout: EditorLayout, image: &Pixels, image_size: (u32, u32), background: Background) -> El {
    let (left, top, width, height) = layout.preview_rect;
    let scale = layout.scale;
    let mut panel = el()
        .key("peel-editor-preview")
        .absolute(left, top)
        .size(width, height)
        .radius(14.0 * scale)
        .fill(PREVIEW)
        .border(1.0 * scale, PANEL_BORDER)
        .clip_rounded(14.0 * scale);

    let image_inset = 2.0 * scale;
    let available_width = (width - 36.0 * scale).max(1.0);
    let available_height = (height - 36.0 * scale).max(1.0);
    let ratio = image_size.0 as f32 / image_size.1.max(1) as f32;
    let image_width = available_width.min(available_height * ratio);
    let image_height = (image_width / ratio).min(available_height);
    let image_x = (width - image_width) * 0.5;
    let image_y = (height - image_height) * 0.5;

    if matches!(background, Background::Transparent | Background::Original) {
        let tile = 32.0 * scale;
        panel = panel.child(
            el()
                .key("peel-preview-checker")
                .absolute(image_x, image_y)
                .size(image_width, image_height)
                .pixels_tile(&PREVIEW_CHECKER, [tile, tile]),
        );
    }

    panel = panel.child(
        el()
            .key("peel-editor-composition-frame")
            .absolute(image_x - image_inset, image_y - image_inset)
            .size(image_width + image_inset * 2.0, image_height + image_inset * 2.0)
            .radius(10.0 * scale)
            .border(image_inset, Color { r: 0.60, g: 0.51, b: 0.95, a: 1.0 })
            .box_shadow(IMAGE_SHADOW)
            .hit()
            .window_drag()
            .cursor(Cursor::Grab)
            .child(
                el()
                    .key("peel-editor-composition")
                    .absolute(image_inset, image_inset)
                    .size(image_width, image_height)
                    .radius(8.0 * scale)
                    .pixels_fit(image, SurfaceFit::Fit),
            ),
    );
    panel
}

fn settings_panel(state: &CutoutState, layout: EditorLayout) -> El {
    let s = layout.scale;
    let left = 558.0 * s;
    let top = 12.0 * s;
    let width = PANEL_WIDTH * s;
    let height = 496.0 * s;
    let inner_left = left + 12.0 * s;
    let inner_width = width - 24.0 * s;

    let mut panel = el()
        .key("peel-editor-settings")
        .absolute(left, top)
        .size(width, height)
        .radius(14.0 * s)
        .fill(PANEL)
        .border(1.0 * s, PANEL_BORDER)
        .clip_rounded(14.0 * s)
        .child(label("Style", 14.0 * s, 600.0, TEXT).key("peel-editor-title").absolute(inner_left - left, 15.0 * s));

    panel = panel.child(label("BACKGROUND", 9.0 * s, 650.0, MUTED).key("peel-editor-background-title").absolute(inner_left - left, 48.0 * s));

    let backgrounds = [
        Background::Original,
        Background::Aurora,
        Background::Midnight,
        Background::Cream,
        Background::Peach,
        Background::Mint,
        Background::Transparent,
    ];
    let tile_gap = 4.0 * s;
    let tile_width = (inner_width - tile_gap * 3.0) / 4.0;
    let tile_height = 57.0 * s;
    for (index, background) in backgrounds.into_iter().enumerate() {
        let column = index % 4;
        let row = index / 4;
        let x = inner_left - left + column as f32 * (tile_width + tile_gap);
        let y = 65.0 * s + row as f32 * (tile_height + tile_gap);
        let width = if background == Background::Transparent { 2.0 * tile_width + tile_gap } else { tile_width };
        panel = panel.child(background_tile(background, state.settings.background, x, y, width, tile_height, s));
    }

    panel = panel.child(label("ASPECT", 9.0 * s, 650.0, MUTED).key("peel-editor-aspect-title").absolute(inner_left - left, 210.0 * s));
    let aspect_labels = ["Orig", "Square", "16:9", "4:5"];
    let aspect_help = [
        "Keep the original image proportions",
        "Use a square aspect ratio",
        "Use a 16:9 landscape aspect ratio",
        "Use a 4:5 portrait aspect ratio",
    ];
    let aspect_values = [
        AspectRatio::Original,
        AspectRatio::Square,
        AspectRatio::Landscape,
        AspectRatio::Portrait,
    ];
    let aspect_gap = 4.0 * s;
    let aspect_width = (inner_width - aspect_gap * 3.0) / 4.0;
    for index in 0..aspect_labels.len() {
        let x = inner_left - left + index as f32 * (aspect_width + aspect_gap);
        panel = panel.child(
            choice_button(
                format!("peel-editor-aspect-{}", aspect_labels[index]),
                aspect_labels[index],
                aspect_help[index],
                x,
                228.0 * s,
                aspect_width,
                30.0 * s,
                state.settings.aspect == aspect_values[index],
                s,
                move |state: &mut CutoutState| state.set_aspect(aspect_values[index]),
            ),
        );
    }

    panel = panel.child(setting_row(
        "Padding",
        state.settings.padding,
        inner_left - left,
        291.0 * s,
        inner_width,
        s,
        "peel-editor-padding",
        CutoutState::decrease_padding,
        CutoutState::increase_padding,
    ));
    panel = panel.child(setting_row(
        "Corners",
        state.settings.corners,
        inner_left - left,
        359.0 * s,
        inner_width,
        s,
        "peel-editor-corners",
        CutoutState::decrease_corners,
        CutoutState::increase_corners,
    ));
    panel = panel.child(setting_row(
        "Shadow",
        state.settings.shadow,
        inner_left - left,
        427.0 * s,
        inner_width,
        s,
        "peel-editor-shadow",
        CutoutState::decrease_shadow,
        CutoutState::increase_shadow,
    ));

    panel.child(
        step_button(
            "peel-editor-reset-original".into(),
            "Reset to original",
            Icon::Undo,
            width - 82.0 * s,
            8.0 * s,
            32.0 * s,
            s,
            CutoutState::reset_original,
        ),
    )
}

fn background_tile(
    background: Background,
    selected: Background,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    scale: f32,
) -> El {
    let name = background_name(background);
    let fill = background_swatch(background);
    let mut tile = el()
        .key(format!("peel-editor-background-{name}"))
        .absolute(x, y)
        .size(width, height)
        .radius(7.0 * scale)
        .fill(CONTROL)
        .border(1.0 * scale, if selected == background { ACCENT } else { CONTROL_BORDER })
        .hover_border(ACCENT)
        .hit()
        .role("button")
        .label(name)
        .help(name)
        .focusable(true)
        .press_on_return()
        .cursor(Cursor::Pointer)
        .on_press(move |state: &mut CutoutState| state.set_background(background));

    let swatch_height = 34.0 * scale;
    if background == Background::Transparent {
        tile = tile.child(
            el().absolute(scale, scale)
                .size(width - 2.0 * scale, swatch_height)
                .clip_rounded(5.0 * scale)
                .pixels_tile(&PREVIEW_CHECKER, [16.0 * scale; 2]),
        );
    } else {
        tile = tile.child(
            el()
                .key(format!("peel-editor-swatch-{name}"))
                .absolute(1.0 * scale, 1.0 * scale)
                .size(width - 2.0 * scale, swatch_height)
                .radius(5.0 * scale)
                .fill(fill),
        );
    }
    tile.child(
        el()
            .key(format!("peel-editor-label-{name}"))
            .absolute(0.0, swatch_height)
            .size(width, height - swatch_height)
            .center()
            .child(text(name).font(TextStyle::new(10.5 * scale, 550.0)).color(TEXT)),
    )
}

fn setting_row(
    title: &'static str,
    value: u32,
    x: f32,
    y: f32,
    width: f32,
    scale: f32,
    key: &'static str,
    decrease: fn(&mut CutoutState),
    increase: fn(&mut CutoutState),
) -> El {
    let button_size = 32.0 * scale;
    let value_width = 42.0 * scale;
    let title_width = width - button_size * 2.0 - value_width - 12.0 * scale;
    let (decrease_help, increase_help) = match title {
        "Padding" => ("Decrease padding", "Increase padding"),
        "Corners" => ("Decrease corners", "Increase corners"),
        _ => ("Decrease shadow", "Increase shadow"),
    };
    el()
        .key(format!("{key}-row"))
        .absolute(x, y)
        .size(width, 48.0 * scale)
        .child(label(title, 11.0 * scale, 550.0, TEXT).key(format!("{key}-title")).absolute(0.0, 3.0 * scale))
        .child(
            label(&format!("{value} px"), 9.0 * scale, 500.0, MUTED)
                .key(format!("{key}-value"))
                .absolute(title_width, 5.0 * scale),
        )
        .child(step_button(
            format!("{key}-minus"),
            decrease_help,
            Icon::Minus,
            title_width + value_width + 4.0 * scale,
            0.0,
            button_size,
            scale,
            decrease,
        ))
        .child(step_button(
            format!("{key}-plus"),
            increase_help,
            Icon::Plus,
            title_width + value_width + 8.0 * scale + button_size,
            0.0,
            button_size,
            scale,
            increase,
        ))
}

fn step_button(
    key: String,
    help: &'static str,
    icon: Icon,
    x: f32,
    y: f32,
    size: f32,
    scale: f32,
    action: fn(&mut CutoutState),
) -> El {
    el()
        .key(key)
        .absolute(x, y)
        .size(size, size)
        .radius(7.0 * scale)
        .fill(CONTROL)
        .border(1.0 * scale, CONTROL_BORDER)
        .hover_fill(Color { r: 0.25, g: 0.22, b: 0.34, a: 1.0 })
        .hit()
        .role("button")
        .label(help)
        .help(help)
        .focusable(true)
        .press_on_return()
        .cursor(Cursor::Pointer)
        .on_press(action)
        .child(icons::view(icon, TEXT, 18.0 * scale).absolute(7.0 * scale, 7.0 * scale))
}

fn choice_button(
    key: String,
    label: &'static str,
    help: &'static str,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    selected: bool,
    scale: f32,
    action: impl Fn(&mut CutoutState) + 'static,
) -> El {
    el()
        .key(key)
        .absolute(x, y)
        .size(width, height)
        .radius(7.0 * scale)
        .fill(if selected { Color { r: 0.26, g: 0.22, b: 0.38, a: 1.0 } } else { CONTROL })
        .border(1.0 * scale, if selected { ACCENT } else { CONTROL_BORDER })
        .hover_border(ACCENT)
        .hit()
        .role("button")
        .label(label)
        .help(help)
        .focusable(true)
        .press_on_return()
        .cursor(Cursor::Pointer)
        .on_press(action)
        .center()
        .child(text(label).font(TextStyle::new(12.0 * scale, 550.0)).color(TEXT))
}

fn close_button(origin: (f32, f32), size: (f32, f32)) -> El {
    el()
        .key("peel-editor-close")
        .absolute(origin.0, origin.1)
        .size(size.0, size.1)
        .radius(size.0.min(size.1) * 0.5)
        .fill(Color { r: 0.25, g: 0.14, b: 0.22, a: 1.0 })
        .border(1.0, Color { r: 0.86, g: 0.69, b: 0.79, a: 0.88 })
        .hover_fill(Color { r: 0.42, g: 0.20, b: 0.31, a: 1.0 })
        .hit()
        .role("button")
        .label("Close cutout")
        .help("Dismiss the cutout")
        .focusable(true)
        .press_on_return()
        .cursor(Cursor::Pointer)
        .on_press(|state: &mut CutoutState| state.dismiss())
        .child(icons::view(Icon::Close, Color::WHITE, 14.0 * size.0.min(size.1) / 28.0)
            .absolute(size.0 * 0.25, size.1 * 0.25))
}

fn label(value: &str, size: f32, weight: f32, color: Color) -> El {
    el().child(text(value).font(TextStyle::new(size, weight)).color(color))
}

fn background_name(background: Background) -> &'static str {
    match background {
        Background::Original => "Original",
        Background::Aurora => "Aurora",
        Background::Midnight => "Midnight",
        Background::Cream => "Cream",
        Background::Peach => "Peach",
        Background::Mint => "Mint",
        Background::Transparent => "Transparent",
    }
}

fn background_swatch(background: Background) -> Color {
    match background {
        Background::Original => Color { r: 0.39, g: 0.35, b: 0.53, a: 1.0 },
        Background::Aurora => Color { r: 0.53, g: 0.30, b: 0.78, a: 1.0 },
        Background::Midnight => Color { r: 0.06, g: 0.12, b: 0.29, a: 1.0 },
        Background::Cream => Color { r: 0.94, g: 0.88, b: 0.76, a: 1.0 },
        Background::Peach => Color { r: 0.94, g: 0.48, b: 0.34, a: 1.0 },
        Background::Mint => Color { r: 0.38, g: 0.74, b: 0.63, a: 1.0 },
        Background::Transparent => PREVIEW,
    }
}
