use thiserror::Error;

/// PDF çizim, metin çıkarımı ve klasör dizinleme sırasında oluşabilecek hatalar.
#[derive(Debug, Error)]
pub enum RenderError {
    #[error("PDF çizim motoru belgeyi yükleyemedi: {0}")]
    PdfLoad(String),

    #[error("Geçersiz sayfa numarası: {0}")]
    InvalidPage(u32),

    #[error("Görüntü PNG kodlama hatası: {0}")]
    ImageEncode(String),

    #[error("Çizim parametresi geçersiz: {0}")]
    InvalidParams(String),

    #[error("Dosya G/Ç hatası: {0}")]
    Io(#[from] std::io::Error),

    #[error("{0}")]
    Core(#[from] odak_core::CoreError),

    #[error("{0}")]
    Locale(#[from] odak_tr_locale::LocaleError),
}
