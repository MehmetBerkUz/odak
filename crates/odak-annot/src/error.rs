use thiserror::Error;

/// Açıklama, ölçüm, damga, dosya eki, karşılaştırma ve XFDF işlemlerinde oluşan hatalar.
#[derive(Debug, Error)]
pub enum AnnotError {
    #[error("Çekirdek PDF hatası: {0}")]
    Core(#[from] odak_core::CoreError),

    #[error("Yazıtipi hatası: {0}")]
    Font(#[from] odak_fonts::FontError),

    #[error("Çizim/metin çıkarım hatası: {0}")]
    Render(#[from] odak_render::RenderError),

    #[error("Girdi/çıktı hatası: {0}")]
    Io(#[from] std::io::Error),

    #[error("Geçersiz sayfa numarası: {0}")]
    InvalidPage(u32),

    #[error("Açıklama nesnesi bulunamadı: {0}")]
    AnnotationNotFound(String),

    #[error("Dosya eki bulunamadı: {0}")]
    AttachmentNotFound(String),

    #[error("Geçersiz geometri veya koordinat verisi: {0}")]
    InvalidGeometry(String),

    #[error("Geçersiz XFDF XML verisi: {0}")]
    InvalidXfdf(String),

    #[error("Görsel çözümlenemedi: {0}")]
    ImageDecode(String),

    #[error("Belge karşılaştırma hatası: {0}")]
    CompareError(String),

    #[error("{0}")]
    Message(String),
}
