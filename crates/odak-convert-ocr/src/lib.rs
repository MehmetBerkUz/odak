pub mod docx;
pub mod error;
pub mod from_files;
pub mod html;
pub mod images;
pub mod layout;
pub mod ocr;
pub mod office_bridge;
pub mod pdf_builder;
pub mod pptx;
pub mod xlsx;
pub mod xml_util;
pub mod zip_io;

pub use docx::{docx_to_pdf_session, pdf_to_docx, DocxExportOptions};
pub use error::ConvertOcrError;
pub use from_files::{convert_file_to_pdf_session, convert_files_to_pdf_session, ToPdfOptions};
pub use html::{html_to_pdf_session, pdf_to_html, HtmlExportMode, HtmlExportOptions};
pub use images::{
    images_to_pdf_session, pdf_to_images, write_multipage_tiff_rgb8, ImageExportFormat,
    ImageExportOptions, ImageExportReport,
};
pub use ocr::{
    adaptive_sauvola_enhance, denoise_median_3x3, estimate_skew_angle_deg,
    get_ocr_environment_status, locate_tessdata_dir, locate_tesseract_binary,
    rotate_gray_bilinear_white, run_ocr_on_document, OcrEnvironmentStatus, OcrLanguage, OcrOptions,
    OcrOutputMode, OcrReport,
};
pub use office_bridge::{
    detect_local_office_engines, try_local_office_to_pdf, ConversionReport,
    ConvertEnginePreference, LocalOfficeCapabilities, PdfPageFitMode,
};
pub use pptx::{pdf_to_pptx, pptx_to_pdf_session, PptxExportMode, PptxExportOptions};
pub use xlsx::{pdf_to_xlsx, xlsx_to_pdf_session, XlsxExportOptions, XlsxSheetMode};
