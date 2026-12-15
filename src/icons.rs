use rune::{Color, El, LineCap, Shape, canvas};

#[derive(Clone, Copy)]
pub(crate) enum Icon {
    Wand,
    Check,
    Copy,
    Save,
    Undo,
    Annotate,
    Minus,
    Plus,
    Close,
}

pub(crate) fn view(icon: Icon, color: Color, size: f32) -> El {
    let path = match icon {
        Icon::Wand => "M3 18L14 7L17 10L6 21Z M11 10L14 13 M19 2V6 M17 4H21 M6 4V9 M3.5 6.5H8.5 M19 14V19 M16.5 16.5H21.5",
        Icon::Check => "M4.5 12.5L9.5 17.5L19.5 6.5",
        Icon::Copy => "M9 5V4C9 3 10 2.5 11 2.5H19C20.5 2.5 21.5 3.5 21.5 5V13C21.5 14 21 15 20 15H19 M5 8H13.5C15 8 16 9 16 10.5V19C16 20.5 15 21.5 13.5 21.5H5C3.5 21.5 2.5 20.5 2.5 19V10.5C2.5 9 3.5 8 5 8Z",
        Icon::Save => "M12 3V15 M7 10L12 15L17 10 M3 15V18C3 19.7 4.3 21 6 21H18C19.7 21 21 19.7 21 18V15",
        Icon::Undo => "M4 10A8 8 0 1 1 6 17 M4 4V10H10",
        Icon::Annotate => "M4 17.5L4.8 14L15.9 2.9C16.7 2.1 18 2.1 18.8 2.9L21.1 5.2C21.9 6 21.9 7.3 21.1 8.1L10 19.2L6.5 20Z M14.5 4.3L19.7 9.5 M4.5 14.5L10 20",
        Icon::Minus => "M5 12H19",
        Icon::Plus => "M12 5V19 M5 12H19",
        Icon::Close => "M6 6L18 18 M18 6L6 18",
    };
    let shape = Shape::new()
        .view_box(24.0, 24.0)
        .stroke_svg(path, 1.8, LineCap::Round, color);
    canvas(shape).size(size, size)
}
