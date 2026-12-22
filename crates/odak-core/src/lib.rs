pub mod atomic_save;
pub mod document;
pub mod error;
pub mod ocg;
pub mod outlines;
pub mod pdf_string;
pub mod undo;

pub use atomic_save::{save_document_atomic, save_document_atomic_with_options, SaveReport};
pub use document::{DocumentMetadata, DocumentSummary, PageGeometry, PdfSession};
pub use error::CoreError;
pub use ocg::{
    create_ocg_layer, merge_layers, read_ocg_layers, set_layer_locked, set_layer_visibility,
    OcgLayer,
};
pub use outlines::{new_bookmark, read_bookmarks, write_bookmarks, BookmarkDestType, BookmarkNode};
pub use pdf_string::{
    decode_pdf_text_string, encode_pdf_date, encode_pdf_text_string, object_to_text,
    pdf_text_object,
};
pub use undo::{DocumentCommand, DocumentTransaction, ObjectDiff, UndoManager};
