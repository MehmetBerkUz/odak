pub mod ast;
pub mod error;
pub mod headers_watermarks;
pub mod links_media;
pub mod object_edit;
pub mod text_edit;

pub use ast::{
    parse_page_editable_model, EditableImage, EditableParagraph, EditablePath, FlowChain,
    FlowFrame, PageEditableModel, TextAlignment, TextStyleSpec,
};
pub use error::EditError;
pub use headers_watermarks::{
    apply_background, apply_headers_footers, apply_watermark, remove_backgrounds,
    remove_headers_footers, remove_watermarks, BackgroundConfig, BackgroundContent,
    HeaderFooterConfig, PageRangeSpec, WatermarkConfig, WatermarkContent, WatermarkLayer,
};
pub use links_media::{
    add_hyperlink, delete_hyperlink, delete_multimedia, embed_multimedia, extract_multimedia_bytes,
    list_hyperlinks, list_multimedia, HyperlinkInfo, HyperlinkTarget, MultimediaInfo,
    MultimediaKind,
};
pub use object_edit::{
    align_objects, crop_image, delete_object, insert_image, insert_vector_shape, replace_image,
    transform_image, transform_path, AlignmentKind, VectorShapeKind, VectorShapeSpec,
};
pub use text_edit::{
    add_text_block, edit_flow_chain, edit_paragraph, join_text_blocks, link_text_blocks,
    unlink_text_blocks,
};
