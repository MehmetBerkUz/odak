use thiserror::Error;

/// Yerel Windows WIA / platform tarayıcı bağdaştırıcısı hataları.
#[derive(Debug, Error)]
pub enum PlatformError {
    #[error("G/Ç hatası: {0}")]
    Io(#[from] std::io::Error),

    #[error("JSON ayrıştırma hatası: {0}")]
    Json(#[from] serde_json::Error),

    #[error("Bağlı yerel tarayıcı bulunamadı: {0}")]
    NoScannerFound(String),

    #[error("Tarama işlemi başarısız oldu: {0}")]
    ScanFailed(String),

    #[error("Geçersiz taranmış görsel dosyası: {0}")]
    InvalidImage(String),

    #[error("Yerel sesli okuma (TTS) motoru kullanılamıyor: {0}")]
    TtsUnavailable(String),

    #[error("Sesli okuma (TTS) işlemi başarısız oldu: {0}")]
    TtsFailed(String),
}
