use std::sync::LazyLock;

use rune::{Beat, Color, Cursor, Easing, El, LineCap, Sequence, Shadow, Shape, Spring, TextStyle, canvas, el, text};

const PARTICLES: [Particle; 24] = [
    Particle::star(0.01, 0.05, 23.0, -0.76, -0.65, 8.0, 0.24, 0.56, 0.35, 0),
    Particle::star(0.34, 0.0, 15.0, -0.10, -0.96, -5.0, 0.16, 0.32, -0.60, 1),
    Particle::mote(0.66, 0.02, 4.0, 0.46, -0.89, 3.5, 0.11, 0.30, 0.20, 2),
    Particle::streak(0.94, 0.10, 13.0, 0.78, -0.63, -6.0, 0.12, 0.36, 0.90, 0),
    Particle::star(1.0, 0.35, 19.0, 0.98, -0.18, 5.0, 0.10, 0.36, -0.45, 2),
    Particle::mote(0.98, 0.68, 4.5, 0.94, 0.34, -4.0, 0.16, 0.30, 0.00, 3),
    Particle::star(0.96, 1.0, 24.0, 0.72, 0.69, -8.0, 0.24, 0.56, -0.30, 1),
    Particle::streak(0.65, 0.98, 11.0, 0.18, 0.98, 5.0, 0.18, 0.30, 0.75, 0),
    Particle::mote(0.34, 0.98, 3.5, -0.46, 0.89, -3.0, 0.10, 0.30, -0.50, 1),
    Particle::star(0.05, 1.0, 19.0, -0.80, 0.60, 6.0, 0.24, 0.56, 0.55, 3),
    Particle::streak(0.02, 0.70, 12.0, -0.97, 0.24, -5.0, 0.12, 0.30, -0.80, 2),
    Particle::mote(0.02, 0.36, 4.0, -0.90, -0.44, 4.0, 0.17, 0.30, 0.30, 0),
    Particle::star(0.51, 0.0, 16.0, 0.10, -0.99, 5.0, 0.13, 0.36, 0.90, 3),
    Particle::star(1.0, 0.82, 13.0, 0.98, 0.20, 4.0, 0.13, 0.30, 0.25, 0),
    Particle::streak(0.02, 0.84, 9.0, -0.90, 0.44, 6.0, 0.15, 0.30, 0.40, 1),
    Particle::star(0.78, 0.0, 14.0, 0.55, -0.84, -4.0, 0.13, 0.36, -0.65, 2),
    Particle::star(0.00, 0.55, 18.0, -1.0, -0.22, 6.0, 0.12, 0.36, 0.5, 1),
    Particle::star(0.49, 1.00, 17.0, 0.2, 0.90, -5.0, 0.14, 0.36, -0.4, 0),
    Particle::star(0.99, 0.06, 16.0, 0.82, -0.54, 4.0, 0.10, 0.36, 0.15, 2),
    Particle::star(0.04, 0.97, 10.0, -1.0, 0.15, -4.0, 0.12, 0.35, 0.65, 0),
    Particle::mote(0.99, 0.96, 6.0, 0.95, 0.15, -5.0, 0.16, 0.32, 0.0, 0),
    Particle::mote(0.71, 0.00, 5.0, -0.25, -1.0, 4.5, 0.11, 0.35, 0.0, 1),
    Particle::mote(0.03, 0.02, 6.0, -0.38, -0.93, 4.5, 0.12, 0.36, 0.0, 2),
    Particle::streak(0.85, 1.00, 13.0, 0.56, 0.78, -6.0, 0.10, 0.32, -0.35, 2),
];

const COLORS: [Color; 4] = [
    Color { r: 0.95, g: 0.92, b: 1.0, a: 1.0 },
    Color { r: 0.72, g: 0.65, b: 1.0, a: 1.0 },
    Color { r: 0.35, g: 0.69, b: 1.0, a: 1.0 },
    Color { r: 1.0, g: 0.82, b: 0.53, a: 1.0 },
];
// A saturated rim keeps the luminous center legible against white windows.
const RIMS: [Color; 4] = [
    Color { r: 0.24, g: 0.04, b: 0.95, a: 1.0 },
    Color { r: 0.45, g: 0.025, b: 0.95, a: 1.0 },
    Color { r: 0.02, g: 0.17, b: 0.96, a: 1.0 },
    Color { r: 0.96, g: 0.27, b: 0.01, a: 1.0 },
];
const STAR_PATH: &str = "M12 1Q14 10 23 12Q14 14 12 23Q10 14 1 12Q10 10 12 1Z";

static PARTICLE_TRACKS: LazyLock<[[Beat; 4]; PARTICLES.len()]> = LazyLock::new(|| {
    std::array::from_fn(|index| {
        let particle = PARTICLES[index];
        let tangent = (-particle.dy, particle.dx);
        let outward = |distance: f32, arc: f32, gravity: f32| {
            (
                particle.dx * distance + tangent.0 * arc,
                particle.dy * distance + tangent.1 * arc + gravity,
            )
        };
        let (pop_x, pop_y) = outward(30.0, particle.bend * 0.5, 1.0);
        let (arc_x, arc_y) = outward(64.0, particle.bend * 1.5, 8.0);
        let (end_x, end_y) = outward(88.0, particle.bend * 2.0, 22.0);
        let duration = particle.duration + 0.4;
        [
            Beat::new(0.0).opacity(0.0).scale(0.48),
            Beat::new(0.08)
                .opacity(1.0)
                .scale(2.2)
                .translate(pop_x, pop_y)
                .rotate(0.25)
                .easing(Easing::EASE_OUT),
            Beat::new(duration * 0.62)
                .opacity(1.0)
                .scale(1.65)
                .translate(arc_x, arc_y)
                .rotate(1.35)
                .easing(Easing::LINEAR),
            Beat::new(duration)
                .opacity(0.0)
                .scale(0.42)
                .translate(end_x, end_y)
                .rotate(3.8)
                .easing(Easing::EASE_IN_OUT),
        ]
    })
});

// Each segment lights up as the pulse reaches it. Hold transparent poses
// before and after playback since Rune multiplies the element opacity.
const PULSE: &[Beat] = &[
    Beat::new(0.0).opacity(0.0),
    Beat::new(0.008).opacity(1.0),
    Beat::new(0.08).opacity(1.0),
    Beat::new(0.16).opacity(0.0),
];

const COMET_PULSE: &[Beat] = &[
    Beat::new(0.0).opacity(0.0).scale(0.55),
    Beat::new(0.008).opacity(1.0).scale(1.0).easing(Easing::EASE_OUT),
    Beat::new(0.05).opacity(0.55).scale(0.65).easing(Easing::LINEAR),
    Beat::new(0.16).opacity(0.0).scale(0.5).easing(Easing::EASE_OUT),
];

const FINALE: &[Beat] = &[
    Beat::new(0.0).opacity(0.0).scale(0.7),
    Beat::new(0.08).opacity(1.0).scale(1.35).easing(Easing::EASE_OUT),
    Beat::new(0.18).opacity(0.95).scale(1.0).easing(Easing::EASE_OUT),
    Beat::new(0.5).opacity(0.0).scale(0.72).easing(Easing::EASE_IN_OUT),
];

static STAR_SHAPES: LazyLock<[Shape; 4]> = LazyLock::new(|| {
    std::array::from_fn(|index| {
        Shape::new()
            .view_box(24.0, 24.0)
            .stroke_svg(STAR_PATH, 2.0, LineCap::Round, RIMS[index])
            .fill_svg(STAR_PATH, COLORS[index])
            .fill_svg("M12 6L13.5 10.5L18 12L13.5 13.5L12 18L10.5 13.5L6 12L10.5 10.5Z", Color::WHITE)
    })
});

pub(crate) const PIN_BADGE_SIZE: f32 = 34.0;
const PIN_VIEW_SIZE: f32 = 184.0;
const PIN_BADGE_ORIGIN: f32 = (PIN_VIEW_SIZE - PIN_BADGE_SIZE) * 0.5;
const PIN_RING_SIZE: f32 = 72.0;
const PIN_PLACE_DURATION: f32 = 0.7;
const PIN_PLACE_STEPS: usize = 32;

static PIN_PLACE: LazyLock<[Beat; PIN_PLACE_STEPS]> = LazyLock::new(|| {
    let spring = Spring::from_response(PIN_PLACE_DURATION, 0.72);
    std::array::from_fn(|index| {
        let progress = index as f32 / (PIN_PLACE_STEPS - 1) as f32;
        let time = PIN_PLACE_DURATION * progress;
        let scale = if index + 1 == PIN_PLACE_STEPS {
            1.0
        } else {
            spring.sample(1.26, 0.0, 1.0, time).0
        };
        let opacity = (0.3 + progress * 4.8).min(1.0);
        Beat::new(time as f64).opacity(opacity).scale(scale).easing(Easing::LINEAR)
    })
});

const PIN_PLACE_RING: &[Beat] = &[
    Beat::new(0.0).opacity(0.0).scale(0.55),
    Beat::new(0.08).opacity(1.0).scale(1.0).easing(Easing::EASE_OUT),
    Beat::new(0.7).opacity(0.0).scale(2.35).easing(Easing::EASE_IN_OUT),
];

const PIN_MOVE_RING: &[Beat] = &[
    Beat::new(0.0).opacity(0.0).scale(0.72),
    Beat::new(0.06).opacity(0.95).scale(1.0).easing(Easing::EASE_OUT),
    Beat::new(0.7).opacity(0.0).scale(2.0).easing(Easing::EASE_IN_OUT),
];

const PIN_SPARKS: [(f32, f32, f32, usize); 14] = [
    (-0.98, -0.18, 13.0, 1),
    (-0.88, -0.48, 12.0, 2),
    (-0.70, -0.72, 14.0, 1),
    (-0.40, -0.91, 11.0, 2),
    (-0.08, -0.99, 13.0, 1),
    (0.28, -0.96, 12.0, 2),
    (0.60, -0.80, 14.0, 1),
    (0.86, -0.50, 12.0, 2),
    (0.99, -0.12, 13.0, 1),
    (0.92, 0.40, 11.0, 2),
    (0.66, 0.75, 14.0, 1),
    (0.32, 0.94, 12.0, 2),
    (-0.12, 0.99, 13.0, 1),
    (-0.68, 0.74, 12.0, 2),
];

static PIN_SPARK_TRACKS: LazyLock<[[Beat; 3]; PIN_SPARKS.len()]> = LazyLock::new(|| {
    std::array::from_fn(|index| {
        let (dx, dy, _, _) = PIN_SPARKS[index];
        [
            Beat::new(0.0).opacity(0.0).scale(0.2),
            Beat::new(0.1)
                .opacity(1.0)
                .scale(1.15)
                .translate(dx * 13.0, dy * 13.0)
                .easing(Easing::EASE_OUT),
            Beat::new(0.7)
                .opacity(0.0)
                .scale(0.12)
                .translate(dx * 68.0, dy * 68.0)
                .easing(Easing::EASE_IN_OUT),
        ]
    })
});

const PIN_FLASH: &[Beat] = &[
    Beat::new(0.0).opacity(0.0).scale(0.35),
    Beat::new(0.035).opacity(1.0).scale(1.15).easing(Easing::EASE_OUT),
    Beat::new(0.18).opacity(0.0).scale(1.9).easing(Easing::EASE_IN_OUT),
];

// Idle annotate motion stays in Rune's retained timelines; removing pin views
// when annotate closes also stops these repeating tracks without state updates.
const PIN_HALO: &[Beat] = &[
    Beat::new(0.0).opacity(0.16).scale(0.9),
    Beat::new(1.2).opacity(0.35).scale(1.18).easing(Easing::EASE_IN_OUT),
    Beat::new(2.4).opacity(0.16).scale(0.9).easing(Easing::EASE_IN_OUT),
];

const ANNOTATE_BORDER_HALO: &[Beat] = &[
    Beat::new(0.0).opacity(0.3),
    Beat::new(1.2).opacity(0.8).easing(Easing::EASE_IN_OUT),
    Beat::new(2.4).opacity(0.3).easing(Easing::EASE_IN_OUT),
];

const ANNOTATE_BORDER_SPARK_DIRECTIONS: [(f32, f32); 4] = [
    (28.0, 0.0),
    (0.0, 28.0),
    (-28.0, 0.0),
    (0.0, -28.0),
];

static ANNOTATE_BORDER_SPARK_TRACKS: LazyLock<[[Beat; 4]; 4]> = LazyLock::new(|| {
    std::array::from_fn(|index| {
        let (dx, dy) = ANNOTATE_BORDER_SPARK_DIRECTIONS[index];
        [
            Beat::new(0.0).opacity(0.0).scale(0.4),
            Beat::new(0.25)
                .opacity(0.62)
                .scale(0.9)
                .translate(dx * 0.25, dy * 0.25)
                .easing(Easing::EASE_OUT),
            Beat::new(0.95)
                .opacity(0.34)
                .scale(0.72)
                .translate(dx * 0.72, dy * 0.72)
                .easing(Easing::LINEAR),
            Beat::new(1.5)
                .opacity(0.0)
                .scale(0.35)
                .translate(dx, dy)
                .easing(Easing::EASE_IN_OUT),
        ]
    })
});

const PIN_AMBIENT_SPARK_A: &[Beat] = &[
    Beat::new(0.0).opacity(0.0).scale(0.45),
    Beat::new(0.22).opacity(0.72).scale(0.9).translate(8.0, -7.0).easing(Easing::EASE_OUT),
    Beat::new(0.62).opacity(0.0).scale(0.4).translate(15.0, -13.0).easing(Easing::EASE_IN_OUT),
    Beat::new(2.4).opacity(0.0).scale(0.45),
];

const PIN_AMBIENT_SPARK_B: &[Beat] = &[
    Beat::new(0.0).opacity(0.0).scale(0.45),
    Beat::new(0.22).opacity(0.68).scale(0.85).translate(-7.0, -8.0).easing(Easing::EASE_OUT),
    Beat::new(0.62).opacity(0.0).scale(0.4).translate(-13.0, -15.0).easing(Easing::EASE_IN_OUT),
    Beat::new(2.4).opacity(0.0).scale(0.45),
];

const PIN_AMBIENT_SPARK_C: &[Beat] = &[
    Beat::new(0.0).opacity(0.0).scale(0.45),
    Beat::new(0.22).opacity(0.7).scale(0.9).translate(7.0, 8.0).easing(Easing::EASE_OUT),
    Beat::new(0.62).opacity(0.0).scale(0.4).translate(14.0, 14.0).easing(Easing::EASE_IN_OUT),
    Beat::new(2.4).opacity(0.0).scale(0.45),
];

const PIN_AMBIENT_SPARK_TRACKS: [&[Beat]; 3] = [
    PIN_AMBIENT_SPARK_A,
    PIN_AMBIENT_SPARK_B,
    PIN_AMBIENT_SPARK_C,
];
const PIN_AMBIENT_SPARK_POSITIONS: [(f32, f32); 3] = [(-27.0, -12.0), (24.0, -18.0), (8.0, 28.0)];

const PIN_NOTE_GLINT: &[Beat] = &[
    Beat::new(0.0).opacity(0.0).scale(0.3),
    Beat::new(0.04).opacity(1.0).scale(1.0).easing(Easing::EASE_OUT),
    Beat::new(0.3).opacity(0.0).scale(0.3).easing(Easing::EASE_IN_OUT),
];

const PIN_NOTE_RING: &[Beat] = &[
    Beat::new(0.0).opacity(0.0).scale(0.6),
    Beat::new(0.08).opacity(1.0).scale(1.0).easing(Easing::EASE_OUT),
    Beat::new(0.7).opacity(0.0).scale(1.85).easing(Easing::EASE_IN_OUT),
];

const PIN_ENTER: &[Beat] = &[
    Beat::new(0.0).opacity(0.0).scale(0.55),
    Beat::new(0.19).opacity(1.0).scale(1.18).easing(Easing::EASE_OUT),
    Beat::new(0.4).opacity(1.0).scale(1.0).easing(Easing::EASE_IN_OUT),
];

const PIN_COPY_FLASH: &[Beat] = &[
    Beat::new(0.0).opacity(0.0).scale(0.7),
    Beat::new(0.07).opacity(1.0).scale(1.22).easing(Easing::EASE_OUT),
    Beat::new(0.3).opacity(0.0).scale(1.75).easing(Easing::EASE_IN_OUT),
];

const PIN_NUMBER_OUT: &[Beat] = &[
    Beat::new(0.0).opacity(1.0).translate(0.0, 0.0),
    Beat::new(0.22).opacity(0.0).translate(0.0, -7.0).easing(Easing::EASE_IN_OUT),
];

const PIN_NUMBER_IN: &[Beat] = &[
    Beat::new(0.0).opacity(0.0).translate(0.0, 7.0),
    Beat::new(0.22).opacity(1.0).translate(0.0, 0.0).easing(Easing::EASE_OUT),
];

const PIN_DELETE_BADGE: &[Beat] = &[
    Beat::new(0.0).opacity(1.0).scale(1.0),
    Beat::new(0.22).opacity(0.9).scale(0.85).easing(Easing::EASE_IN),
    Beat::new(0.7).opacity(0.0).scale(0.12).easing(Easing::EASE_IN_OUT),
];

const ENTRY_EDGE: &[Beat] = &[
    Beat::new(0.0).opacity(0.0),
    Beat::new(0.08).opacity(0.95).easing(Easing::EASE_OUT),
    Beat::new(0.58).opacity(0.0).easing(Easing::EASE_IN_OUT),
];

const LIGHT_SWEEP_SEGMENT: &[Beat] = &[
    Beat::new(0.0).opacity(0.0),
    Beat::new(0.04).opacity(1.0).easing(Easing::EASE_IN_OUT),
    Beat::new(0.1).opacity(0.0).easing(Easing::EASE_IN_OUT),
];

const PIN_DRAG_SHADOW: Shadow = Shadow {
    x: 0.0,
    y: 7.0,
    blur: 18.0,
    spread: 0.0,
    color: Color { r: 0.0, g: 0.0, b: 0.0, a: 0.42 },
    inset: false,
};

pub(crate) fn pin_view(
    number: usize,
    visual_id: u64,
    center: (f32, f32),
    place_serial: Option<u64>,
    note_save_serial: u64,
    move_serial: u64,
    previous_number: Option<usize>,
    number_serial: u64,
    entry_serial: u64,
    entry_delay: f64,
    dragging: bool,
    drag_heading: Option<(f32, f32)>,
    animations_enabled: bool,
) -> El {
    let origin = (center.0 - PIN_VIEW_SIZE * 0.5, center.1 - PIN_VIEW_SIZE * 0.5);
    let mut view = el()
        .key(format!("peel-pin-view-{visual_id}-{entry_serial}"))
        .absolute(origin.0, origin.1)
        .size(PIN_VIEW_SIZE, PIN_VIEW_SIZE);

    if animations_enabled {
        if entry_serial > 0 {
            view = view.sequence(Sequence::new(PIN_ENTER).delay(entry_delay));
        }
        view = view.child(pin_halo(visual_id));
        for index in 0..PIN_AMBIENT_SPARK_TRACKS.len() {
            view = view.child(pin_ambient_spark(visual_id, index));
        }
        if let Some(serial) = place_serial {
            view = view
                .child(pin_ring(visual_id, serial, 0, RIMS[1], PIN_PLACE_RING, PIN_RING_SIZE, 0.0))
                .child(pin_ring(visual_id, serial, 1, RIMS[2], PIN_PLACE_RING, PIN_RING_SIZE, 0.12))
                .child(pin_flash(visual_id, serial));
            for index in 0..PIN_SPARKS.len() {
                view = view.child(pin_spark(visual_id, serial, index, false, index as f64 * 0.006));
            }
        }
        if move_serial > 0 {
            view = view.child(pin_ring(visual_id, move_serial, 2, RIMS[2], PIN_MOVE_RING, PIN_RING_SIZE, 0.0));
        }
        if dragging {
            if let Some(heading) = drag_heading {
                view = view.child(pin_comet_trail(visual_id, heading));
            }
        }
    }

    let mut badge = pin_badge(number, visual_id, place_serial.unwrap_or(0), previous_number, number_serial, true);
    if animations_enabled {
        if place_serial.is_some() {
            badge = badge.sequence(Sequence::new(&*PIN_PLACE));
        }
        if dragging {
            badge = el()
                .key(format!("peel-pin-drag-lift-{visual_id}"))
                .absolute(PIN_BADGE_ORIGIN, PIN_BADGE_ORIGIN - 3.0)
                .size(PIN_BADGE_SIZE, PIN_BADGE_SIZE)
                .radius(PIN_BADGE_SIZE * 0.5)
                .scale(1.07)
                .box_shadow(PIN_DRAG_SHADOW)
                .child(badge.absolute(0.0, 0.0));
        }
    }
    view = view.child(badge);

    if animations_enabled && note_save_serial > 0 {
        view = view.child(pin_ring(
            visual_id,
            note_save_serial,
            3,
            COLORS[3],
            PIN_NOTE_RING,
            PIN_RING_SIZE,
            0.0,
        ));
        for (index, (x, y)) in [(92.0, 58.0), (126.0, 92.0), (92.0, 126.0), (58.0, 92.0)].into_iter().enumerate() {
            let size = 12.0;
            view = view.child(
                el().key(format!("peel-pin-note-glint-{visual_id}-{note_save_serial}-{index}"))
                    .absolute(x - size * 0.5, y - size * 0.5)
                    .size(size, size)
                    .box_shadow(glow(RIMS[3].alpha(0.95), 10.0))
                    .sequence(Sequence::new(PIN_NOTE_GLINT).delay(index as f64 * 0.11))
                    .child(canvas(STAR_SHAPES[3].clone()).size(size, size)),
            );
        }
        for (index, (x, y)) in [
            (92.0, 46.0),
            (124.0, 60.0),
            (138.0, 92.0),
            (124.0, 124.0),
            (92.0, 138.0),
            (60.0, 124.0),
            (46.0, 92.0),
            (60.0, 60.0),
        ]
        .into_iter()
        .enumerate()
        {
            let size = 8.0;
            view = view.child(
                el().key(format!("peel-pin-note-ring-star-{visual_id}-{note_save_serial}-{index}"))
                    .absolute(x - size * 0.5, y - size * 0.5)
                    .size(size, size)
                    .box_shadow(glow(RIMS[3].alpha(0.85), 8.0))
                    .sequence(Sequence::new(PIN_NOTE_GLINT).delay(0.08 + index as f64 * 0.055))
                    .child(canvas(STAR_SHAPES[3].clone()).size(size, size)),
            );
        }
    }

    view
}

pub(crate) fn pin_deletion_view(number: usize, visual_id: u64, center: (f32, f32), serial: u64) -> El {
    let origin = (center.0 - PIN_VIEW_SIZE * 0.5, center.1 - PIN_VIEW_SIZE * 0.5);
    let badge = pin_badge(number, visual_id, serial, None, 0, false)
        .sequence(Sequence::new(PIN_DELETE_BADGE));
    let mut view = el()
        .key(format!("peel-pin-deletion-{visual_id}-{serial}"))
        .absolute(origin.0, origin.1)
        .size(PIN_VIEW_SIZE, PIN_VIEW_SIZE)
        .child(badge);
    for index in 0..PIN_SPARKS.len() {
        view = view.child(pin_spark(visual_id, serial, index, true, index as f64 * 0.01));
    }
    view
}

pub(crate) fn annotate_entry_view(
    serial: u64,
    image_size: (f32, f32),
    screenshot: (f32, f32, f32, f32),
) -> El {
    let mut view = el()
        .key(format!("peel-annotate-entry-{serial}"))
        .absolute(0.0, 0.0)
        .size(image_size.0, image_size.1);
    for (index, strip) in edge_strips(screenshot, 0.0, 3.0).into_iter().enumerate() {
        view = view.child(
            glow_strip(format!("peel-annotate-entry-edge-{serial}-{index}"), strip, COLORS[1], RIMS[1], 16.0)
                .sequence(Sequence::new(ENTRY_EDGE)),
        );
    }
    view.child(light_sweep_view(
        format!("peel-annotate-entry-sweep-{serial}"),
        image_size,
        screenshot,
    ))
}

pub(crate) fn annotate_border_idle_view(
    serial: u64,
    image_size: (f32, f32),
    screenshot: (f32, f32, f32, f32),
    corner_radius: f32,
) -> El {
    let (left, top, width, height) = screenshot;
    let mut view = el()
        .key(format!("peel-annotate-border-idle-{serial}"))
        .absolute(0.0, 0.0)
        .size(image_size.0, image_size.1);
    for (layer, (color_index, delay)) in [(1usize, 0.0), (2usize, 1.2)].into_iter().enumerate() {
        for (index, strip) in edge_strips(screenshot, corner_radius, 3.0).into_iter().enumerate() {
            view = view.child(
                glow_strip(
                    format!("peel-annotate-border-{serial}-{layer}-{index}"),
                    strip,
                    COLORS[color_index].alpha(0.85),
                    RIMS[color_index],
                    22.0,
                )
                .sequence(Sequence::new(ANNOTATE_BORDER_HALO).delay(delay).repeating()),
            );
        }
    }

    let sparkle_size = 16.0;
    let sparkle_positions = [
        (left + width * 0.5 - sparkle_size * 0.5, top - sparkle_size * 0.5),
        (left + width - sparkle_size * 0.5, top + height * 0.5 - sparkle_size * 0.5),
        (left + width * 0.5 - sparkle_size * 0.5, top + height - sparkle_size * 0.5),
        (left - sparkle_size * 0.5, top + height * 0.5 - sparkle_size * 0.5),
    ];
    for (index, (x, y)) in sparkle_positions.into_iter().enumerate() {
        let color_index = if index % 2 == 0 { 1 } else { 2 };
        view = view.child(
            el().key(format!("peel-annotate-border-spark-{serial}-{index}"))
                .absolute(x, y)
                .size(sparkle_size, sparkle_size)
                .radius(sparkle_size * 0.5)
                .box_shadow(glow(RIMS[color_index].alpha(0.74), 7.0))
                .sequence(
                    Sequence::new(&ANNOTATE_BORDER_SPARK_TRACKS[index])
                        .delay(index as f64 * 0.6)
                        .repeating(),
                )
                .child(canvas(STAR_SHAPES[color_index].clone()).size(sparkle_size, sparkle_size)),
        );
    }

    view
}

fn edge_strips(rect: (f32, f32, f32, f32), corner_radius: f32, thickness: f32) -> [(f32, f32, f32, f32); 4] {
    let (left, top, width, height) = rect;
    let inset = corner_radius.max(0.0).min(width * 0.5).min(height * 0.5);
    let half = thickness * 0.5;
    [
        (left + inset, top - half, (width - inset * 2.0).max(0.1), thickness),
        (left + inset, top + height - half, (width - inset * 2.0).max(0.1), thickness),
        (left - half, top + inset, thickness, (height - inset * 2.0).max(0.1)),
        (left + width - half, top + inset, thickness, (height - inset * 2.0).max(0.1)),
    ]
}

fn glow_strip(key: String, strip: (f32, f32, f32, f32), fill: Color, rim: Color, blur: f32) -> El {
    let (x, y, width, height) = strip;
    el().key(key)
        .absolute(x, y)
        .size(width, height)
        .radius(width.min(height) * 0.5)
        .fill(fill)
        .box_shadow(glow(rim, blur))
}

pub(crate) fn copy_sweep_view(
    serial: u64,
    image_size: (f32, f32),
    screenshot: (f32, f32, f32, f32),
) -> El {
    light_sweep_view(format!("peel-copy-sweep-{serial}"), image_size, screenshot)
}

pub(crate) fn copy_pin_flash(serial: u64, number: usize, center: (f32, f32)) -> El {
    let delay = number.saturating_sub(1) as f64 * 0.24;
    let ring_size = PIN_BADGE_SIZE + 8.0;
    let star_size = 24.0;
    el().key(format!("peel-copy-pin-flash-{serial}-{number}"))
        .absolute(center.0 - ring_size * 0.5, center.1 - ring_size * 0.5)
        .size(ring_size, ring_size)
        .radius(ring_size * 0.5)
        .border(3.0, COLORS[3])
        .box_shadow(glow(RIMS[3].alpha(0.95), 18.0))
        .sequence(Sequence::new(PIN_COPY_FLASH).delay(delay))
        .child(
            el().absolute(ring_size * 0.5 - star_size * 0.5, ring_size * 0.5 - star_size * 0.5)
                .size(star_size, star_size)
                .box_shadow(glow(RIMS[3].alpha(0.9), 12.0))
                .child(canvas(STAR_SHAPES[3].clone()).size(star_size, star_size)),
        )
}

pub(crate) fn copy_button_burst(serial: u64, center: (f32, f32), scale: f32) -> El {
    let size = 144.0 * scale;
    let local_center = size * 0.5;
    let mut burst = el()
        .key(format!("peel-copy-button-burst-{serial}"))
        .absolute(center.0 - local_center, center.1 - local_center)
        .size(size, size);
    for (index, (_, _, base_size, color_index)) in PIN_SPARKS.iter().copied().enumerate() {
        let star_size = base_size * 0.85 * scale;
        burst = burst.child(
            el().key(format!("peel-copy-button-star-{serial}-{index}"))
                .absolute(local_center - star_size * 0.5, local_center - star_size * 0.5)
                .size(star_size, star_size)
                .box_shadow(glow(RIMS[color_index].alpha(0.9), star_size * 1.2))
                .sequence(Sequence::new(&PIN_SPARK_TRACKS[index]).delay(index as f64 * 0.006))
                .child(canvas(STAR_SHAPES[color_index].clone()).size(star_size, star_size)),
        );
    }
    burst
}

fn light_sweep_view(
    key: String,
    image_size: (f32, f32),
    screenshot: (f32, f32, f32, f32),
) -> El {
    const SEGMENTS: usize = 64;
    let mut sweep = el().key(key.clone()).absolute(0.0, 0.0).size(image_size.0, image_size.1);
    let segment_width = screenshot.2 / SEGMENTS as f32;
    for index in 0..SEGMENTS {
        let width = if index + 1 == SEGMENTS {
            screenshot.2 - segment_width * index as f32
        } else {
            segment_width
        };
        sweep = sweep.child(
            el().key(format!("{key}-segment-{index}"))
                .absolute(screenshot.0 + segment_width * index as f32, screenshot.1)
                .size(width, screenshot.3)
                .fill(Color { r: 0.86, g: 0.8, b: 1.0, a: 0.2 })
                .sequence(Sequence::new(LIGHT_SWEEP_SEGMENT).delay(index as f64 * 0.009)),
        );
    }
    sweep
}

fn pin_ring(
    visual_id: u64,
    serial: u64,
    ring: usize,
    color: Color,
    track: &'static [Beat],
    size: f32,
    delay: f64,
) -> El {
    el().key(format!("peel-pin-ring-{visual_id}-{serial}-{ring}"))
        .absolute(PIN_VIEW_SIZE * 0.5 - size * 0.5, PIN_VIEW_SIZE * 0.5 - size * 0.5)
        .size(size, size)
        .radius(size * 0.5)
        .border(3.0, color)
        .box_shadow(glow(color.alpha(0.95), 16.0))
        .sequence(Sequence::new(track).delay(delay))
}

fn pin_spark(visual_id: u64, serial: u64, index: usize, puff: bool, delay: f64) -> El {
    let (_, _, base_size, color_index) = PIN_SPARKS[index];
    let size = if puff { base_size * 1.38 } else { base_size * 1.2 };
    el().key(format!("peel-pin-spark-{visual_id}-{serial}-{index}-{puff}"))
        .absolute(PIN_VIEW_SIZE * 0.5 - size * 0.5, PIN_VIEW_SIZE * 0.5 - size * 0.5)
        .size(size, size)
        .box_shadow(glow(RIMS[color_index].alpha(0.9), size * 1.25))
        .sequence(Sequence::new(&PIN_SPARK_TRACKS[index]).delay(delay))
        .child(canvas(STAR_SHAPES[color_index].clone()).size(size, size))
}

fn pin_flash(visual_id: u64, serial: u64) -> El {
    let size = 38.0;
    el().key(format!("peel-pin-flash-{visual_id}-{serial}"))
        .absolute(PIN_VIEW_SIZE * 0.5 - size * 0.5, PIN_VIEW_SIZE * 0.5 - size * 0.5)
        .size(size, size)
        .box_shadow(glow(COLORS[0], 22.0))
        .sequence(Sequence::new(PIN_FLASH))
        .child(canvas(STAR_SHAPES[0].clone()).size(size, size))
}

fn pin_halo(visual_id: u64) -> El {
    let size = PIN_BADGE_SIZE + 18.0;
    el().key(format!("peel-pin-halo-{visual_id}"))
        .absolute(PIN_VIEW_SIZE * 0.5 - size * 0.5, PIN_VIEW_SIZE * 0.5 - size * 0.5)
        .size(size, size)
        .radius(size * 0.5)
        .border(2.0, RIMS[1].alpha(0.55))
        .box_shadow(glow(RIMS[1].alpha(0.36), 12.0))
        .sequence(Sequence::new(PIN_HALO).repeating())
}

fn pin_ambient_spark(visual_id: u64, index: usize) -> El {
    let (x, y) = PIN_AMBIENT_SPARK_POSITIONS[index];
    let color_index = if index == 1 { 2 } else { 1 };
    let size = 8.0;
    el().key(format!("peel-pin-ambient-spark-{visual_id}-{index}"))
        .absolute(PIN_VIEW_SIZE * 0.5 + x - size * 0.5, PIN_VIEW_SIZE * 0.5 + y - size * 0.5)
        .size(size, size)
        .box_shadow(glow(RIMS[color_index].alpha(0.7), 8.0))
        .sequence(Sequence::new(PIN_AMBIENT_SPARK_TRACKS[index]).delay(index as f64 * 0.8).repeating())
        .child(canvas(STAR_SHAPES[color_index].clone()).size(size, size))
}

fn pin_comet_trail(visual_id: u64, heading: (f32, f32)) -> El {
    let center = PIN_VIEW_SIZE * 0.5;
    let angle = heading.1.atan2(heading.0);
    let length = 48.0;
    let trail_center = (
        center - heading.0 * (PIN_BADGE_SIZE * 0.5 + length * 0.5 - 2.0),
        center - heading.1 * (PIN_BADGE_SIZE * 0.5 + length * 0.5 - 2.0),
    );
    let mut trail = el()
        .key(format!("peel-pin-drag-comet-{visual_id}"))
        .absolute(0.0, 0.0)
        .size(PIN_VIEW_SIZE, PIN_VIEW_SIZE)
        .child(
            el().absolute(trail_center.0 - length * 0.5, trail_center.1 - 2.0)
                .size(length, 4.0)
                .radius(2.0)
                .rotate(angle)
                .fill(COLORS[2])
                .box_shadow(glow(RIMS[2].alpha(0.95), 10.0)),
        );
    for index in (0..5).rev() {
        let distance = PIN_BADGE_SIZE * 0.5 + 7.0 + index as f32 * 8.0;
        let size = 16.0 - index as f32 * 1.8;
        let opacity = 1.0 - index as f32 * 0.16;
        let color_index = if index % 2 == 0 { 1 } else { 2 };
        let x = center - heading.0 * distance;
        let y = center - heading.1 * distance;
        trail = trail.child(
            el().key(format!("peel-pin-drag-comet-star-{visual_id}-{index}"))
                .absolute(x - size * 0.5, y - size * 0.5)
                .size(size, size)
                .rotate(angle)
                .opacity(opacity)
                .box_shadow(glow(RIMS[color_index].alpha(opacity), size * 0.9))
                .child(canvas(STAR_SHAPES[color_index].clone()).size(size, size)),
        );
    }
    trail
}

fn pin_badge(
    number: usize,
    visual_id: u64,
    place_serial: u64,
    previous_number: Option<usize>,
    number_serial: u64,
    interactive: bool,
) -> El {
    let mut badge = el()
        .key(format!("peel-pin-{visual_id}-{place_serial}"))
        .absolute(PIN_BADGE_ORIGIN, PIN_BADGE_ORIGIN)
        .size(PIN_BADGE_SIZE, PIN_BADGE_SIZE)
        .radius(PIN_BADGE_SIZE * 0.5)
        .fill(Color { r: 1.0, g: 0.353, b: 0.122, a: 1.0 })
        .border(3.0, Color::WHITE);
    if interactive {
        badge = badge
            .hit()
            .role("button")
            .label(format!("Pin {number}"))
            .help(format!("Drag to move or click to edit pin {number}"))
            .cursor(Cursor::Pointer);
    }
    let label = if let Some(previous_number) = previous_number {
        let old = pin_number(previous_number, visual_id, number_serial, "out")
            .sequence(Sequence::new(PIN_NUMBER_OUT));
        let new = pin_number(number, visual_id, number_serial, "in")
            .sequence(Sequence::new(PIN_NUMBER_IN));
        el().size(PIN_BADGE_SIZE, PIN_BADGE_SIZE).child(old).child(new)
    } else {
        pin_number(number, visual_id, number_serial, "current")
    };
    badge.center().child(label)
}

fn pin_number(number: usize, visual_id: u64, serial: u64, phase: &str) -> El {
    el().key(format!("peel-pin-number-{visual_id}-{serial}-{phase}"))
        .absolute(0.0, 0.0)
        .size(PIN_BADGE_SIZE, PIN_BADGE_SIZE)
        .center()
        .child(text(number.to_string()).font(TextStyle::new(16.0, 750.0)).color(Color::WHITE))
}

const COMET_MARGIN: f32 = 26.0;
const COMET_TRAVEL: f32 = 0.7;

/// Play the release routes backwards so each color retraces its path on mouse-up.
pub(crate) fn charge_view(
    frame_size: (f32, f32),
    image_origin: (f32, f32),
    image_size: (f32, f32),
    active_corner: usize,
    elapsed: f32,
) -> El {
    let phase = elapsed.rem_euclid(COMET_TRAVEL + 0.16);
    let progress = phase / COMET_TRAVEL;
    let path_length = image_size.0 + image_size.1 + 4.0 * COMET_MARGIN;
    let mut charge = el().size(frame_size.0, frame_size.1);
    for clockwise in [true, false] {
        let color_index = if clockwise { 1 } else { 2 };
        // Only draw the currently visible part of the release's 24-step trail.
        for tail in (0..=5).rev() {
            let sample = progress - tail as f32 / 24.0;
            if !(0.0..=1.0).contains(&sample) {
                continue;
            }
            let ((x, y), angle) = comet_pose(image_origin, image_size, active_corner, clockwise, 1.0 - sample);
            let fade = 1.0 - tail as f32 / 6.0;
            let size = if tail == 0 { 28.0 } else { 16.0 - tail as f32 * 1.8 };
            let width = path_length / 24.0 + 2.0;
            charge = charge.child(
                el().absolute(x - width * 0.5, y - 2.0)
                    .size(width, 4.0).radius(2.0).rotate(angle)
                    .opacity(fade)
                    .fill(COLORS[color_index])
                    .box_shadow(glow(RIMS[color_index].alpha(0.9), 7.0)),
            );
            charge = charge.child(
                el().absolute(x - size * 0.5, y - size * 0.5)
                    .size(size, size)
                    .opacity(fade)
                    .box_shadow(glow(RIMS[color_index].alpha(fade), size * 0.7))
                    .child(canvas(STAR_SHAPES[color_index].clone()).size(size, size)),
            );
        }
    }
    if phase >= COMET_TRAVEL {
        let (glint, _) = comet_pose(image_origin, image_size, active_corner, true, 0.0);
        let pulse = 1.0 - ((phase - COMET_TRAVEL) / 0.08 - 1.0).abs();
        let size = 28.0 + 12.0 * pulse;
        charge = charge.child(
            el().absolute(glint.0 - size * 0.5, glint.1 - size * 0.5).size(size, size)
                .opacity((2.0 - (phase - COMET_TRAVEL) / 0.08).clamp(0.0, 1.0))
                .box_shadow(glow(COLORS[3].alpha(0.8), 18.0))
                .child(canvas(STAR_SHAPES[3].clone()).size(size, size)),
        );
    }
    charge
}

fn comet_pose(
    image_origin: (f32, f32),
    image_size: (f32, f32),
    start_corner: usize,
    clockwise: bool,
    progress: f32,
) -> ((f32, f32), f32) {
    let (x, y) = (image_origin.0 - COMET_MARGIN, image_origin.1 - COMET_MARGIN);
    let (w, h) = (image_size.0 + COMET_MARGIN * 2.0, image_size.1 + COMET_MARGIN * 2.0);
    let corners = [(x, y), (x + w, y), (x, y + h), (x + w, y + h)];
    let start = corners[start_corner.min(3)];
    let bend = corners[next_corner(start_corner.min(3), clockwise)];
    let end = corners[start_corner.min(3) ^ 3];
    let first_length = if start.1 == bend.1 { w } else { h };
    let distance = (w + h) * progress.clamp(0.0, 1.0);
    if distance <= first_length {
        edge_pose(start, bend, distance / first_length.max(1.0))
    } else {
        edge_pose(bend, end, (distance - first_length) / ((w + h) - first_length).max(1.0))
    }
}

#[derive(Clone, Copy)]
struct Particle {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    dx: f32,
    dy: f32,
    bend: f32,
    delay: f64,
    duration: f64,
    rotation: f32,
    color: usize,
    kind: Kind,
}

#[derive(Clone, Copy)]
enum Kind {
    Star,
    Mote,
    Streak,
}

impl Particle {
    const fn star(
        x: f32, y: f32, size: f32, dx: f32, dy: f32, bend: f32,
        delay: f64, duration: f64, rotation: f32, color: usize,
    ) -> Self {
        Self { x, y, width: size, height: size, dx, dy, bend, delay, duration, rotation, color, kind: Kind::Star }
    }

    const fn mote(
        x: f32, y: f32, size: f32, dx: f32, dy: f32, bend: f32,
        delay: f64, duration: f64, rotation: f32, color: usize,
    ) -> Self {
        Self { x, y, width: size, height: size, dx, dy, bend, delay, duration, rotation, color, kind: Kind::Mote }
    }

    const fn streak(
        x: f32, y: f32, width: f32, dx: f32, dy: f32, bend: f32,
        delay: f64, duration: f64, rotation: f32, color: usize,
    ) -> Self {
        Self { x, y, width, height: 1.8, dx, dy, bend, delay, duration, rotation, color, kind: Kind::Streak }
    }
}

pub(crate) fn view(
    generation: u64,
    frame_size: (f32, f32),
    image_origin: (f32, f32),
    image_size: (f32, f32),
    release_corner: usize,
) -> El {
    let mut effect = el()
        .key(format!("peel-magic-{generation}"))
        .size(frame_size.0, frame_size.1);
    // The border pulse travels around the image perimeter.
    let (x, y) = image_origin;
    let (w, h) = image_size;
    let radius = 7.0_f32.min(w * 0.25).min(h * 0.25);
    let corners = [(x, y), (x + w, y), (x, y + h), (x + w, y + h)];
    for (side, (from, to)) in [(0, 1), (0, 2), (1, 3), (2, 3)].into_iter().enumerate() {
        let (left, top) = corners[from];
        let horizontal = top == corners[to].1;
        let length = if horizontal { w } else { h };
        let count = (length / 80.0).ceil().clamp(1.0, 8.0) as usize;
        let segment = (length - 2.0 * radius) / count as f32;
        let distance = if from == 0 { 0.0 } else { w + h - length };
        for i in 0..count {
            let offset = radius + i as f32 * segment;
            let (dx, dy, width, height) = if horizontal {
                (offset, -1.5, segment + 0.5, 3.0)
            } else {
                (-1.5, offset, 3.0, segment + 0.5)
            };
            let delay = 0.036 * ((distance + offset) / (w + h)) as f64;
            effect = effect.child(
                el().key(format!("peel-pulse-{side}-{i}"))
                    .absolute(left + dx, top + dy)
                    .size(width, height)
                    .fill(COLORS[0])
                    .box_shadow(glow(RIMS[0], 14.0))
                    .sequence(Sequence::new(PULSE).delay(delay)),
            );
        }
    }

    for (index, particle) in PARTICLES.iter().copied().enumerate() {
        let left = image_origin.0 + image_size.0 * particle.x - particle.width * 0.5;
        let top = image_origin.1 + image_size.1 * particle.y - particle.height * 0.5;
        let mut element = el()
            .key(format!("peel-spark-{index}"))
            .absolute(left, top)
            .size(particle.width, particle.height)
            .rotate(particle.rotation)
            .sequence(Sequence::new(&PARTICLE_TRACKS[index]).delay(particle.delay));
        let color = COLORS[particle.color];
        match particle.kind {
            Kind::Star => {
                element = element
                    .radius(particle.width * 0.5)
                    .box_shadow(glow(RIMS[particle.color].alpha(0.65), particle.width * 0.65))
                    .child(canvas(STAR_SHAPES[particle.color].clone()).size(particle.width, particle.height));
            }
            Kind::Mote => {
                element = element
                    .radius(particle.width * 0.5)
                    .fill(color)
                    .box_shadow(glow(color, particle.width * 1.6));
            }
            Kind::Streak => {
                element = element
                    .radius(particle.height * 0.5)
                    .fill(color)
                    .box_shadow(glow(color, particle.height * 4.0));
            }
        }
        effect = effect.child(element);
    }

    // A bounded set of short-lived points reads as one comet head with a tapered,
    // fading trail. Equal time and distance steps keep both routes moving evenly.
    let start_corner = release_corner.min(3);
    let corners = [
        (x - COMET_MARGIN, y - COMET_MARGIN),
        (x + w + COMET_MARGIN, y - COMET_MARGIN),
        (x - COMET_MARGIN, y + h + COMET_MARGIN),
        (x + w + COMET_MARGIN, y + h + COMET_MARGIN),
    ];
    let route_w = w + COMET_MARGIN * 2.0;
    let route_h = h + COMET_MARGIN * 2.0;
    let perimeter = route_w + route_h;
    if perimeter > 0.0 {
        const SAMPLES: usize = 25;
        for (route, clockwise) in [true, false].into_iter().enumerate() {
            let color_index = if clockwise { 1 } else { 2 };
            for sample in 0..SAMPLES {
                let progress = sample as f32 / (SAMPLES - 1) as f32;
                let (position, angle) = comet_pose(image_origin, image_size, start_corner, clockwise, progress);
                let size = 20.0 + progress * 8.0;
                let delay = 0.15 + progress as f64 * 0.7;
                let streak_width = perimeter / (SAMPLES - 1) as f32 + 2.0;
                let streak = el()
                    .key(format!("peel-comet-trail-{route}-{sample}"))
                    .absolute(position.0 - streak_width * 0.5, position.1 - 2.0)
                    .size(streak_width, 4.0)
                    .radius(2.0)
                    .fill(COLORS[color_index])
                    .rotate(angle)
                    .box_shadow(glow(RIMS[color_index].alpha(0.9), 7.0))
                    .sequence(Sequence::new(PULSE).delay(delay));
                let head = el()
                    .key(format!("peel-comet-star-{route}-{sample}"))
                    .absolute(position.0 - size * 0.5, position.1 - size * 0.5)
                    .size(size, size)
                    .box_shadow(glow(RIMS[color_index], size * 1.1))
                    .sequence(Sequence::new(COMET_PULSE).delay(delay))
                    .child(canvas(STAR_SHAPES[color_index].clone()).size(size, size));
                effect = effect.child(streak).child(head);
            }
        }

        let finale_corner = corners[start_corner ^ 3];
        effect = effect.child(
            el().key("peel-comet-finale")
                .absolute(finale_corner.0 - 23.0, finale_corner.1 - 23.0)
                .size(46.0, 46.0)
                .box_shadow(glow(COLORS[3], 26.0))
                .sequence(Sequence::new(FINALE).delay(0.85))
                .child(canvas(STAR_SHAPES[3].clone()).size(46.0, 46.0)),
        );
        for (index, (dx, dy, size)) in [(-24.0, -12.0, 7.0), (23.0, -19.0, 6.0), (14.0, 25.0, 5.0), (-21.0, 18.0, 5.5)]
            .into_iter()
            .enumerate()
        {
            effect = effect.child(
                el().key(format!("peel-comet-satellite-{index}"))
                    .absolute(finale_corner.0 + dx - size * 0.5, finale_corner.1 + dy - size * 0.5)
                    .size(size, size)
                    .radius(size * 0.5)
                    .fill(Color::WHITE)
                    .box_shadow(glow(COLORS[3], 8.0))
                    .sequence(Sequence::new(FINALE).delay(0.87 + index as f64 * 0.02)),
            );
        }
    }
    effect
}

fn next_corner(corner: usize, clockwise: bool) -> usize {
    match (corner, clockwise) {
        (0, true) => 1,
        (1, true) => 3,
        (3, true) => 2,
        (2, true) => 0,
        (0, false) => 2,
        (2, false) => 3,
        (3, false) => 1,
        _ => 0,
    }
}

fn edge_pose(from: (f32, f32), to: (f32, f32), progress: f32) -> ((f32, f32), f32) {
    let progress = progress.clamp(0.0, 1.0);
    let position = (
        from.0 + (to.0 - from.0) * progress,
        from.1 + (to.1 - from.1) * progress,
    );
    let angle = if from.0 == to.0 {
        if to.1 >= from.1 { std::f32::consts::FRAC_PI_2 } else { -std::f32::consts::FRAC_PI_2 }
    } else if to.0 >= from.0 {
        0.0
    } else {
        std::f32::consts::PI
    };
    (position, angle)
}

const fn glow(color: Color, blur: f32) -> Shadow {
    Shadow { x: 0.0, y: 0.0, blur, spread: 0.0, color, inset: false }
}
