use std::sync::Arc;

use rune::{FramePixels, Pixels};

use crate::native;

pub fn save_png(image: &Pixels) -> Result<bool, String> {
    let Some(path) = native::save_png_path()? else {
        return Ok(false);
    };

    let png = image
        .with_rgba(|width, height, rgba| {
            FramePixels {
                width,
                height,
                scale: 1.0,
                rgba: Arc::from(rgba),
            }
            .to_png()
        })
        .flatten()
        .ok_or_else(|| "Composition pixels could not be encoded as PNG".to_owned())?;

    std::fs::write(&path, png)
        .map_err(|error| format!("Could not write {}: {error}", path.display()))?;
    Ok(true)
}
