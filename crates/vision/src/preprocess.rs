//! Letterbox resizing and tensor conversion.

use image::{imageops::FilterType, DynamicImage};
use serde::{Deserialize, Serialize};

const PAD: f32 = 114.0 / 255.0;

/// Geometry of a letterbox transform, used to map boxes back.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Letterbox {
    pub scale: f32,
    pub pad_x: f32,
    pub pad_y: f32,
    pub src_w: u32,
    pub src_h: u32,
    pub size: u32,
}

impl Letterbox {
    /// Map a point from letterbox space to original image pixels (unclamped).
    pub fn to_original(&self, x: f32, y: f32) -> (f32, f32) {
        ((x - self.pad_x) / self.scale, (y - self.pad_y) / self.scale)
    }
}

/// Resize keeping aspect ratio, pad to `size`×`size` and return a flat NCHW
/// `[1,3,size,size]` tensor normalised to 0..1.
pub fn letterbox(img: &DynamicImage, size: u32) -> (Vec<f32>, Letterbox) {
    let (w, h) = (img.width().max(1), img.height().max(1));
    let scale = size as f32 / w.max(h) as f32;
    let nw = ((w as f32 * scale).round() as u32).clamp(1, size);
    let nh = ((h as f32 * scale).round() as u32).clamp(1, size);
    let resized = img.resize_exact(nw, nh, FilterType::Triangle).to_rgb8();
    let pad_x = (size - nw) as f32 / 2.0;
    let pad_y = (size - nh) as f32 / 2.0;
    let (ox, oy) = (pad_x.floor() as u32, pad_y.floor() as u32);

    let plane = (size * size) as usize;
    let mut data = vec![PAD; plane * 3];
    for (x, y, px) in resized.enumerate_pixels() {
        let idx = ((y + oy) * size + x + ox) as usize;
        for c in 0..3 {
            data[c * plane + idx] = px[c] as f32 / 255.0;
        }
    }
    (
        data,
        Letterbox {
            scale,
            pad_x: ox as f32,
            pad_y: oy as f32,
            src_w: w,
            src_h: h,
            size,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use approx::assert_relative_eq;

    #[test]
    fn shapes_padding_and_roundtrip() {
        let img = DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
            200,
            100,
            image::Rgb([255, 0, 0]),
        ));
        let (t, lb) = letterbox(&img, 64);
        assert_eq!(t.len(), 3 * 64 * 64);
        assert_relative_eq!(lb.scale, 0.32);
        assert_relative_eq!(lb.pad_x, 0.0);
        assert_relative_eq!(lb.pad_y, 16.0);
        // top-left is padding, centre is red
        assert_relative_eq!(t[0], 114.0 / 255.0);
        let centre = 32 * 64 + 32;
        assert_relative_eq!(t[centre], 1.0);
        assert_relative_eq!(t[64 * 64 + centre], 0.0);
        // letterbox point (32,32) is the original centre
        let (x, y) = lb.to_original(32.0, 32.0);
        assert_relative_eq!(x, 100.0, epsilon = 1e-3);
        assert_relative_eq!(y, 50.0, epsilon = 1e-3);
    }
}
