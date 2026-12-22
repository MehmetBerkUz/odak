pub mod checker;
pub mod error;
pub mod model;
pub mod reading_order;
pub mod struct_tree;

pub use checker::{
    autofix_pdf_ua_issues, check_pdf_ua_compliance, export_accessibility_report_html,
};
pub use error::AccessibilityError;
pub use model::{
    AccessibilityCategory, AccessibilityIssue, AccessibilityReport, AccessibilitySeverity,
    AddTagRequest, AutoTagOptions, ReadingOrderSentence, StructRole, StructTagNode,
    TagUpdateRequest,
};
pub use reading_order::{
    detect_sentence_language, extract_document_reading_sentences, extract_page_reading_sentences,
    split_turkish_sentences,
};
pub use struct_tree::{
    add_structure_tag, auto_tag_document, delete_structure_tag, read_structure_tree,
    reorder_structure_tag, set_document_accessibility_meta, update_structure_tag,
};
