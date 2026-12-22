pub mod error;
pub mod flatten;
pub mod icc;
pub mod optimize;
mod pdf_util;
pub mod preflight;
pub mod standards;

pub use error::OptimizePreflightError;
pub use flatten::{flatten_document, FlattenOptions, FlattenReport};
pub use icc::{
    embed_icc_profile_stream_in_tx, get_icc_environment_status, load_icc_bytes, locate_icc_profile,
    set_output_intent_in_tx, ColorRenderingIntent, IccEnvironmentStatus, RgbToCmykConverter,
    DEFAULT_CMYK_FILENAME, DEFAULT_SRGB_FILENAME,
};
pub use optimize::{
    build_save_options, estimate_pdf_size_bytes, optimize_document,
    save_session_with_optimization_options, ImageRecompressionMode, OptimizeOptions,
    OptimizeReport,
};
pub use preflight::{
    export_preflight_report_html, run_preflight_check, PreflightCategory, PreflightIssue,
    PreflightOptions, PreflightProfile, PreflightSeverity, PreflightSummary,
};
pub use standards::{
    apply_preflight_autofix, convert_to_pdf_a, convert_to_pdf_x, PdfAConformance,
    PdfAConvertOptions, PdfXConformance, PdfXConvertOptions, StandardConversionReport,
};
