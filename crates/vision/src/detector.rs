//! Detector abstraction with an HTTP sidecar and an optional ONNX backend.

use crate::{
    error::VisionError,
    image_io::SanitizedImage,
    postprocess::{Alternative, RawDetection},
};
use async_trait::async_trait;
use serde::Deserialize;
use std::{path::Path, time::Duration};

/// Object detector producing detections in original image pixels.
#[async_trait]
pub trait Detector: Send + Sync {
    async fn detect(&self, img: &SanitizedImage) -> Result<Vec<RawDetection>, VisionError>;
    fn model_version(&self) -> String;
    async fn health(&self) -> Result<(), VisionError>;
}

/// Load `labels.json` (a JSON array of class names, in class order).
pub fn load_labels(path: &Path) -> Result<Vec<String>, VisionError> {
    let raw = std::fs::read_to_string(path)
        .map_err(|e| VisionError::Inference(format!("labels tidak terbaca: {e}")))?;
    serde_json::from_str(&raw)
        .map_err(|e| VisionError::Inference(format!("labels.json tidak valid: {e}")))
}

/// Default sidecar request timeout.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Deserialize)]
struct WireDetection {
    label: String,
    confidence: f32,
    bbox: [f32; 4],
    #[serde(default)]
    alternatives: Vec<Alternative>,
}

/// Detector that calls a FastAPI/Ultralytics sidecar.
#[derive(Debug, Clone)]
pub struct HttpDetector {
    base_url: String,
    client: reqwest::Client,
}

impl HttpDetector {
    pub fn new(base_url: impl Into<String>, timeout: Duration) -> Self {
        let client = reqwest::Client::builder()
            .timeout(timeout)
            .build()
            .expect("reqwest client with static config");
        Self {
            base_url: base_url.into().trim_end_matches('/').to_string(),
            client,
        }
    }
}

fn map_err(e: reqwest::Error) -> VisionError {
    if e.is_timeout() {
        VisionError::Timeout
    } else {
        VisionError::Upstream(e.to_string())
    }
}

#[async_trait]
impl Detector for HttpDetector {
    async fn detect(&self, img: &SanitizedImage) -> Result<Vec<RawDetection>, VisionError> {
        let part = reqwest::multipart::Part::bytes(img.jpeg.clone())
            .file_name("image.jpg")
            .mime_str("image/jpeg")
            .map_err(|e| VisionError::Upstream(e.to_string()))?;
        let form = reqwest::multipart::Form::new().part("image", part);
        let resp = self
            .client
            .post(format!("{}/detect", self.base_url))
            .multipart(form)
            .send()
            .await
            .map_err(map_err)?;
        if !resp.status().is_success() {
            return Err(VisionError::Upstream(format!("status {}", resp.status())));
        }
        let wire: Vec<WireDetection> = resp.json().await.map_err(map_err)?;
        Ok(wire
            .into_iter()
            .map(|d| RawDetection {
                class_id: 0,
                label: d.label,
                confidence: d.confidence,
                bbox: d.bbox,
                alternatives: d.alternatives,
            })
            .collect())
    }

    fn model_version(&self) -> String {
        "http-sidecar".to_string()
    }

    async fn health(&self) -> Result<(), VisionError> {
        let resp = self
            .client
            .get(format!("{}/health", self.base_url))
            .send()
            .await
            .map_err(map_err)?;
        if resp.status().is_success() {
            Ok(())
        } else {
            Err(VisionError::Upstream(format!("status {}", resp.status())))
        }
    }
}

#[cfg(feature = "onnx")]
mod onnx {
    use super::*;
    use crate::{
        postprocess::{decode_yolov8, DEFAULT_CONF, DEFAULT_IOU},
        preprocess::letterbox,
    };
    use ort::{session::Session, value::Tensor};
    use std::sync::{Arc, Mutex};
    use tokio::sync::Semaphore;

    const INPUT_SIZE: u32 = 640;

    /// In-process YOLOv8 ONNX detector.
    #[derive(Clone)]
    pub struct OnnxDetector {
        session: Arc<Mutex<Session>>,
        labels: Arc<Vec<String>>,
        permits: Arc<Semaphore>,
        version: String,
        conf: f32,
        iou: f32,
    }

    impl OnnxDetector {
        /// Load the model once; `max_concurrency` bounds parallel inferences.
        pub fn new(
            model_path: &Path,
            labels_path: &Path,
            max_concurrency: usize,
        ) -> Result<Self, VisionError> {
            let labels = load_labels(labels_path)?;
            let env = ort::environment::init()
                .with_name("asupin-vision")
                .build()
                .map_err(|e| VisionError::Inference(e.to_string()))?;
            let session = Session::builder(&env)
                .and_then(|mut b| b.commit_from_file(model_path))
                .map_err(|e| VisionError::Inference(e.to_string()))?;
            let version = model_path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "onnx".into());
            Ok(Self {
                session: Arc::new(Mutex::new(session)),
                labels: Arc::new(labels),
                permits: Arc::new(Semaphore::new(max_concurrency.max(1))),
                version,
                conf: DEFAULT_CONF,
                iou: DEFAULT_IOU,
            })
        }

        /// Run the network on a prepared tensor and return (flat output, anchors).
        fn run(session: &Mutex<Session>, data: Vec<f32>) -> Result<(Vec<f32>, usize), VisionError> {
            let s = INPUT_SIZE as i64;
            let input = Tensor::from_array(([1i64, 3, s, s], data))
                .map_err(|e| VisionError::Inference(e.to_string()))?;
            let mut guard = session
                .lock()
                .map_err(|_| VisionError::Inference("session lock poisoned".into()))?;
            let outputs = guard
                .run(ort::inputs![input])
                .map_err(|e| VisionError::Inference(e.to_string()))?;
            let (shape, out) = outputs[0]
                .try_extract_tensor::<f32>()
                .map_err(|e| VisionError::Inference(e.to_string()))?;
            if shape.len() != 3 {
                return Err(VisionError::Inference(format!(
                    "bentuk output tak terduga: {shape:?}"
                )));
            }
            Ok((out.to_vec(), shape[2] as usize))
        }
    }

    #[async_trait]
    impl Detector for OnnxDetector {
        async fn detect(&self, img: &SanitizedImage) -> Result<Vec<RawDetection>, VisionError> {
            let _permit = self
                .permits
                .acquire()
                .await
                .map_err(|e| VisionError::Inference(e.to_string()))?;
            let image = img.image.clone();
            let (session, labels, conf, iou) = (
                self.session.clone(),
                self.labels.clone(),
                self.conf,
                self.iou,
            );
            tokio::task::spawn_blocking(move || {
                let (data, lb) = letterbox(&image, INPUT_SIZE);
                let (out, anchors) = Self::run(&session, data)?;
                let classes = (out.len() / anchors.max(1)).saturating_sub(4);
                Ok(decode_yolov8(
                    &out, classes, anchors, &labels, conf, iou, &lb,
                ))
            })
            .await
            .map_err(|e| VisionError::Inference(e.to_string()))?
        }

        fn model_version(&self) -> String {
            self.version.clone()
        }

        async fn health(&self) -> Result<(), VisionError> {
            let _permit = self
                .permits
                .acquire()
                .await
                .map_err(|e| VisionError::Inference(e.to_string()))?;
            let session = self.session.clone();
            tokio::task::spawn_blocking(move || {
                let n = (3 * INPUT_SIZE * INPUT_SIZE) as usize;
                Self::run(&session, vec![0.5; n]).map(|_| ())
            })
            .await
            .map_err(|e| VisionError::Inference(e.to_string()))?
        }
    }
}

#[cfg(feature = "onnx")]
pub use onnx::OnnxDetector;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image_io::sanitize;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    async fn serve(body: &'static str, status: &'static str) -> String {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        tokio::spawn(async move {
            loop {
                let (mut s, _) = l.accept().await.unwrap();
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 65536];
                    // read until headers end and body is (likely) consumed
                    let mut total = 0;
                    loop {
                        let n = s.read(&mut buf[total..]).await.unwrap_or(0);
                        total += n;
                        if n == 0
                            || buf[..total].windows(4).any(|w| w == b"\r\n\r\n")
                                && n < buf.len() - total
                        {
                            break;
                        }
                    }
                    let resp = format!(
                        "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = s.write_all(resp.as_bytes()).await;
                    let _ = s.shutdown().await;
                });
            }
        });
        format!("http://{addr}/")
    }

    fn img() -> SanitizedImage {
        let mut png = Vec::new();
        image::DynamicImage::ImageRgb8(image::RgbImage::new(8, 8))
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        sanitize(&png).unwrap()
    }

    #[tokio::test]
    async fn http_detect_and_health() {
        let url = serve(
            r#"[{"label":"nasi","confidence":0.8,"bbox":[1,2,3,4]}]"#,
            "200 OK",
        )
        .await;
        let d = HttpDetector::new(url, DEFAULT_TIMEOUT);
        let r = d.detect(&img()).await.unwrap();
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].label, "nasi");
        assert_eq!(r[0].bbox, [1.0, 2.0, 3.0, 4.0]);
        d.health().await.unwrap();
    }

    #[tokio::test]
    async fn http_error_status_is_upstream() {
        let url = serve("{}", "500 Internal Server Error").await;
        let d = HttpDetector::new(url, DEFAULT_TIMEOUT);
        assert!(matches!(
            d.detect(&img()).await,
            Err(VisionError::Upstream(_))
        ));
        assert!(matches!(d.health().await, Err(VisionError::Upstream(_))));
    }

    #[test]
    fn labels_load() {
        let p = std::env::temp_dir().join("vision_labels_test.json");
        std::fs::write(&p, r#"["a","b"]"#).unwrap();
        assert_eq!(load_labels(&p).unwrap(), vec!["a", "b"]);
        std::fs::remove_file(&p).unwrap();
        assert!(load_labels(&p).is_err());
    }
}
