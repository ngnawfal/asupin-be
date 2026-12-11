//! YOLOv8 output decoding and non-maximum suppression.

use crate::preprocess::Letterbox;
use serde::{Deserialize, Serialize};

/// Default NMS IoU threshold.
pub const DEFAULT_IOU: f32 = 0.5;
/// Default confidence threshold.
pub const DEFAULT_CONF: f32 = 0.35;

/// Another label the model considered for the same region (best first).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Alternative {
    pub label: String,
    pub confidence: f32,
}

/// A detection in original image pixels.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RawDetection {
    pub class_id: usize,
    pub label: String,
    pub confidence: f32,
    /// `[x1, y1, x2, y2]` in original image pixels.
    pub bbox: [f32; 4],
    /// Runner-up labels; empty for detectors that do not provide them.
    #[serde(default)]
    pub alternatives: Vec<Alternative>,
}

/// Intersection over union of two `[x1,y1,x2,y2]` boxes.
pub fn iou(a: &[f32; 4], b: &[f32; 4]) -> f32 {
    let iw = (a[2].min(b[2]) - a[0].max(b[0])).max(0.0);
    let ih = (a[3].min(b[3]) - a[1].max(b[1])).max(0.0);
    let inter = iw * ih;
    let area = |r: &[f32; 4]| (r[2] - r[0]).max(0.0) * (r[3] - r[1]).max(0.0);
    let union = area(a) + area(b) - inter;
    if union <= 0.0 {
        0.0
    } else {
        inter / union
    }
}

/// Per-class greedy NMS; input is consumed, output sorted by confidence.
fn nms(mut dets: Vec<RawDetection>, iou_threshold: f32) -> Vec<RawDetection> {
    dets.sort_by(|a, b| b.confidence.total_cmp(&a.confidence));
    let mut keep: Vec<RawDetection> = Vec::new();
    for d in dets {
        if !keep
            .iter()
            .any(|k| k.class_id == d.class_id && iou(&k.bbox, &d.bbox) > iou_threshold)
        {
            keep.push(d);
        }
    }
    keep
}

/// Decode a flat `[1, 4+C, N]` YOLOv8 tensor (cx,cy,w,h in letterbox pixels).
pub fn decode_yolov8(
    output: &[f32],
    num_classes: usize,
    num_anchors: usize,
    labels: &[String],
    conf_threshold: f32,
    iou_threshold: f32,
    lb: &Letterbox,
) -> Vec<RawDetection> {
    if output.len() < (4 + num_classes) * num_anchors {
        return Vec::new();
    }
    let (maxw, maxh) = (lb.src_w as f32, lb.src_h as f32);
    let mut cands = Vec::new();
    for i in 0..num_anchors {
        let (mut best, mut conf) = (0usize, f32::MIN);
        for c in 0..num_classes {
            let s = output[(4 + c) * num_anchors + i];
            if s > conf {
                best = c;
                conf = s;
            }
        }
        if conf < conf_threshold {
            continue;
        }
        let (cx, cy, w, h) = (
            output[i],
            output[num_anchors + i],
            output[2 * num_anchors + i],
            output[3 * num_anchors + i],
        );
        let (x1, y1) = lb.to_original(cx - w / 2.0, cy - h / 2.0);
        let (x2, y2) = lb.to_original(cx + w / 2.0, cy + h / 2.0);
        let bbox = [
            x1.clamp(0.0, maxw),
            y1.clamp(0.0, maxh),
            x2.clamp(0.0, maxw),
            y2.clamp(0.0, maxh),
        ];
        if bbox[2] <= bbox[0] || bbox[3] <= bbox[1] {
            continue;
        }
        cands.push(RawDetection {
            class_id: best,
            label: labels
                .get(best)
                .cloned()
                .unwrap_or_else(|| format!("class_{best}")),
            confidence: conf,
            bbox,
            alternatives: Vec::new(),
        });
    }
    nms(cands, iou_threshold)
}

#[cfg(test)]
mod tests {
    use super::*;
    use approx::assert_relative_eq;

    const N: usize = 4;
    const C: usize = 2;

    fn lb() -> Letterbox {
        Letterbox {
            scale: 0.5,
            pad_x: 0.0,
            pad_y: 10.0,
            src_w: 200,
            src_h: 100,
            size: 100,
        }
    }

    fn labels() -> Vec<String> {
        vec!["nasi".into(), "ayam".into()]
    }

    /// anchors: (cx,cy,w,h,[scores])
    fn tensor(a: &[(f32, f32, f32, f32, [f32; C])]) -> Vec<f32> {
        let mut t = vec![0.0; (4 + C) * N];
        for (i, (cx, cy, w, h, s)) in a.iter().enumerate() {
            t[i] = *cx;
            t[N + i] = *cy;
            t[2 * N + i] = *w;
            t[3 * N + i] = *h;
            for c in 0..C {
                t[(4 + c) * N + i] = s[c];
            }
        }
        t
    }

    #[test]
    fn iou_basic() {
        assert_relative_eq!(iou(&[0., 0., 10., 10.], &[0., 0., 10., 10.]), 1.0);
        assert_relative_eq!(iou(&[0., 0., 10., 10.], &[20., 20., 30., 30.]), 0.0);
        assert_relative_eq!(
            iou(&[0., 0., 10., 10.], &[5., 0., 15., 10.]),
            1.0 / 3.0,
            epsilon = 1e-5
        );
    }

    #[test]
    fn same_class_overlap_suppressed_best_kept() {
        let t = tensor(&[
            (50., 50., 40., 40., [0.9, 0.0]),
            (52., 50., 40., 40., [0.8, 0.0]),
        ]);
        let d = decode_yolov8(&t, C, N, &labels(), 0.35, 0.5, &lb());
        assert_eq!(d.len(), 1);
        assert_relative_eq!(d[0].confidence, 0.9);
        assert_eq!(d[0].label, "nasi");
    }

    #[test]
    fn different_classes_survive_and_threshold_drops() {
        let t = tensor(&[
            (50., 50., 40., 40., [0.9, 0.0]),
            (50., 50., 40., 40., [0.0, 0.7]),
            (50., 50., 40., 40., [0.2, 0.1]),
        ]);
        let d = decode_yolov8(&t, C, N, &labels(), 0.35, 0.5, &lb());
        assert_eq!(d.len(), 2);
        assert_eq!(d[1].label, "ayam");
    }

    #[test]
    fn coordinates_map_back_and_clamp() {
        // letterbox box (30..70, 30..70): x -> /0.5, y -> (y-10)/0.5
        let t = tensor(&[
            (50., 50., 40., 40., [0.9, 0.0]),
            (5., 50., 40., 20., [0.8, 0.0]),
        ]);
        let d = decode_yolov8(&t, C, N, &labels(), 0.35, 0.5, &lb());
        assert_eq!(d[0].bbox, [60.0, 40.0, 140.0, 120.0f32.min(100.0)]);
        // second box starts at negative x, clamped to 0
        assert_relative_eq!(d[1].bbox[0], 0.0);
    }

    #[test]
    fn short_tensor_yields_nothing() {
        assert!(decode_yolov8(&[0.0; 3], C, N, &labels(), 0.1, 0.5, &lb()).is_empty());
    }
}
