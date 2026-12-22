use thiserror::Error;

/// Çekirdek PDF belge işlemleri sırasında oluşabilecek hatalar.
#[derive(Debug, Error)]
pub enum CoreError {
    #[error("Dosya G/Ç hatası: {0}")]
    Io(#[from] std::io::Error),

    #[error("Geçersiz PDF yapısı: {0}")]
    PdfParse(String),

    #[error("Geçersiz sayfa numarası: {0}")]
    InvalidPage(u32),

    #[error("PDF nesnesi bulunamadı: {0}")]
    ObjectNotFound(String),

    #[error("Atomik kayıt başarısız: {0}")]
    AtomicSave(String),

    #[error("Kayıt yolu belirtilmemiş; lütfen 'Farklı Kaydet' kullanın.")]
    NoSavePath,

    #[error("Geçersiz yer imi yapısı: {0}")]
    InvalidBookmark(String),

    #[error("Geçersiz katman (OCG) işlemi: {0}")]
    InvalidOcg(String),

    #[error("Geri alınacak işlem yok.")]
    NothingToUndo,

    #[error("Yinelenecek işlem yok.")]
    NothingToRedo,
}

impl From<lopdf::Error> for CoreError {
    fn from(err: lopdf::Error) -> Self {
        Self::PdfParse(err.to_string())
    }
}
