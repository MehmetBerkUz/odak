use thiserror::Error;

/// Türkçe yerelleştirme, arama ve dizinleme işlemleri sırasında oluşabilecek hatalar.
#[derive(Debug, Error)]
pub enum LocaleError {
    #[error("Geçersiz düzenli ifade (regex): {0}")]
    InvalidRegex(String),

    #[error("Geçersiz tarih biçimi (beklenen GG.AA.YYYY): {0}")]
    InvalidDate(String),

    #[error("Geçersiz sayı biçimi: {0}")]
    InvalidNumber(String),

    #[error("Dizinleme veritabanı hatası: {0}")]
    IndexError(String),
}

impl From<rusqlite::Error> for LocaleError {
    fn from(err: rusqlite::Error) -> Self {
        Self::IndexError(err.to_string())
    }
}
