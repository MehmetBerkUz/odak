pub mod error;
pub mod scanner;
pub mod tts;

pub use error::PlatformError;
pub use scanner::{
    list_local_scanners, load_scanned_image_file, scan_single_page, ScanColorMode, ScanOptions,
    ScannedPage, ScannerDevice,
};
pub use tts::{list_local_voices, TtsController, TtsSpeakRequest, TtsVoice};
