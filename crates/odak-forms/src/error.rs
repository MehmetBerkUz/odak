use thiserror::Error;

/// Form oluşturma, korumalı JS yürütme ve veri içe/dışa aktarma hataları.
#[derive(Debug, Error)]
pub enum FormError {
    #[error("Çekirdek PDF hatası: {0}")]
    Core(#[from] odak_core::CoreError),

    #[error("PDF yapısal hatası: {0}")]
    Lopdf(#[from] lopdf::Error),

    #[error("Dosya G/Ç hatası: {0}")]
    Io(#[from] std::io::Error),

    #[error("Yazı tipi işleme hatası: {0}")]
    Font(String),

    #[error("Dönüştürme/XLSX paketleme hatası: {0}")]
    ConvertOcr(#[from] odak_convert_ocr::ConvertOcrError),

    #[error("JavaScript değerlendirme hatası: {0}")]
    JsEval(String),

    #[error("Geçersiz form parametresi: {0}")]
    InvalidInput(String),

    #[error("Form verisi ayrıştırma hatası: {0}")]
    Parse(String),

    #[error("Oluşturma/işleme hatası: {0}")]
    Message(String),
}
