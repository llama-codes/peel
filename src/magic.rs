use std::sync::LazyLock;

use rune::{Beat, Color, Easing, El, LineCap, Sequence, Shadow, Shape, canvas, el};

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
