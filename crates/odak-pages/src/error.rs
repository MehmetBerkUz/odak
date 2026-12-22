use thiserror::Error;

/// Sayfa yönetimi, birleştirme, bölme, tarama, kırpma ve Bates numaralandırma hataları.
#[derive(Debug, Error)]
pub enum PagesError {
    #[error(transparent)]
    Core(#[from] odak_core::CoreError),

    #[error(transparent)]
    Font(#[from] odak_fonts::FontError),

    #[error(transparent)]
    Platform(#[from] odak_platform_win::PlatformError),

    #[error("G/Ç hatası: {0}")]
    Io(#[from] std::io::Error),

    #[error("Görsel işleme hatası: {0}")]
    Image(#[from] image::ImageError),

    #[error("Geçersiz sayfa numarası veya aralığı: {0}")]
    InvalidRange(String),

    #[error("Belge boş kalamaz: en az bir sayfa bulunmalıdır.")]
    EmptyDocument,

    #[error("Desteklenmeyen dosya biçimi: {0}")]
    UnsupportedFormat(String),

    #[error("{0}")]
    Message(String),
}
