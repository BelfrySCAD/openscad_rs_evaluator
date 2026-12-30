//! The height files of surface(): an image, or a grid of numbers as text.

use crate::import_text::*;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader};
use std::io::Cursor;
use std::path::Path;

/// Heights row by row, from y = 0 up.
#[derive(Debug, Default)]
pub struct SurfaceData {
    pub heights: Vec<f64>,
    pub rows: usize,
    pub cols: usize,
    pub min: f64,
    pub warnings: Vec<String>,
}

/// An image other than PNG, which OpenSCAD does not read: named as one and beginning as one, since
/// OpenSCAD reads a text grid under any name.
fn is_other_image(path: &str, bytes: &[u8]) -> bool {
    if ![&b"\xff\xd8\xff"[..], b"BM", b"GIF8"].iter().any(|start| bytes.starts_with(start)) {
        return false;
    }
    let extension = Path::new(path).extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    ["jpg", "jpeg", "bmp", "gif"].contains(&extension.as_str())
}
/// Asked before anything of that size is made.
fn too_many_heights(path: &str, rows: usize, cols: usize) -> Result<(), String> {
    if rows.checked_mul(cols).is_none_or(|n| n > MAX_IMPORT_ELEMENTS) {
        return Err(format!("The file '{path}' has more than {MAX_IMPORT_ELEMENTS} heights."));
    }
    Ok(())
}

/// Heights from 0 to 100 by how bright the pixel is; below 0 with `invert`. The last row is y = 0.
fn read_image(path: &str, bytes: &[u8], invert: bool) -> Result<SurfaceData, String> {
    let bad = || format!("Can't read PNG image '{path}'");
    let format = image::guess_format(bytes).map_err(|_| bad())?;
    let mut decoder = ImageReader::with_format(Cursor::new(bytes), format).into_decoder().map_err(|_| bad())?;
    let (cols, rows) = decoder.dimensions();
    if rows.max(cols) > 1 << 24 || rows.min(cols) == 0 {
        return Err(bad());
    }
    let (rows, cols) = (rows as usize, cols as usize);
    too_many_heights(path, rows, cols)?;
    decoder.set_limits(image::Limits::default()).map_err(|_| bad())?;
    let mut picture = DynamicImage::from_decoder(decoder).map_err(|_| bad())?;
    if format == ImageFormat::Gif {
        // What a GIF leaves open is black. Other formats keep the color under a transparent pixel.
        let mut rgba = picture.into_rgba8();
        rgba.pixels_mut().filter(|p| p.0[3] == 0).for_each(|p| p.0 = [0; 4]);
        picture = rgba.into();
    }
    let picture = picture.into_rgb16();
    let mut out = SurfaceData { rows, cols, min: 200.0, ..Default::default() };
    out.heights.reserve(rows * cols);
    for row in picture.as_raw().chunks_exact(3 * cols).rev() {
        for p in row.chunks_exact(3) {
            let brightness = 0.2126 * f64::from(p[0]) + 0.7152 * f64::from(p[1]) + 0.0722 * f64::from(p[2]);
            let z = 100.0 / 65535.0 * brightness;
            let z = if invert { -z } else { z };
            out.min = out.min.min(z);
            out.heights.push(z);
        }
    }
    Ok(out)
}

/// Lines of numbers, the first one at y = 0. Empty lines and those that begin with "#" are
/// skipped, and a short line is filled up with 0.
fn read_grid(path: &str, text: &str) -> Result<SurfaceData, String> {
    let mut grid = vec![];
    let mut min = 1.0f64;
    for line in text.split_inclusive('\n') {
        if words(line).next().is_none_or(|w| w.starts_with('#')) {
            continue;
        }
        let mut row = vec![];
        for word in words(line) {
            let Some(n) = parse_number(word) else {
                if !line.ends_with('\n') {
                    return Ok(SurfaceData::default()); // OpenSCAD says nothing about a bad last line
                }
                return Err(format!(
                    "Illegal value in '{path}': bad lexical cast: source type value could not be interpreted as target"
                ));
            };
            min = min.min(n);
            row.push(n);
        }
        grid.push(row);
    }
    let (rows, cols) = (grid.len(), grid.iter().map(Vec::len).max().unwrap_or(0));
    too_many_heights(path, rows, cols)?;
    grid.iter_mut().for_each(|row| row.resize(cols, 0.0));
    Ok(SurfaceData { heights: grid.concat(), rows, cols, min, warnings: vec![] })
}

/// A file that cannot be read gives no heights and a warning.
pub fn load_surface(path: &str, invert: bool) -> SurfaceData {
    let bytes = Path::new(path).is_file().then(|| std::fs::read(path).ok()).flatten();
    let result = match bytes {
        None => Err(format!("The file '{path}' couldn't be opened.")),
        Some(bytes) if bytes.starts_with(b"\x89PNG\r\n\x1a\n") || is_other_image(path, &bytes) => {
            read_image(path, &bytes, invert)
        }
        Some(bytes) => read_grid(path, &to_text(bytes)),
    };
    result.unwrap_or_else(|warning| SurfaceData { warnings: vec![warning], ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_of_a_size_that_cannot_be_is_refused() {
        // 2^25 x 1 pixels, by its header.
        let wide = b"\x89PNG\x0d\x0a\x1a\x0a\x00\x00\x00\x0dIHDR\x02\x00\x00\x00\x00\x00\x00\x01\x08\x00\x00\x00\x00\xb5\xe0E \x00\x00\x00\x00IDAT5\xaf\x06\x1e\x00\x00\x00\x00IEND\xaeB`\x82";
        let empty = b"GIF89a\x00\x00\x00\x00\x00\x00\x00;";
        for bytes in [&wide[..], empty] {
            assert_eq!(read_image("a", bytes, false).err().unwrap(), "Can't read PNG image 'a'");
        }
    }
}
