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

/// Encodes an image as an 8-bit indexed PNG with `palette` (as Aseprite does for indexed
/// sprites). Transparent pixels use `transparent_index`; other pixels use the matching palette
/// entry, or the nearest one if the image contains colors outside the palette.
pub fn encode_png_indexed(
    img: &RgbaImage,
    palette: &[hs_core::Rgba],
    transparent_index: u8,
) -> Result<Vec<u8>, ExportError> {
    if palette.is_empty() || palette.len() > 256 {
        return Err(ExportError::Png(
            "indexed PNG needs 1–256 palette colors".into(),
        ));
    }
    let ti = (transparent_index as usize).min(palette.len() - 1) as u8;
    let mut cache = std::collections::HashMap::new();
    let mut indices = Vec::with_capacity(img.width as usize * img.height as usize);
    for px in img.data.as_chunks::<4>().0 {
        let c = hs_core::Rgba::new(px[0], px[1], px[2], px[3]);
        let idx = if c.a == 0 {
            ti
        } else {
            *cache
                .entry(c)
                .or_insert_with(|| hs_core::nearest_index(palette, c, Some(ti)))
        };
        indices.push(idx);
    }
    let mut plte = Vec::with_capacity(palette.len() * 3);
    let mut trns = Vec::with_capacity(palette.len());
    for (i, c) in palette.iter().enumerate() {
        plte.extend([c.r, c.g, c.b]);
        trns.push(if i as u8 == ti { 0 } else { c.a });
    }
    while trns.last() == Some(&255) {
        trns.pop();
    }
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, img.width, img.height);
        enc.set_color(png::ColorType::Indexed);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_palette(plte);
        if !trns.is_empty() {
            enc.set_trns(trns);
        }
        let mut writer = enc
            .write_header()
            .map_err(|e| ExportError::Png(e.to_string()))?;
        writer
            .write_image_data(&indices)
            .map_err(|e| ExportError::Png(e.to_string()))?;
    }
    Ok(out)
}

/// Writes PNG bytes to a path, creating parent directories.
pub fn write_bytes(bytes: &[u8], path: &Path) -> Result<(), ExportError> {
    let io_err = |source| ExportError::Io {
        path: path.to_path_buf(),
        source,
    };
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(io_err)?;
    }
    std::fs::write(path, bytes).map_err(io_err)
}

/// Colors of a palette image: the PLTE of an indexed PNG, or the distinct colors of any
/// other PNG in reading order (at most 256).
pub fn palette_from_png(bytes: &[u8]) -> Result<Vec<hs_core::Rgba>, ExportError> {
    let dec = png::Decoder::new(std::io::Cursor::new(bytes));
    let reader = dec
        .read_info()
        .map_err(|e| ExportError::Png(e.to_string()))?;
    let info = reader.info();
    if info.color_type == png::ColorType::Indexed
        && let Some(plte) = &info.palette
    {
        let trns = info.trns.as_deref().unwrap_or(&[]);
        return Ok(plte
            .as_chunks::<3>()
            .0
            .iter()
            .enumerate()
            .map(|(i, c)| hs_core::Rgba::new(c[0], c[1], c[2], trns.get(i).copied().unwrap_or(255)))
            .collect());
    }
    let img = read_png(bytes)?;
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for y in 0..img.height {
        for x in 0..img.width {
            let c = img.get(x, y);
            if c.a > 0 && seen.insert(c) {
                out.push(c);
                if out.len() > 256 {
                    return Err(ExportError::Png(
                        "palette image has more than 256 colors".into(),
                    ));
                }
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod indexed_tests {
    use hs_core::Rgba;

    use super::*;

    #[test]
    fn indexed_png_round_trip() {
        let pal = [
            Rgba::new(0, 0, 0, 255),
            Rgba::new(255, 0, 0, 255),
            Rgba::new(0, 0, 255, 128),
        ];
        let mut img = RgbaImage::new(3, 1);
        img.put(1, 0, pal[1]);
        img.put(2, 0, pal[2]);
        let bytes = encode_png_indexed(&img, &pal, 0).unwrap();
        assert_eq!(read_png(&bytes).unwrap(), img);
        assert_eq!(palette_from_png(&bytes).unwrap()[1], pal[1]);
    }
}
