//! Animated GIF export.

use std::path::Path;

use hs_render::RgbaImage;

use crate::ExportError;

/// Writes frames (all the same size) with per-frame durations in milliseconds as a looping GIF.
///
/// Colors are reduced to 256 per frame when needed; pixels with alpha below 128 become
/// transparent (GIF has 1-bit transparency).
pub fn write_gif(frames: &[(RgbaImage, u32)], path: &Path) -> Result<(), ExportError> {
    let io_err = |source| ExportError::Io {
        path: path.to_path_buf(),
        source,
    };
    let Some((first, _)) = frames.first() else {
        return Err(ExportError::Png("no frames to write".into()));
    };
    let (w, h) = (
        u16::try_from(first.width).map_err(|_| ExportError::Png("GIF too wide".into()))?,
        u16::try_from(first.height).map_err(|_| ExportError::Png("GIF too tall".into()))?,
    );
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(io_err)?;
    }
    let file = std::fs::File::create(path).map_err(io_err)?;
    let mut enc = gif::Encoder::new(std::io::BufWriter::new(file), w, h, &[])
        .map_err(|e| ExportError::Png(e.to_string()))?;
    enc.set_repeat(gif::Repeat::Infinite)
        .map_err(|e| ExportError::Png(e.to_string()))?;
    for (img, duration) in frames {
        let mut rgba = img.data.clone();
        for px in rgba.chunks_mut(4) {
            if px[3] < 128 {
                px.copy_from_slice(&[0, 0, 0, 0]);
            } else {
                px[3] = 255;
            }
        }
        let mut frame = gif::Frame::from_rgba_speed(w, h, &mut rgba, 10);
        frame.delay = ((*duration as f64) / 10.0).round().max(1.0) as u16;
        frame.dispose = gif::DisposalMethod::Background;
        enc.write_frame(&frame)
            .map_err(|e| ExportError::Png(e.to_string()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use hs_core::Rgba;

    use super::*;

    #[test]
    fn writes_a_decodable_gif() {
        let mut a = RgbaImage::new(3, 2);
        a.put(0, 0, Rgba::new(255, 0, 0, 255));
        let mut b = RgbaImage::new(3, 2);
        b.put(2, 1, Rgba::new(0, 0, 255, 255));
        let path = std::env::temp_dir().join(format!("hs-gif-{}.gif", std::process::id()));
        write_gif(&[(a, 100), (b, 250)], &path).unwrap();

        let mut opts = gif::DecodeOptions::new();
        opts.set_color_output(gif::ColorOutput::RGBA);
        let mut dec = opts.read_info(std::fs::File::open(&path).unwrap()).unwrap();
        let f1 = dec.read_next_frame().unwrap().unwrap().clone();
        assert_eq!(f1.delay, 10);
        assert_eq!(&f1.buffer[0..4], &[255, 0, 0, 255]);
        assert_eq!(f1.buffer[7], 0, "transparent pixel");
        let f2 = dec.read_next_frame().unwrap().unwrap();
        assert_eq!(f2.delay, 25);
        let _ = std::fs::remove_file(path);
    }
}
