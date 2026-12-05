//! Portion size estimation from 2D bounding boxes.

use serde::{Deserialize, Serialize};

/// Coarse portion size.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Portion {
    Kecil,
    Sedang,
    Besar,
}

fn area(b: &[f32; 4]) -> f32 {
    (b[2] - b[0]).max(0.0) * (b[3] - b[1]).max(0.0)
}

/// Plate approximation: union of all item boxes, expanded ×1.15 around its
/// centre and clamped to the image.
pub fn plate_bbox_fallback(items: &[[f32; 4]], img_w: u32, img_h: u32) -> [f32; 4] {
    let (w, h) = (img_w as f32, img_h as f32);
    if items.is_empty() {
        return [0.0, 0.0, w, h];
    }
    let u = items
        .iter()
        .fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |a, b| {
            [
                a[0].min(b[0]),
                a[1].min(b[1]),
                a[2].max(b[2]),
                a[3].max(b[3]),
            ]
        });
    let (cx, cy) = ((u[0] + u[2]) / 2.0, (u[1] + u[3]) / 2.0);
    let (hw, hh) = ((u[2] - u[0]) * 1.15 / 2.0, (u[3] - u[1]) * 1.15 / 2.0);
    [
        (cx - hw).max(0.0),
        (cy - hh).max(0.0),
        (cx + hw).min(w),
        (cy + hh).min(h),
    ]
}

/// `r < 0.12` kecil, `r < 0.25` sedang, otherwise besar.
pub fn classify_ratio(r: f32) -> Portion {
    if r < 0.12 {
        Portion::Kecil
    } else if r < 0.25 {
        Portion::Sedang
    } else {
        Portion::Besar
    }
}

/// Gram multiplier applied to the default portion.
pub fn portion_multiplier(p: Portion) -> f32 {
    match p {
        Portion::Kecil => 0.7,
        Portion::Sedang => 1.0,
        Portion::Besar => 1.4,
    }
}

/// Item/plate area ratio and its portion class.
pub fn estimate(item: &[f32; 4], plate: &[f32; 4]) -> (f32, Portion) {
    let pa = area(plate);
    let r = if pa > 0.0 { area(item) / pa } else { 0.0 };
    (r, classify_ratio(r))
}

/// Estimated grams for an item.
pub fn estimated_grams(default_portion_g: f32, p: Portion) -> f32 {
    default_portion_g * portion_multiplier(p)
}

#[cfg(test)]
mod tests {
    use super::*;
    use approx::assert_relative_eq;

    #[test]
    fn thresholds() {
        assert_eq!(classify_ratio(0.0), Portion::Kecil);
        assert_eq!(classify_ratio(0.1199), Portion::Kecil);
        assert_eq!(classify_ratio(0.12), Portion::Sedang);
        assert_eq!(classify_ratio(0.2499), Portion::Sedang);
        assert_eq!(classify_ratio(0.25), Portion::Besar);
    }

    #[test]
    fn serde_lowercase() {
        assert_eq!(serde_json::to_string(&Portion::Kecil).unwrap(), "\"kecil\"");
        assert_eq!(
            serde_json::from_str::<Portion>("\"besar\"").unwrap(),
            Portion::Besar
        );
    }

    #[test]
    fn grams() {
        assert_relative_eq!(estimated_grams(100.0, Portion::Kecil), 70.0);
        assert_relative_eq!(estimated_grams(100.0, Portion::Sedang), 100.0);
        assert_relative_eq!(estimated_grams(100.0, Portion::Besar), 140.0);
    }

    #[test]
    fn plate_fallback_expands_and_clamps() {
        let p = plate_bbox_fallback(
            &[[100., 100., 200., 200.], [150., 120., 300., 180.]],
            1000,
            1000,
        );
        // union 100..300 x 100..200 -> w 200*1.15=230, h 100*1.15=115
        assert_relative_eq!(p[0], 85.0, epsilon = 1e-3);
        assert_relative_eq!(p[2], 315.0, epsilon = 1e-3);
        assert_relative_eq!(p[1], 92.5, epsilon = 1e-3);
        assert_relative_eq!(p[3], 207.5, epsilon = 1e-3);
        let c = plate_bbox_fallback(&[[0., 0., 100., 100.]], 100, 100);
        assert_eq!(c, [0.0, 0.0, 100.0, 100.0]);
        assert_eq!(plate_bbox_fallback(&[], 50, 40), [0.0, 0.0, 50.0, 40.0]);
    }

    #[test]
    fn estimate_ratio() {
        let (r, p) = estimate(&[0., 0., 50., 50.], &[0., 0., 100., 100.]);
        assert_relative_eq!(r, 0.25);
        assert_eq!(p, Portion::Besar);
        assert_eq!(
            estimate(&[0., 0., 1., 1.], &[0., 0., 0., 0.]).1,
            Portion::Kecil
        );
    }
}
