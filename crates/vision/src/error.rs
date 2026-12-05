use thiserror::Error;

/// Errors produced by the vision crate.
#[derive(Debug, Error)]
pub enum VisionError {
    #[error("Format gambar tidak didukung (hanya JPEG, PNG, WebP)")]
    UnsupportedFormat,
    #[error("Gambar terlalu besar (maks 5 MB dan 8000 px per sisi)")]
    TooLarge,
    #[error("Gagal membaca gambar: {0}")]
    Decode(String),
    #[error("Gagal menjalankan model: {0}")]
    Inference(String),
    #[error("Layanan deteksi bermasalah: {0}")]
    Upstream(String),
    #[error("Waktu deteksi habis")]
    Timeout,
}
