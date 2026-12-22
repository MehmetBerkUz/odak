use thiserror::Error;

/// PDF/UA yapı etiketleme, okuma sırası ve erişilebilirlik denetim hataları.
#[derive(Debug, Error)]
pub enum AccessibilityError {
    #[error("Çekirdek PDF hatası: {0}")]
    Core(#[from] odak_core::CoreError),

    #[error("PDF yapısal hatası: {0}")]
    Lopdf(#[from] lopdf::Error),

    #[error("Dosya G/Ç hatası: {0}")]
    Io(#[from] std::io::Error),

    #[error("Metin işleme hatası: {0}")]
    Render(#[from] odak_render::RenderError),

    #[error("Geçersiz erişilebilirlik parametresi: {0}")]
    InvalidInput(String),

    #[error("Erişilebilirlik işleme hatası: {0}")]
    Message(String),
}
