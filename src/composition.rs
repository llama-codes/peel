#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Background {
    Original,
    Aurora,
    Midnight,
    Cream,
    Peach,
    Mint,
    Transparent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AspectRatio {
    Original,
    Square,
    Landscape,
    Portrait,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Settings {
    pub background: Background,
    pub padding: u32,
    pub corners: u32,
    pub shadow: u32,
    pub aspect: AspectRatio,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            background: Background::Original,
            padding: 0,
            corners: 0,
            shadow: 0,
            aspect: AspectRatio::Original,
        }
    }
}

pub(crate) struct ComposedPixels {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

const MAX_SIDE: u64 = 16_384;
const MAX_PIXELS: u64 = 32 * 1024 * 1024;

pub(crate) fn compose(
    source_width: u32,
    source_height: u32,
    source: &[u8],
    settings: Settings,
) -> Result<ComposedPixels, String> {
    let source_bytes = (source_width as usize)
        .checked_mul(source_height as usize)
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or_else(|| "Screenshot dimensions are too large".to_owned())?;
    if source_width == 0 || source_height == 0 || source.len() != source_bytes {
        return Err("Screenshot pixels do not match their dimensions".into());
    }

    if settings == Settings::default() {
        return Ok(ComposedPixels {
            width: source_width,
            height: source_height,
            rgba: source.to_vec(),
        });
    }

    let full_dims = canvas_dimensions(
        source_width as u64,
        source_height as u64,
        settings.padding as u64,
        shadow_extent(settings.shadow as u64),
        settings.aspect,
    )?;
    let full_pixels = full_dims.0.checked_mul(full_dims.1).ok_or("Composition is too large")?;
    let mut scale = 1.0f64;
    if full_dims.0 > MAX_SIDE || full_dims.1 > MAX_SIDE || full_pixels > MAX_PIXELS {
        scale = (MAX_SIDE as f64 / full_dims.0 as f64)
            .min(MAX_SIDE as f64 / full_dims.1 as f64)
            .min((MAX_PIXELS as f64 / full_pixels as f64).sqrt())
            .min(1.0);
    }

    let image_width = ((source_width as f64 * scale).round() as u64).max(1);
    let image_height = ((source_height as f64 * scale).round() as u64).max(1);
    let padding = (settings.padding as f64 * scale).round() as u64;
    let shadow = (settings.shadow as f64 * scale).round() as u64;
    let extent = shadow_extent(shadow);
    let (width, height) = canvas_dimensions(image_width, image_height, padding, extent, settings.aspect)?;
    let pixel_count = width.checked_mul(height).ok_or("Composition is too large")?;
    if width > MAX_SIDE || height > MAX_SIDE || pixel_count > MAX_PIXELS {
        return Err("The composition is too large to render safely".into());
    }
    let byte_count = usize::try_from(pixel_count.checked_mul(4).ok_or("Composition is too large")?)
        .map_err(|_| "Composition is too large")?;
    let mut rgba = Vec::new();
    rgba.try_reserve_exact(byte_count)
        .map_err(|_| "Not enough memory to render this composition")?;
    rgba.resize(byte_count, 0);

    let image_left = (width - image_width) / 2;
    let image_top = (height - image_height) / 2;
    let corner_radius = (settings.corners as f64 * scale)
        .round()
        .min(image_width.min(image_height) as f64 * 0.5);
    let sigma = shadow as f64;
    let source_step_x = source_width as f64 / image_width as f64;
    let source_step_y = source_height as f64 / image_height as f64;

    for y in 0..height {
        let v = (y as f64 + 0.5) / height as f64;
        for x in 0..width {
            // A native-size opaque capture hides the background across its interior.
            let offset = ((y * width + x) * 4) as usize;
            if scale == 1.0 && x >= image_left && y >= image_top {
                let ix = x - image_left;
                let iy = y - image_top;
                let r = corner_radius.ceil() as u64;
                if ix < image_width && iy < image_height
                    && ((ix >= r && ix < image_width - r) || (iy >= r && iy < image_height - r))
                {
                    let src = ((iy * image_width + ix) * 4) as usize;
                    rgba[offset..offset + 4].copy_from_slice(&source[src..src + 4]);
                    continue;
                }
            }
            let u = (x as f64 + 0.5) / width as f64;
            let mut pixel = background_pixel(settings.background, u, v);

            if sigma > 0.0 {
                let distance = rounded_rect_distance(
                    x as f64 + 0.5 - image_left as f64,
                    y as f64 + 0.5 - image_top as f64,
                    image_width as f64,
                    image_height as f64,
                    corner_radius,
                );
                if distance > 0.0 && distance <= extent as f64 {
                    let alpha = (0.34 * (-(distance * distance) / (2.0 * sigma * sigma)).exp()) as f32;
                    blend(&mut pixel, [9, 8, 18, 255], alpha);
                }
            }

            let image_x = x as i64 - image_left as i64;
            let image_y = y as i64 - image_top as i64;
            if image_x >= 0 && image_x < image_width as i64 && image_y >= 0 && image_y < image_height as i64 {
                let coverage = rounded_rect_coverage(
                    image_x as f64 + 0.5,
                    image_y as f64 + 0.5,
                    image_width as f64,
                    image_height as f64,
                    corner_radius,
                );
                if coverage > 0.0 {
                    let sample = sample_bilinear(
                        source,
                        source_width,
                        source_height,
                        (image_x as f64 + 0.5) * source_step_x - 0.5,
                        (image_y as f64 + 0.5) * source_step_y - 0.5,
                    );
                    blend(&mut pixel, sample, coverage as f32 * sample[3] as f32 / 255.0);
                }
            }

            rgba[offset..offset + 4].copy_from_slice(&pixel);
        }
    }

    Ok(ComposedPixels {
        width: width as u32,
        height: height as u32,
        rgba,
    })
}

fn canvas_dimensions(
    image_width: u64,
    image_height: u64,
    padding: u64,
    shadow: u64,
    aspect: AspectRatio,
) -> Result<(u64, u64), String> {
    let inset = padding.checked_add(shadow).ok_or("Composition is too large")?;
    let required_width = image_width
        .checked_add(inset.checked_mul(2).ok_or("Composition is too large")?)
        .ok_or("Composition is too large")?;
    let required_height = image_height
        .checked_add(inset.checked_mul(2).ok_or("Composition is too large")?)
        .ok_or("Composition is too large")?;
    let ratio = match aspect {
        AspectRatio::Original => image_width as f64 / image_height as f64,
        AspectRatio::Square => 1.0,
        AspectRatio::Landscape => 16.0 / 9.0,
        AspectRatio::Portrait => 4.0 / 5.0,
    };
    let width_ratio = required_width as f64 / required_height as f64;
    if width_ratio > ratio {
        let width = required_width;
        let height = (width as f64 / ratio).ceil() as u64;
        Ok((width, height.max(required_height)))
    } else {
        let height = required_height;
        let width = (height as f64 * ratio).ceil() as u64;
        Ok((width.max(required_width), height))
    }
}

fn shadow_extent(shadow: u64) -> u64 {
    shadow.saturating_mul(3)
}

fn background_pixel(background: Background, u: f64, v: f64) -> [u8; 4] {
    match background {
        Background::Original | Background::Transparent => [0, 0, 0, 0],
        Background::Aurora => mesh(
            [31.0, 23.0, 64.0],
            &[
                (0.20, 0.24, [154.0, 77.0, 232.0], 0.34),
                (0.78, 0.33, [240.0, 87.0, 176.0], 0.30),
                (0.55, 0.82, [70.0, 104.0, 234.0], 0.34),
            ],
            u,
            v,
        ),
        Background::Midnight => mesh(
            [10.0, 18.0, 42.0],
            &[
                (0.76, 0.22, [55.0, 95.0, 179.0], 0.28),
                (0.24, 0.78, [42.0, 57.0, 129.0], 0.18),
            ],
            u,
            v,
        ),
        Background::Cream => mesh(
            [250.0, 244.0, 227.0],
            &[
                (0.15, 0.18, [255.0, 255.0, 247.0], 0.42),
                (0.84, 0.82, [239.0, 222.0, 197.0], 0.28),
            ],
            u,
            v,
        ),
        Background::Peach => mesh(
            [251.0, 154.0, 117.0],
            &[
                (0.18, 0.20, [255.0, 211.0, 158.0], 0.48),
                (0.82, 0.78, [232.0, 91.0, 106.0], 0.36),
            ],
            u,
            v,
        ),
        Background::Mint => mesh(
            [190.0, 231.0, 214.0],
            &[
                (0.20, 0.18, [223.0, 248.0, 226.0], 0.42),
                (0.83, 0.76, [75.0, 176.0, 166.0], 0.34),
            ],
            u,
            v,
        ),
    }
}

fn mesh(base: [f64; 3], blobs: &[(f64, f64, [f64; 3], f64)], u: f64, v: f64) -> [u8; 4] {
    let mut color = base;
    for (cx, cy, blob, strength) in blobs {
        let dx = (u - cx) * 1.2;
        let dy = (v - cy) * 1.2;
        let weight = (-(dx * dx + dy * dy) * 3.0).exp() * strength;
        for channel in 0..3 {
            color[channel] = color[channel] * (1.0 - weight) + blob[channel] * weight;
        }
    }
    let edge = ((u - 0.5).abs() + (v - 0.5).abs()) * 0.035;
    for channel in &mut color {
        *channel = (*channel * (1.0 - edge)).clamp(0.0, 255.0);
    }
    [color[0] as u8, color[1] as u8, color[2] as u8, 255]
}

fn rounded_rect_coverage(x: f64, y: f64, width: f64, height: f64, radius: f64) -> f64 {
    if radius <= 0.0 {
        return 1.0;
    }
    (0.5 - rounded_rect_distance(x, y, width, height, radius)).clamp(0.0, 1.0)
}

fn rounded_rect_distance(x: f64, y: f64, width: f64, height: f64, radius: f64) -> f64 {
    let qx = (x - width * 0.5).abs() - (width * 0.5 - radius);
    let qy = (y - height * 0.5).abs() - (height * 0.5 - radius);
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - radius
}

fn blend(destination: &mut [u8; 4], source: [u8; 4], source_alpha: f32) {
    let source_alpha = source_alpha.clamp(0.0, 1.0);
    if source_alpha <= 0.0 {
        return;
    }
    let destination_alpha = destination[3] as f32 / 255.0;
    let output_alpha = source_alpha + destination_alpha * (1.0 - source_alpha);
    if output_alpha <= 0.0 {
        return;
    }
    for channel in 0..3 {
        let source_channel = source[channel] as f32 / 255.0;
        let destination_channel = destination[channel] as f32 / 255.0;
        let output = (source_channel * source_alpha
            + destination_channel * destination_alpha * (1.0 - source_alpha))
            / output_alpha;
        destination[channel] = (output * 255.0).round().clamp(0.0, 255.0) as u8;
    }
    destination[3] = (output_alpha * 255.0).round().clamp(0.0, 255.0) as u8;
}

fn sample_bilinear(source: &[u8], width: u32, height: u32, x: f64, y: f64) -> [u8; 4] {
    let x = x.clamp(0.0, width.saturating_sub(1) as f64);
    let y = y.clamp(0.0, height.saturating_sub(1) as f64);
    let x0 = x.floor() as u32;
    let y0 = y.floor() as u32;
    let x1 = (x0 + 1).min(width - 1);
    let y1 = (y0 + 1).min(height - 1);
    let fx = (x - x0 as f64) as f32;
    let fy = (y - y0 as f64) as f32;
    let mut out = [0u8; 4];
    for channel in 0..4 {
        let at = |px: u32, py: u32| source[((py as usize * width as usize + px as usize) * 4) + channel] as f32;
        let top = at(x0, y0) * (1.0 - fx) + at(x1, y0) * fx;
        let bottom = at(x0, y1) * (1.0 - fx) + at(x1, y1) * fx;
        out[channel] = (top * (1.0 - fy) + bottom * fy).round().clamp(0.0, 255.0) as u8;
    }
    out
}
