use thiserror::Error;

/// Yazıtipi yükleme, Türkçe şekillendirme ve alt-kümeleme hataları.
#[derive(Debug, Error)]
pub enum FontError {
    #[error("Yazıtipi bulunamadı: {0}")]
    NotFound(String),

    #[error("Yazıtipi dosyası okunamadı: {0}")]
    ParseFailed(String),

    #[error("Türkçe şekillendirme hatası: {0}")]
    ShapeFailed(String),

    #[error("Yazıtipi alt-kümeleme hatası: {0}")]
    SubsetFailed(String),

    #[error("PDF yazıtipi gömme hatası: {0}")]
    EmbedFailed(#[from] odak_core::CoreError),

    #[error("Dosya G/Ç hatası: {0}")]
    Io(#[from] std::io::Error),
}
