//! JPEG output. JPEG has no alpha: pixels are composited over black, so fully transparent
//! pixels become black. This has not been compared with Aseprite's JPEG export.

use std::path::Path;

use hs_render::RgbaImage;

use crate::ExportError;

/// Default quality (0–100).
pub const JPEG_QUALITY: u8 = 90;

/// Encodes an image as baseline JPEG.
pub fn encode_jpeg(img: &RgbaImage, quality: u8) -> Result<Vec<u8>, ExportError> {
    let (w, h) = (
        u16::try_from(img.width).map_err(|_| ExportError::Jpeg("image wider than 65535".into()))?,
        u16::try_from(img.height)
            .map_err(|_| ExportError::Jpeg("image taller than 65535".into()))?,
    );
    let rgb: Vec<u8> = img
        .data
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| {
            let a = p[3] as u32;
            [0, 1, 2].map(|i| ((p[i] as u32 * a + 127) / 255) as u8)
        })
        .collect();
    let mut out = Vec::new();
    jpeg_encoder::Encoder::new(&mut out, quality.clamp(1, 100))
        .encode(&rgb, w, h, jpeg_encoder::ColorType::Rgb)
        .map_err(|e| ExportError::Jpeg(e.to_string()))?;
    Ok(out)
}

/// Writes an image as JPEG, creating parent directories as needed.
pub fn write_jpeg(img: &RgbaImage, path: &Path) -> Result<(), ExportError> {
    let bytes = encode_jpeg(img, JPEG_QUALITY)?;
    crate::write_bytes(&bytes, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_a_jpeg_header() {
        let mut img = RgbaImage::new(3, 2);
        img.data[..4].copy_from_slice(&[255, 0, 0, 255]);
        let bytes = encode_jpeg(&img, 90).unwrap();
        assert_eq!(&bytes[..2], &[0xff, 0xd8]);
        assert_eq!(&bytes[bytes.len() - 2..], &[0xff, 0xd9]);
    }
}
