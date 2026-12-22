pub mod bates;
pub mod cloner;
pub mod crop_resize;
pub mod error;
pub mod merge_split;
pub mod organize;
pub mod replace_insert;

pub use bates::{
    apply_bates_numbering, apply_bates_to_files, format_bates_label, remove_bates_numbering,
    BatesApplyResult, BatesBatchReport, BatesConfig, BatesFileEntry, BatesPosition,
};
pub use cloner::parse_page_range_expression;
pub use crop_resize::{
    crop_pages, resize_pages, CropSpec, PageOrientation, PageRangeFilter, StandardPageSize,
};
pub use error::PagesError;
pub use merge_split::{
    append_files_to_session, merge_files_to_session, split_document, MergeReport,
    MergeSourceInput, SplitFileEntry, SplitMode, SplitReport,
};
pub use organize::{
    delete_pages, duplicate_pages, extract_pages_to_file, extract_pages_to_session,
    reorder_pages, rotate_pages,
};
pub use replace_insert::{
    insert_blank_pages, insert_scanned_page, replace_pages_preserving_links,
};
