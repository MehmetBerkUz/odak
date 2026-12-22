use thiserror::Error;

/// Sayfa içi içerik akışı, nesne, başlık/filigran, köprü ve multimedya düzenleme hataları.
#[derive(Debug, Error)]
pub enum EditError {
    #[error("Geçersiz sayfa numarası: {0}")]
    InvalidPage(u32),

    #[error("İçerik bloğu veya nesne bulunamadı: {0}")]
    NodeNotFound(String),

    #[error("Bağlı metin akış zinciri bulunamadı: {0}")]
    FlowChainNotFound(String),

    #[error("Görsel işleme hatası: {0}")]
    ImageError(String),

    #[error("İçerik akışı ayrıştırma hatası: {0}")]
    StreamParse(String),

    #[error("Köprü veya multimedya hatası: {0}")]
    MediaError(String),

    #[error("{0}")]
    Core(#[from] odak_core::CoreError),

    #[error("{0}")]
    Font(#[from] odak_fonts::FontError),

    #[error("{0}")]
    Render(#[from] odak_render::RenderError),

    #[error("Serileştirme hatası: {0}")]
    Serde(#[from] serde_json::Error),

    #[error("Dosya G/Ç hatası: {0}")]
    Io(#[from] std::io::Error),
}
