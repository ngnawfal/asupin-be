//! Upload validation and metadata stripping.

use crate::error::VisionError;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader};
use std::io::Cursor;

/// Maximum accepted raw upload size.
pub const MAX_BYTES: usize = 5 * 1024 * 1024;
/// Maximum accepted width/height in pixels.
pub const MAX_SIDE: u32 = 8000;
const JPEG_QUALITY: u8 = 85;

/// An upload that was validated, decoded and re-encoded without metadata.
#[derive(Debug, Clone)]
pub struct SanitizedImage {
    /// Re-encoded JPEG (no EXIF/GPS).
    pub jpeg: Vec<u8>,
    pub image: DynamicImage,
    pub width: u32,
    pub height: u32,
}

/// Detect JPEG/PNG/WebP from magic bytes.
pub fn sniff_format(bytes: &[u8]) -> Option<ImageFormat> {
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some(ImageFormat::Jpeg)
    } else if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        Some(ImageFormat::Png)
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some(ImageFormat::WebP)
    } else {
        None
    }
}

/// Validate, decode (honouring EXIF orientation) and re-encode as JPEG,
/// which drops all metadata.
pub fn sanitize(bytes: &[u8]) -> Result<SanitizedImage, VisionError> {
    if bytes.len() > MAX_BYTES {
        return Err(VisionError::TooLarge);
    }
    let format = sniff_format(bytes).ok_or(VisionError::UnsupportedFormat)?;
    let mut reader = ImageReader::new(Cursor::new(bytes));
    reader.set_format(format);
    let mut decoder = reader
        .into_decoder()
        .map_err(|e| VisionError::Decode(e.to_string()))?;
    let (w, h) = decoder.dimensions();
    if w > MAX_SIDE || h > MAX_SIDE {
        return Err(VisionError::TooLarge);
    }
    let orientation = decoder.orientation().ok();
    let mut image =
        DynamicImage::from_decoder(decoder).map_err(|e| VisionError::Decode(e.to_string()))?;
    if let Some(o) = orientation {
        image.apply_orientation(o);
    }
    // JPEG has no alpha channel.
    let image = DynamicImage::ImageRgb8(image.to_rgb8());
    let mut jpeg = Vec::new();
    image
        .write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(
            &mut jpeg,
            JPEG_QUALITY,
        ))
        .map_err(|e| VisionError::Decode(e.to_string()))?;
    Ok(SanitizedImage {
        width: image.width(),
        height: image.height(),
        jpeg,
        image,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png_bytes(w: u32, h: u32) -> Vec<u8> {
        let img =
            DynamicImage::ImageRgb8(image::RgbImage::from_pixel(w, h, image::Rgb([10, 200, 30])));
        let mut out = Vec::new();
        img.write_to(&mut Cursor::new(&mut out), ImageFormat::Png)
            .unwrap();
        out
    }

    #[test]
    fn sniffs_formats() {
        assert_eq!(
            sniff_format(&[0xFF, 0xD8, 0xFF, 0xE0]),
            Some(ImageFormat::Jpeg)
        );
        assert_eq!(sniff_format(&png_bytes(2, 2)), Some(ImageFormat::Png));
        assert_eq!(
            sniff_format(b"RIFF\0\0\0\0WEBPVP8 "),
            Some(ImageFormat::WebP)
        );
        assert_eq!(sniff_format(b"GIF89a"), None);
        assert_eq!(sniff_format(b""), None);
    }

    #[test]
    fn rejects_non_image() {
        assert!(matches!(
            sanitize(b"hello world"),
            Err(VisionError::UnsupportedFormat)
        ));
        // Valid magic but garbage body.
        let mut bad = vec![0xFF, 0xD8, 0xFF, 0xE0];
        bad.extend_from_slice(&[1, 2, 3, 4]);
        assert!(matches!(sanitize(&bad), Err(VisionError::Decode(_))));
    }

    #[test]
    fn rejects_oversize() {
        let big = vec![0xFF; MAX_BYTES + 1];
        assert!(matches!(sanitize(&big), Err(VisionError::TooLarge)));
        assert!(matches!(
            sanitize(&png_bytes(8001, 1)),
            Err(VisionError::TooLarge)
        ));
    }

    #[test]
    fn output_is_jpeg_without_exif() {
        // Build a JPEG carrying an EXIF APP1 segment, then sanitise it.
        let plain = sanitize(&png_bytes(16, 8)).unwrap().jpeg;
        let exif: &[u8] = b"Exif\0\0GPSDATA";
        let mut tagged = vec![0xFF, 0xD8, 0xFF, 0xE1];
        tagged.extend_from_slice(&((exif.len() + 2) as u16).to_be_bytes());
        tagged.extend_from_slice(exif);
        tagged.extend_from_slice(&plain[2..]);
        assert!(tagged.windows(6).any(|w| w == b"Exif\0\0"));

        let s = sanitize(&tagged).unwrap();
        assert_eq!((s.width, s.height), (16, 8));
        assert_eq!(sniff_format(&s.jpeg), Some(ImageFormat::Jpeg));
        assert!(!s.jpeg.windows(6).any(|w| w == b"Exif\0\0"));
    }
}
