//! Quick Food Scan service: sanitise → store → detect → portion/nutrition/guard (plan §7).

pub mod pipeline;

use std::{collections::HashMap, sync::Arc, time::Duration};

use anyhow::Context;
use object_store::{
    aws::AmazonS3Builder, local::LocalFileSystem, path::Path as StorePath, ObjectStore,
    ObjectStoreExt, PutPayload,
};
use uuid::Uuid;
use vision::{Detector, HttpDetector, VisionError};

use crate::{
    config::{Config, DetectorKind},
    error::AppError,
    state::AppState,
};
use pipeline::ScanResult;

pub struct Scanner {
    detector: Arc<dyn Detector>,
    store: Arc<dyn ObjectStore>,
    /// Caps concurrent detections (CPU bound).
    permits: tokio::sync::Semaphore,
    conf_threshold: f32,
}

fn map_vision(e: VisionError) -> AppError {
    match e {
        VisionError::UnsupportedFormat => {
            AppError::field("image", "format harus JPEG, PNG, atau WebP")
        }
        VisionError::TooLarge => AppError::field("image", "ukuran maksimal 5 MB dan 8000 piksel"),
        VisionError::Decode(m) => {
            AppError::field("image", format!("gambar tidak dapat dibaca: {m}"))
        }
        VisionError::Timeout => AppError::Unavailable("Pemindaian terlalu lama, coba lagi".into()),
        other => AppError::Unavailable(format!("Pemindaian gagal: {other}")),
    }
}

impl Scanner {
    /// Assembles a scanner from explicit parts (used by tests and custom wiring).
    pub fn with_parts(
        detector: Arc<dyn Detector>,
        store: Arc<dyn ObjectStore>,
        max_concurrency: usize,
        conf_threshold: f32,
    ) -> Self {
        Scanner {
            detector,
            store,
            permits: tokio::sync::Semaphore::new(max_concurrency.max(1)),
            conf_threshold,
        }
    }

    pub async fn from_config(cfg: &Config) -> anyhow::Result<Option<Scanner>> {
        let detector: Arc<dyn Detector> = match cfg.detector {
            DetectorKind::None => return Ok(None),
            DetectorKind::Http => {
                let url = cfg
                    .detector_url
                    .clone()
                    .context("DETECTOR_URL wajib untuk DETECTOR=http")?;
                Arc::new(HttpDetector::new(url, Duration::from_secs(20)))
            }
            DetectorKind::Onnx => {
                #[cfg(feature = "onnx")]
                {
                    let model = cfg
                        .model_path
                        .clone()
                        .context("MODEL_PATH wajib untuk DETECTOR=onnx")?;
                    let labels = cfg
                        .model_labels
                        .clone()
                        .context("MODEL_LABELS wajib untuk DETECTOR=onnx")?;
                    let workers = std::thread::available_parallelism()
                        .map(|n| n.get())
                        .unwrap_or(2);
                    Arc::new(vision::OnnxDetector::new(&model, &labels, workers)?)
                }
                #[cfg(not(feature = "onnx"))]
                anyhow::bail!("DETECTOR=onnx membutuhkan build dengan `--features onnx`");
            }
        };
        let store: Arc<dyn ObjectStore> = match (&cfg.s3_endpoint, &cfg.s3_bucket) {
            (Some(endpoint), Some(bucket)) => {
                let mut b = AmazonS3Builder::new()
                    .with_endpoint(endpoint)
                    .with_bucket_name(bucket)
                    .with_region(&cfg.s3_region)
                    .with_allow_http(endpoint.starts_with("http://"))
                    .with_virtual_hosted_style_request(false);
                if let (Some(k), Some(s)) = (&cfg.s3_access_key, &cfg.s3_secret_key) {
                    b = b.with_access_key_id(k).with_secret_access_key(s);
                }
                Arc::new(b.build().context("konfigurasi S3 tidak valid")?)
            }
            _ => {
                std::fs::create_dir_all(&cfg.scan_upload_dir)
                    .context("gagal membuat SCAN_UPLOAD_DIR")?;
                Arc::new(LocalFileSystem::new_with_prefix(&cfg.scan_upload_dir)?)
            }
        };
        let permits = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(2);
        Ok(Some(Scanner {
            detector,
            store,
            permits: tokio::sync::Semaphore::new(permits),
            conf_threshold: cfg.scan_conf_threshold,
        }))
    }

    pub async fn health(&self) -> bool {
        self.detector.health().await.is_ok()
    }

    /// Best-effort removal of stored images (account deletion / retention).
    pub async fn delete_images(&self, keys: &[String]) {
        for k in keys {
            if let Err(e) = self.store.delete(&StorePath::from(k.as_str())).await {
                if !matches!(e, object_store::Error::NotFound { .. }) {
                    tracing::warn!(key = %k, error = %e, "gagal menghapus gambar scan");
                }
            }
        }
    }

    /// Runs the whole pipeline for one upload and persists the scan.
    pub async fn scan(
        &self,
        state: &AppState,
        user_id: Uuid,
        medical: &domain::medical::UserMedical,
        bytes: Vec<u8>,
    ) -> Result<ScanResult, AppError> {
        let img = tokio::task::spawn_blocking(move || vision::sanitize(&bytes))
            .await
            .map_err(|e| AppError::Internal(e.into()))?
            .map_err(map_vision)?;

        let dets = {
            let _permit = self
                .permits
                .acquire()
                .await
                .map_err(|e| AppError::Internal(e.into()))?;
            self.detector.detect(&img).await.map_err(map_vision)?
        };

        let scan_id = db::new_id();
        let key = format!("scans/{user_id}/{scan_id}.jpg");
        let store_path = StorePath::from(key.as_str());
        self.store
            .put(&store_path, PutPayload::from(bytes::Bytes::from(img.jpeg)))
            .await
            .map_err(|e| AppError::Internal(e.into()))?;

        let labels: Vec<String> = dets
            .iter()
            .filter(|d| d.label != pipeline::PLATE_LABEL)
            .flat_map(|d| {
                std::iter::once(d.label.clone())
                    .chain(d.alternatives.iter().map(|a| a.label.clone()))
            })
            .collect();
        let foods: HashMap<String, db::scans::FoodItemRow> =
            match db::scans::items_by_yolo_labels(&state.db, &labels).await {
                Ok(rows) => rows
                    .into_iter()
                    .filter_map(|f| Some((f.yolo_label.clone()?, f)))
                    .collect(),
                Err(e) => {
                    let _ = self.store.delete(&store_path).await;
                    return Err(e.into());
                }
            };
        let built = pipeline::build_items(
            &dets,
            img.width,
            img.height,
            &foods,
            &state.rules(),
            medical,
            self.conf_threshold,
        );
        let result = pipeline::assemble(scan_id, self.detector.model_version(), built);
        let raw = serde_json::to_value(
            dets.iter()
                .map(|d| serde_json::json!({"label": d.label, "confidence": d.confidence, "bbox": d.bbox}))
                .collect::<Vec<_>>(),
        )
        .map_err(|e| AppError::Internal(e.into()))?;
        if let Err(e) = db::scans::insert_scan(
            &state.db,
            scan_id,
            user_id,
            &key,
            &result.model_version,
            &raw,
            &serde_json::to_value(&result).map_err(|e| AppError::Internal(e.into()))?,
        )
        .await
        {
            let _ = self.store.delete(&store_path).await;
            return Err(e.into());
        }
        Ok(result)
    }
}

/// Daily job: delete scan images older than `retention_days` unless the user consented to
/// training use (plan §12).
pub fn spawn_retention(state: &AppState, retention_days: i32) {
    let Some(scanner) = state.scanner.clone() else {
        return;
    };
    let db = state.db.clone();
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(24 * 3600));
        loop {
            tick.tick().await;
            match db::scans::expired_scans(&db, retention_days).await {
                Ok(rows) if !rows.is_empty() => {
                    let keys: Vec<String> = rows.iter().map(|r| r.1.clone()).collect();
                    scanner.delete_images(&keys).await;
                    let ids: Vec<Uuid> = rows.iter().map(|r| r.0).collect();
                    if let Err(e) = db::scans::delete_scans(&db, &ids).await {
                        tracing::warn!(error = %e, "gagal menghapus scan kedaluwarsa");
                    }
                }
                Ok(_) => {}
                Err(e) => tracing::warn!(error = %e, "gagal mencari scan kedaluwarsa"),
            }
        }
    });
}
