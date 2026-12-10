use std::path::Path;

use hs_render::RgbaImage;

use crate::ExportError;

/// Encodes an image as an 8-bit RGBA PNG.
pub fn encode_png(img: &RgbaImage) -> Result<Vec<u8>, ExportError> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, img.width, img.height);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc
            .write_header()
            .map_err(|e| ExportError::Png(e.to_string()))?;
        writer
            .write_image_data(&img.data)
            .map_err(|e| ExportError::Png(e.to_string()))?;
    }
    Ok(out)
}

/// Writes an image as PNG, creating parent directories as needed.
pub fn write_png(img: &RgbaImage, path: &Path) -> Result<(), ExportError> {
    let io_err = |source| ExportError::Io {
        path: path.to_path_buf(),
        source,
    };
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(io_err)?;
    }
    let bytes = encode_png(img)?;
    std::fs::write(path, bytes).map_err(io_err)
}

/// Decodes a PNG into RGBA8 (used by tests and golden comparisons).
pub fn read_png(bytes: &[u8]) -> Result<RgbaImage, ExportError> {
    let mut dec = png::Decoder::new(std::io::Cursor::new(bytes));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::ALPHA);
    let mut reader = dec
        .read_info()
        .map_err(|e| ExportError::Png(e.to_string()))?;
    let size = reader
        .output_buffer_size()
        .ok_or_else(|| ExportError::Png("image too large".into()))?;
    let mut buf = vec![0; size];
    let info = reader
        .next_frame(&mut buf)
        .map_err(|e| ExportError::Png(e.to_string()))?;
    buf.truncate(info.buffer_size());
    let (w, h) = (info.width, info.height);
    let data = match info.color_type {
        png::ColorType::Rgba => buf,
        png::ColorType::GrayscaleAlpha => buf
            .as_chunks::<2>()
            .0
            .iter()
            .flat_map(|&[v, a]| [v, v, v, a])
            .collect(),
        png::ColorType::Rgb => buf
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|&[r, g, b]| [r, g, b, 255])
            .collect(),
        png::ColorType::Grayscale => buf.iter().flat_map(|&v| [v, v, v, 255]).collect(),
        other => {
            return Err(ExportError::Png(format!(
                "unsupported PNG color type {other:?}"
            )));
        }
    };
    Ok(RgbaImage {
        width: w,
        height: h,
        data,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn png_round_trip() {
        let mut img = RgbaImage::new(3, 2);
        img.put(1, 1, hs_core::Rgba::new(1, 2, 3, 4));
        let back = read_png(&encode_png(&img).unwrap()).unwrap();
        assert_eq!(back, img);
    }
}

/// Writes frames (all the same size) with per-frame durations in milliseconds as a looping
/// animated PNG (APNG). Unlike GIF, colors and alpha are kept exactly.
pub fn write_apng(frames: &[(RgbaImage, u32)], path: &Path) -> Result<(), ExportError> {
    let io_err = |source| ExportError::Io {
        path: path.to_path_buf(),
        source,
    };
    let png_err = |e: png::EncodingError| ExportError::Png(e.to_string());
    let Some((first, _)) = frames.first() else {
        return Err(ExportError::Png("no frames to write".into()));
    };
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(io_err)?;
    }
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, first.width, first.height);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_animated(frames.len() as u32, 0).map_err(png_err)?;
        let mut writer = enc.write_header().map_err(png_err)?;
        for (img, duration) in frames {
            let ms = u16::try_from(*duration).unwrap_or(u16::MAX);
            writer.set_frame_delay(ms, 1000).map_err(png_err)?;
            writer.write_image_data(&img.data).map_err(png_err)?;
        }
        writer.finish().map_err(png_err)?;
    }
    std::fs::write(path, out).map_err(io_err)
}

#[cfg(test)]
mod apng_tests {
    use super::*;

    #[test]
    fn apng_has_all_frames() {
        let a = RgbaImage::new(2, 2);
        let mut b = RgbaImage::new(2, 2);
        b.put(1, 1, hs_core::Rgba::new(1, 2, 3, 200));
        let path = std::env::temp_dir().join(format!("hs-apng-{}.png", std::process::id()));
        write_apng(&[(a, 100), (b, 50)], &path).unwrap();
        let dec = png::Decoder::new(std::io::Cursor::new(std::fs::read(&path).unwrap()));
        let reader = dec.read_info().unwrap();
        let ctl = reader.info().animation_control.unwrap();
        assert_eq!(ctl.num_frames, 2);
        let _ = std::fs::remove_file(path);
    }
}
