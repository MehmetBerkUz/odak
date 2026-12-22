pub mod appearance;
pub mod attachments;
pub mod compare;
pub mod crud;
pub mod error;
pub mod measure;
pub mod model;
pub mod stamps;
pub mod summary;
pub mod xfdf;

pub use appearance::compute_quads_for_rect;
pub use attachments::{
    add_document_attachment, add_page_attachment, delete_attachment, extract_attachment_bytes,
    list_attachments, AttachmentScope, EmbeddedAttachmentInfo,
};
pub use compare::{
    compare_documents, export_compare_report_html, export_compare_report_pdf,
    render_compare_page_pair, CompareOptions, ComparePageRenderPair, CompareReport,
    FormattingDiffItem, PageCompareResult, PageCompareStatus, TextDiffItem, TextDiffKind,
};
pub use crud::{
    add_callout, add_ink_drawing, add_shape_annotation, add_sticky_note, add_text_markup,
    delete_annotation, list_annotations, reply_to_annotation, update_annotation,
};
pub use error::AnnotError;
pub use measure::{
    add_area_measurement, add_distance_measurement, add_perimeter_measurement,
    calibrate_scale_from_segment, format_measurement_tr, get_page_scale, set_page_scale,
};
pub use model::{
    filter_and_sort_annotations, AnnotationFilter, AnnotationKind, AnnotationRecord,
    AnnotationSortBy, CalloutRequest, DynamicStampPreset, InkRequest, LineEndingStyle, MeasureUnit,
    PageScaleCalibration, ReviewState, ShapeRequest, StickyNoteIcon, StickyNoteRequest,
    TextMarkupRequest, UpdateAnnotationRequest,
};
pub use stamps::{add_dynamic_stamp, add_image_stamp, DynamicStampRequest, ImageStampRequest};
pub use summary::{export_comment_summary, CommentSummaryFormat, SummaryExportReport};
pub use xfdf::{export_annotations_xfdf, import_annotations_xfdf, XfdfImportMode, XfdfImportReport};
