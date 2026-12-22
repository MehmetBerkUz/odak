pub mod embedder;
pub mod error;
pub mod registry;
pub mod shaper;

pub use embedder::{
    collect_used_glyphs, embed_subset_font_in_tx, encode_shaped_line_to_tj, EmbeddedFontHandle,
};
pub use error::FontError;
pub use registry::{FontRegistry, FontStyle, ResolvedFont};
pub use shaper::{shape_text_tr, wrap_paragraph_tr, ShapedGlyph, ShapedLine};
