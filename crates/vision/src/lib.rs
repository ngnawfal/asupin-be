//! Vision pipeline for the Quick Food Scan: image sanitising, YOLOv8
//! pre/post-processing, portion estimation and pluggable detectors.

pub mod detector;
pub mod error;
pub mod image_io;
pub mod portion;
pub mod postprocess;
pub mod preprocess;

#[cfg(feature = "onnx")]
pub use detector::OnnxDetector;
pub use detector::{load_labels, Detector, HttpDetector};
pub use error::VisionError;
pub use image_io::{sanitize, sniff_format, SanitizedImage};
pub use portion::Portion;
pub use postprocess::{Alternative, RawDetection};
pub use preprocess::Letterbox;
