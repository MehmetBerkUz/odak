use thiserror::Error;

#[derive(Debug, Error)]
pub enum ConvertOcrError {
    #[error("Çekirdek PDF hatası: {0}")]
    Core(#[from] odak_core::CoreError),

    #[error("Çizim/metin çıkarım hatası: {0}")]
    Render(#[from] odak_render::RenderError),

    #[error("Yazıtipi hatası: {0}")]
    Font(#[from] odak_fonts::FontError),

    #[error("İçerik düzenleyici hatası: {0}")]
    Edit(#[from] odak_stream_editor::EditError),

    #[error("Sayfa yönetim hatası: {0}")]
    Pages(#[from] odak_pages::PagesError),

    #[error("Dosya okuma/yazma hatası: {0}")]
    Io(#[from] std::io::Error),

    #[error("Görsel kodlama/çözme hatası: {0}")]
    Image(#[from] image::ImageError),

    #[error("PDF nesne hatası: {0}")]
    Lopdf(#[from] lopdf::Error),

    #[error("Geçersiz OOXML/ZIP arşivi: {0}")]
    InvalidArchive(String),

    #[error("Geçersiz XML/HTML biçimi: {0}")]
    InvalidMarkup(String),

    #[error("Desteklenmeyen dosya biçimi: {0}")]
    UnsupportedFormat(String),

    #[error("Çevrimdışı OCR motoru kullanılamıyor: {0}")]
    OcrUnavailable(String),

    #[error("OCR tanıma işlemi başarısız oldu: {0}")]
    OcrFailed(String),

    #[error("Yerel Office köprüsü hatası: {0}")]
    ExternalBridge(String),

    #[error("Geçersiz parametre: {0}")]
    InvalidParams(String),
}
