use thiserror::Error;

/// Optimizasyon, düzleştirme, ICC renk dönüşümü ve Ön Kontrol (Preflight) hataları.
#[derive(Debug, Error)]
pub enum OptimizePreflightError {
    #[error("Çekirdek PDF hatası: {0}")]
    Core(#[from] odak_core::CoreError),

    #[error("PDF yapısal hatası: {0}")]
    Lopdf(#[from] lopdf::Error),

    #[error("Dosya G/Ç hatası: {0}")]
    Io(#[from] std::io::Error),

    #[error("Görsel işleme hatası: {0}")]
    Image(#[from] image::ImageError),

    #[error("Yazı tipi işleme hatası: {0}")]
    Font(String),

    #[error("ICC renk profili veya dönüşüm hatası: {0}")]
    Icc(String),

    #[error("Geçersiz parametre: {0}")]
    InvalidInput(String),

    #[error("Standart dönüştürme hatası: {0}")]
    StandardConversion(String),

    #[error("Ön kontrol (Preflight) işlemi başarısız: {0}")]
    Preflight(String),
}
