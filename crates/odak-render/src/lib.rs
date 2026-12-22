pub mod error;
pub mod folder_indexer;
pub mod ocg_filter;
pub mod renderer;
pub mod text;

pub use error::RenderError;
pub use folder_indexer::{index_local_folder, FolderIndexReport};
pub use ocg_filter::{build_ocg_filtered_pdf_bytes, hidden_ocg_ids};
pub use renderer::{PdfRenderEngine, RenderBackendKind, RenderedImage, TileCache, TileRequest};
pub use text::{
    extract_all_pages_text, extract_page_text, extract_reflow_blocks, load_font_decoder,
    resolve_resources, search_document, DocumentSearchHit, FontDecoder, PageTextContent,
    ReflowBlock, ReflowBlockKind, TextSpan,
};
