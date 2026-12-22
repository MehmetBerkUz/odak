use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, RwLock};

use base64::engine::general_purpose::STANDARD as BASE64_STD;
use base64::Engine;
use odak_annot::{
    add_area_measurement, add_callout, add_distance_measurement, add_document_attachment,
    add_dynamic_stamp, add_image_stamp, add_ink_drawing, add_page_attachment,
    add_perimeter_measurement, add_shape_annotation, add_sticky_note, add_text_markup,
    calibrate_scale_from_segment, compare_documents, delete_annotation, delete_attachment,
    export_annotations_xfdf, export_comment_summary, export_compare_report_html,
    export_compare_report_pdf, extract_attachment_bytes, filter_and_sort_annotations,
    get_page_scale, import_annotations_xfdf, list_annotations, list_attachments,
    render_compare_page_pair, reply_to_annotation, set_page_scale, update_annotation,
    AnnotationFilter, AnnotationRecord, AnnotationSortBy, CalloutRequest, CommentSummaryFormat,
    CompareOptions, CompareReport, DynamicStampRequest, EmbeddedAttachmentInfo, ImageStampRequest,
    InkRequest, MeasureUnit, PageScaleCalibration, ShapeRequest, StickyNoteRequest,
    SummaryExportReport, TextMarkupRequest, UpdateAnnotationRequest, XfdfImportMode,
    XfdfImportReport,
};
use odak_convert_ocr::{
    convert_file_to_pdf_session, convert_files_to_pdf_session, detect_local_office_engines,
    get_ocr_environment_status, pdf_to_docx, pdf_to_html, pdf_to_images, pdf_to_pptx, pdf_to_xlsx,
    run_ocr_on_document, ConversionReport, DocxExportOptions, HtmlExportOptions,
    ImageExportOptions, ImageExportReport, LocalOfficeCapabilities, OcrEnvironmentStatus,
    OcrOptions, OcrReport, PptxExportOptions, ToPdfOptions, XlsxExportOptions,
};
use odak_core::{
    create_ocg_layer, merge_layers, read_bookmarks, read_ocg_layers, set_layer_locked,
    set_layer_visibility, write_bookmarks, BookmarkNode, DocumentMetadata, DocumentSummary,
    OcgLayer, PdfSession, SaveReport,
};
use odak_fonts::FontRegistry;
use odak_pages::{
    append_files_to_session, apply_bates_numbering, apply_bates_to_files, crop_pages,
    delete_pages, duplicate_pages, extract_pages_to_file, extract_pages_to_session,
    insert_blank_pages, insert_scanned_page, merge_files_to_session, remove_bates_numbering,
    reorder_pages, replace_pages_preserving_links, resize_pages, rotate_pages, split_document,
    BatesApplyResult, BatesBatchReport, BatesConfig, CropSpec, MergeReport, MergeSourceInput,
    PageOrientation, PageRangeFilter, SplitMode, SplitReport, StandardPageSize,
};
use odak_platform_win::{
    list_local_scanners, load_scanned_image_file, scan_single_page, ScanOptions, ScannerDevice,
};
use odak_render::{
    build_ocg_filtered_pdf_bytes, extract_page_text, extract_reflow_blocks, index_local_folder,
    search_document, DocumentSearchHit, FolderIndexReport, PdfRenderEngine, ReflowBlock, TextSpan,
    TileRequest,
};
use odak_stream_editor::{
    add_hyperlink, add_text_block, align_objects, apply_background, apply_headers_footers,
    apply_watermark, crop_image, delete_hyperlink, delete_multimedia, delete_object,
    edit_flow_chain, edit_paragraph, embed_multimedia, extract_multimedia_bytes, insert_image,
    insert_vector_shape, join_text_blocks, link_text_blocks, parse_page_editable_model,
    remove_backgrounds, remove_headers_footers, remove_watermarks, replace_image, transform_image,
    transform_path, unlink_text_blocks, AlignmentKind, BackgroundConfig, BackgroundContent,
    FlowChain, FlowFrame, HeaderFooterConfig, HyperlinkInfo, HyperlinkTarget, MultimediaInfo,
    MultimediaKind, PageEditableModel, PageRangeSpec, TextStyleSpec, VectorShapeSpec,
    WatermarkConfig, WatermarkContent, WatermarkLayer,
};
use odak_tr_locale::{FolderIndex, FolderSearchHit, IndexStats, SearchOptions};
use serde::{Deserialize, Serialize};
use tauri::{Manager, State};

pub struct AppState {
    pub documents: RwLock<HashMap<String, PdfSession>>,
    pub folder_index: Mutex<FolderIndex>,
    pub render_engine: PdfRenderEngine,
    pub font_registry: FontRegistry,
    pub tts_controller: odak_platform_win::TtsController,
}

impl AppState {
    pub fn new(index_path: Option<PathBuf>) -> Self {
        let folder_index = index_path
            .as_deref()
            .and_then(|p| FolderIndex::open(p).ok())
            .unwrap_or_else(|| {
                FolderIndex::open_in_memory().expect("SQLite bellek dizini açılamadı")
            });
        Self {
            documents: RwLock::new(HashMap::new()),
            folder_index: Mutex::new(folder_index),
            render_engine: PdfRenderEngine::default(),
            font_registry: FontRegistry::new(),
            tts_controller: odak_platform_win::TtsController::new(),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct MutationOutcome {
    pub summary: DocumentSummary,
    pub action_label: String,
}

#[derive(Debug, Serialize)]
pub struct CreateLayerOutcome {
    pub object_id: (u32, u16),
    pub layers: Vec<OcgLayer>,
    pub summary: DocumentSummary,
}

#[derive(Debug, Serialize)]
pub struct LayersOutcome {
    pub layers: Vec<OcgLayer>,
    pub summary: DocumentSummary,
}

#[derive(Debug, Serialize)]
pub struct RenderedPageData {
    pub width: u32,
    pub height: u32,
    pub png_base64: String,
}

#[derive(Debug, Serialize)]
pub struct EditPageOutcome {
    pub summary: DocumentSummary,
    pub model: PageEditableModel,
}

#[derive(Debug, Serialize)]
pub struct EditFlowOutcome {
    pub summary: DocumentSummary,
    pub chain: FlowChain,
}

#[derive(Debug, Serialize)]
pub struct HyperlinkOutcome {
    pub summary: DocumentSummary,
    pub link: HyperlinkInfo,
}

#[derive(Debug, Serialize)]
pub struct MultimediaOutcome {
    pub summary: DocumentSummary,
    pub media: MultimediaInfo,
}

#[derive(Debug, Serialize)]
pub struct ExtractedMultimediaData {
    pub filename: String,
    pub mime_type: String,
    pub base64_data: String,
}

#[derive(Debug, Deserialize)]
pub struct WatermarkRequest {
    pub is_image: bool,
    pub text: Option<String>,
    pub font_family: Option<String>,
    pub font_size: Option<f32>,
    pub color_rgb: Option<[f32; 3]>,
    pub image_path: Option<String>,
    pub image_scale: Option<f32>,
    pub opacity: f32,
    pub angle_deg: f32,
    pub layer: WatermarkLayer,
    pub page_range: PageRangeSpec,
}

#[derive(Debug, Deserialize)]
pub struct BackgroundRequest {
    pub is_image: bool,
    pub color_rgb: Option<[f32; 3]>,
    pub image_path: Option<String>,
    pub opacity: Option<f32>,
    pub page_range: PageRangeSpec,
}

#[derive(Debug, Serialize)]
pub struct AppendMergeOutcome {
    pub summary: DocumentSummary,
    pub report: MergeReport,
}

#[derive(Debug, Serialize)]
pub struct ReplacePagesOutcome {
    pub summary: DocumentSummary,
    pub replaced_count: u32,
}

#[derive(Debug, Serialize)]
pub struct PageOpOutcome {
    pub summary: DocumentSummary,
    pub affected_pages: u32,
}

#[derive(Debug, Serialize)]
pub struct BatesSingleOutcome {
    pub summary: DocumentSummary,
    pub result: BatesApplyResult,
}

#[derive(Debug, Serialize)]
pub struct AnnotMutationOutcome {
    pub summary: DocumentSummary,
    pub annotation: AnnotationRecord,
}

#[derive(Debug, Serialize)]
pub struct AnnotDeleteOutcome {
    pub summary: DocumentSummary,
    pub deleted_ids: Vec<(u32, u16)>,
}

#[derive(Debug, Serialize)]
pub struct PageScaleOutcome {
    pub summary: DocumentSummary,
    pub calibration: PageScaleCalibration,
}

#[derive(Debug, Serialize)]
pub struct AttachmentMutationOutcome {
    pub summary: DocumentSummary,
    pub attachment: EmbeddedAttachmentInfo,
}

#[derive(Debug, Serialize)]
pub struct AttachmentDeleteOutcome {
    pub summary: DocumentSummary,
    pub deleted: bool,
}

#[derive(Debug, Serialize)]
pub struct XfdfImportOutcome {
    pub summary: DocumentSummary,
    pub report: XfdfImportReport,
}

#[derive(Debug, Deserialize)]
pub enum CompareSource {
    OpenDoc { doc_id: String },
    FilePath { path: String },
}

#[derive(Debug, Serialize)]
pub struct ComparePageRenderPairBase64 {
    pub page_number: u32,
    pub old_png_base64: String,
    pub new_png_base64: String,
    pub diff_overlay_png_base64: String,
    pub diff_ratio: f32,
}

#[derive(Debug, Deserialize)]
pub enum CompareReportFormat {
    Pdf,
    Html,
}

#[derive(Debug, Serialize)]
pub struct ConvertToPdfOutcome {
    pub summary: Option<DocumentSummary>,
    pub report: ConversionReport,
}

#[derive(Debug, Serialize)]
pub struct OcrRunOutcome {
    pub summary: DocumentSummary,
    pub report: OcrReport,
}

static MERGE_TMP_SEQ: AtomicU64 = AtomicU64::new(1);

struct MergeTempGuard(Option<PathBuf>);
impl Drop for MergeTempGuard {
    fn drop(&mut self) {
        if let Some(dir) = &self.0 {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

fn prepare_merge_sources(
    sources: &[MergeSourceInput],
    font_registry: &FontRegistry,
) -> Result<(Vec<MergeSourceInput>, MergeTempGuard), String> {
    let mut prepared = Vec::with_capacity(sources.len());
    let mut tmp_dir: Option<PathBuf> = None;

    for (idx, src) in sources.iter().enumerate() {
        let ext = src
            .path
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();

        if matches!(
            ext.as_str(),
            "docx" | "xlsx" | "pptx" | "html" | "htm" | "tif" | "tiff"
        ) {
            let dir = if let Some(d) = &tmp_dir {
                d.clone()
            } else {
                let seq = MERGE_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
                let created = std::env::temp_dir().join(format!(
                    "odak_merge_conv_{}_{}",
                    std::process::id(),
                    seq
                ));
                std::fs::create_dir_all(&created).map_err(|e| e.to_string())?;
                tmp_dir = Some(created.clone());
                created
            };

            let (mut sess, _) =
                convert_file_to_pdf_session(&src.path, &ToPdfOptions::default(), font_registry)
                    .map_err(|e| e.to_string())?;
            let tmp_pdf = dir.join(format!("merged_part_{idx}.pdf"));
            sess.save_as(&tmp_pdf).map_err(|e| e.to_string())?;

            let fallback_title = src
                .path
                .file_stem()
                .and_then(|s| s.to_str())
                .map(|s| s.to_string());
            let bookmark_title = src
                .bookmark_title
                .as_ref()
                .filter(|t| !t.trim().is_empty())
                .cloned()
                .or(fallback_title);

            prepared.push(MergeSourceInput {
                path: tmp_pdf,
                bookmark_title,
            });
        } else {
            prepared.push(src.clone());
        }
    }

    Ok((prepared, MergeTempGuard(tmp_dir)))
}

fn doc_not_found(id: &str) -> String {
    format!("Açık belge oturumu bulunamadı: {id}")
}

#[tauri::command]
fn create_blank_document(
    state: State<'_, AppState>,
    width_pt: Option<f32>,
    height_pt: Option<f32>,
) -> Result<DocumentSummary, String> {
    let w = width_pt.unwrap_or(595.28);
    let h = height_pt.unwrap_or(841.89);
    let session = PdfSession::create_blank(w, h);
    let summary = session.summary();
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    docs.insert(summary.id.clone(), session);
    Ok(summary)
}

#[tauri::command]
fn open_document(state: State<'_, AppState>, path: String) -> Result<DocumentSummary, String> {
    let session = PdfSession::open(&PathBuf::from(&path)).map_err(|e| e.to_string())?;
    let summary = session.summary();
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    docs.insert(summary.id.clone(), session);
    Ok(summary)
}

#[tauri::command]
fn close_document(state: State<'_, AppState>, doc_id: String) -> Result<(), String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    docs.remove(&doc_id);
    state.render_engine.invalidate_document(&doc_id);
    Ok(())
}

#[tauri::command]
fn save_document(state: State<'_, AppState>, doc_id: String) -> Result<SaveReport, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs
        .get_mut(&doc_id)
        .ok_or_else(|| doc_not_found(&doc_id))?;
    session.save().map_err(|e| e.to_string())
}

#[tauri::command]
fn save_document_as(
    state: State<'_, AppState>,
    doc_id: String,
    path: String,
) -> Result<SaveReport, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs
        .get_mut(&doc_id)
        .ok_or_else(|| doc_not_found(&doc_id))?;
    session
        .save_as(&PathBuf::from(path))
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn get_document_summary(
    state: State<'_, AppState>,
    doc_id: String,
) -> Result<DocumentSummary, String> {
    let docs = state.documents.read().map_err(|e| e.to_string())?;
    let session = docs.get(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    Ok(session.summary())
}

#[tauri::command]
fn undo_document(state: State<'_, AppState>, doc_id: String) -> Result<MutationOutcome, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs
        .get_mut(&doc_id)
        .ok_or_else(|| doc_not_found(&doc_id))?;
    let action_label = session.undo().map_err(|e| e.to_string())?;
    state.render_engine.invalidate_document(&doc_id);
    Ok(MutationOutcome {
        summary: session.summary(),
        action_label,
    })
}

#[tauri::command]
fn redo_document(state: State<'_, AppState>, doc_id: String) -> Result<MutationOutcome, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs
        .get_mut(&doc_id)
        .ok_or_else(|| doc_not_found(&doc_id))?;
    let action_label = session.redo().map_err(|e| e.to_string())?;
    state.render_engine.invalidate_document(&doc_id);
    Ok(MutationOutcome {
        summary: session.summary(),
        action_label,
    })
}

#[tauri::command]
fn get_metadata(state: State<'_, AppState>, doc_id: String) -> Result<DocumentMetadata, String> {
    let docs = state.documents.read().map_err(|e| e.to_string())?;
    let session = docs.get(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    Ok(session.metadata())
}

#[tauri::command]
fn set_metadata(
    state: State<'_, AppState>,
    doc_id: String,
    metadata: DocumentMetadata,
) -> Result<DocumentSummary, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs
        .get_mut(&doc_id)
        .ok_or_else(|| doc_not_found(&doc_id))?;
    session.set_metadata(metadata).map_err(|e| e.to_string())?;
    Ok(session.summary())
}

#[tauri::command]
fn get_bookmarks(state: State<'_, AppState>, doc_id: String) -> Result<Vec<BookmarkNode>, String> {
    let docs = state.documents.read().map_err(|e| e.to_string())?;
    let session = docs.get(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    Ok(read_bookmarks(&session.doc))
}

#[tauri::command]
fn save_bookmarks(
    state: State<'_, AppState>,
    doc_id: String,
    bookmarks: Vec<BookmarkNode>,
) -> Result<DocumentSummary, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs
        .get_mut(&doc_id)
        .ok_or_else(|| doc_not_found(&doc_id))?;
    write_bookmarks(session, &bookmarks).map_err(|e| e.to_string())?;
    Ok(session.summary())
}

#[tauri::command]
fn get_ocg_layers(state: State<'_, AppState>, doc_id: String) -> Result<Vec<OcgLayer>, String> {
    let docs = state.documents.read().map_err(|e| e.to_string())?;
    let session = docs.get(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    Ok(read_ocg_layers(&session.doc))
}

#[tauri::command]
fn create_ocg_layer_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    name: String,
    visible: bool,
) -> Result<CreateLayerOutcome, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs
        .get_mut(&doc_id)
        .ok_or_else(|| doc_not_found(&doc_id))?;
    let object_id = create_ocg_layer(session, &name, visible).map_err(|e| e.to_string())?;
    let layers = read_ocg_layers(&session.doc);
    Ok(CreateLayerOutcome {
        object_id,
        layers,
        summary: session.summary(),
    })
}

#[tauri::command]
fn set_ocg_visibility(
    state: State<'_, AppState>,
    doc_id: String,
    object_id: (u32, u16),
    visible: bool,
) -> Result<LayersOutcome, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs
        .get_mut(&doc_id)
        .ok_or_else(|| doc_not_found(&doc_id))?;
    set_layer_visibility(session, object_id, visible).map_err(|e| e.to_string())?;
    let layers = read_ocg_layers(&session.doc);
    Ok(LayersOutcome {
        layers,
        summary: session.summary(),
    })
}

#[tauri::command]
fn set_ocg_locked(
    state: State<'_, AppState>,
    doc_id: String,
    object_id: (u32, u16),
    locked: bool,
) -> Result<LayersOutcome, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs
        .get_mut(&doc_id)
        .ok_or_else(|| doc_not_found(&doc_id))?;
    set_layer_locked(session, object_id, locked).map_err(|e| e.to_string())?;
    let layers = read_ocg_layers(&session.doc);
    Ok(LayersOutcome {
        layers,
        summary: session.summary(),
    })
}

#[tauri::command]
fn merge_ocg_layers(
    state: State<'_, AppState>,
    doc_id: String,
    source_ids: Vec<(u32, u16)>,
    target_id: (u32, u16),
) -> Result<LayersOutcome, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs
        .get_mut(&doc_id)
        .ok_or_else(|| doc_not_found(&doc_id))?;
    merge_layers(session, &source_ids, target_id).map_err(|e| e.to_string())?;
    let layers = read_ocg_layers(&session.doc);
    Ok(LayersOutcome {
        layers,
        summary: session.summary(),
    })
}

#[tauri::command]
fn render_page_png_base64(
    state: State<'_, AppState>,
    doc_id: String,
    page_number: u32,
    dpi: f32,
    clip_px: Option<[u32; 4]>,
) -> Result<RenderedPageData, String> {
    let docs = state.documents.read().map_err(|e| e.to_string())?;
    let session = docs.get(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    let pdf_bytes = build_ocg_filtered_pdf_bytes(&session.doc).map_err(|e| e.to_string())?;
    let req = TileRequest {
        page_number,
        dpi,
        clip_px,
    };
    let img = state
        .render_engine
        .render_page(&pdf_bytes, &req)
        .map_err(|e| e.to_string())?;
    let png = img.to_png_bytes().map_err(|e| e.to_string())?;
    Ok(RenderedPageData {
        width: img.width,
        height: img.height,
        png_base64: BASE64_STD.encode(&png),
    })
}

#[tauri::command]
fn render_thumbnail_base64(
    state: State<'_, AppState>,
    doc_id: String,
    page_number: u32,
    max_width_px: u32,
) -> Result<RenderedPageData, String> {
    let docs = state.documents.read().map_err(|e| e.to_string())?;
    let session = docs.get(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    let pdf_bytes = build_ocg_filtered_pdf_bytes(&session.doc).map_err(|e| e.to_string())?;
    let img = state
        .render_engine
        .render_thumbnail(&pdf_bytes, page_number, max_width_px)
        .map_err(|e| e.to_string())?;
    let png = img.to_png_bytes().map_err(|e| e.to_string())?;
    Ok(RenderedPageData {
        width: img.width,
        height: img.height,
        png_base64: BASE64_STD.encode(&png),
    })
}

#[tauri::command]
fn search_current_document(
    state: State<'_, AppState>,
    doc_id: String,
    query: String,
    options: SearchOptions,
) -> Result<Vec<DocumentSearchHit>, String> {
    let docs = state.documents.read().map_err(|e| e.to_string())?;
    let session = docs.get(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    search_document(&session.doc, &query, &options).map_err(|e| e.to_string())
}

#[tauri::command]
fn get_reflow_content(
    state: State<'_, AppState>,
    doc_id: String,
    page_number: Option<u32>,
) -> Result<Vec<ReflowBlock>, String> {
    let docs = state.documents.read().map_err(|e| e.to_string())?;
    let session = docs.get(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    let range = page_number.map(|p| (p, p));
    Ok(extract_reflow_blocks(&session.doc, range))
}

#[tauri::command]
fn index_folder(
    state: State<'_, AppState>,
    folder_path: String,
) -> Result<FolderIndexReport, String> {
    let mut idx = state.folder_index.lock().map_err(|e| e.to_string())?;
    index_local_folder(&mut idx, &PathBuf::from(&folder_path)).map_err(|e| e.to_string())
}

#[tauri::command]
fn get_folder_index_stats(state: State<'_, AppState>) -> Result<IndexStats, String> {
    let idx = state.folder_index.lock().map_err(|e| e.to_string())?;
    idx.stats().map_err(|e| e.to_string())
}

#[tauri::command]
fn get_render_backend(state: State<'_, AppState>) -> String {
    state.render_engine.active_backend().as_str().to_string()
}

#[tauri::command]
fn search_folder_index(
    state: State<'_, AppState>,
    query: String,
    options: SearchOptions,
    limit: Option<usize>,
) -> Result<Vec<FolderSearchHit>, String> {
    let idx = state.folder_index.lock().map_err(|e| e.to_string())?;
    idx.search(&query, &options, limit.unwrap_or(100))
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn list_available_fonts(state: State<'_, AppState>) -> Vec<String> {
    state.font_registry.list_families()
}

#[tauri::command]
fn inspect_page_editable(
    state: State<'_, AppState>,
    doc_id: String,
    page_number: u32,
) -> Result<PageEditableModel, String> {
    let docs = state.documents.read().map_err(|e| e.to_string())?;
    let session = docs.get(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    parse_page_editable_model(&session.doc, page_number).map_err(|e| e.to_string())
}

#[tauri::command]
fn edit_paragraph_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    page_number: u32,
    block_id: String,
    new_text: String,
    style: TextStyleSpec,
) -> Result<EditPageOutcome, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    let model = edit_paragraph(
        session,
        page_number,
        &block_id,
        &new_text,
        &style,
        &state.font_registry,
    )
    .map_err(|e| e.to_string())?;
    Ok(EditPageOutcome {
        summary: session.summary(),
        model,
    })
}

#[tauri::command]
fn add_text_block_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    page_number: u32,
    rect: [f32; 4],
    text: String,
    style: TextStyleSpec,
) -> Result<EditPageOutcome, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    let model = add_text_block(
        session,
        page_number,
        rect,
        &text,
        &style,
        &state.font_registry,
    )
    .map_err(|e| e.to_string())?;
    Ok(EditPageOutcome {
        summary: session.summary(),
        model,
    })
}

#[tauri::command]
fn join_text_blocks_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    page_number: u32,
    block_ids: Vec<String>,
) -> Result<EditPageOutcome, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    let model = join_text_blocks(session, page_number, &block_ids, &state.font_registry)
        .map_err(|e| e.to_string())?;
    Ok(EditPageOutcome {
        summary: session.summary(),
        model,
    })
}

#[tauri::command]
fn link_text_blocks_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    frames: Vec<FlowFrame>,
    initial_text: String,
    style: TextStyleSpec,
) -> Result<EditFlowOutcome, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    let chain = link_text_blocks(
        session,
        frames,
        &initial_text,
        &style,
        &state.font_registry,
    )
    .map_err(|e| e.to_string())?;
    Ok(EditFlowOutcome {
        summary: session.summary(),
        chain,
    })
}

#[tauri::command]
fn edit_flow_chain_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    chain_id: String,
    new_text: String,
    style: TextStyleSpec,
) -> Result<EditFlowOutcome, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    let chain = edit_flow_chain(
        session,
        &chain_id,
        &new_text,
        &style,
        &state.font_registry,
    )
    .map_err(|e| e.to_string())?;
    Ok(EditFlowOutcome {
        summary: session.summary(),
        chain,
    })
}

#[tauri::command]
fn unlink_text_blocks_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    chain_id: String,
) -> Result<DocumentSummary, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    unlink_text_blocks(session, &chain_id).map_err(|e| e.to_string())?;
    Ok(session.summary())
}

#[tauri::command]
fn insert_image_from_file_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    page_number: u32,
    image_path: String,
    rect: [f32; 4],
) -> Result<EditPageOutcome, String> {
    let bytes = std::fs::read(&image_path)
        .map_err(|e| format!("Görsel dosyası okunamadı ({image_path}): {e}"))?;
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    let model = insert_image(session, page_number, &bytes, rect).map_err(|e| e.to_string())?;
    Ok(EditPageOutcome {
        summary: session.summary(),
        model,
    })
}

#[tauri::command]
fn transform_image_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    page_number: u32,
    node_id: String,
    new_rect: [f32; 4],
    rotation_deg: f32,
) -> Result<EditPageOutcome, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    let model = transform_image(session, page_number, &node_id, new_rect, rotation_deg)
        .map_err(|e| e.to_string())?;
    Ok(EditPageOutcome {
        summary: session.summary(),
        model,
    })
}

#[tauri::command]
fn crop_image_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    page_number: u32,
    node_id: String,
    crop_uv: [f32; 4],
) -> Result<EditPageOutcome, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    let model = crop_image(session, page_number, &node_id, crop_uv).map_err(|e| e.to_string())?;
    Ok(EditPageOutcome {
        summary: session.summary(),
        model,
    })
}

#[tauri::command]
fn replace_image_from_file_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    page_number: u32,
    node_id: String,
    image_path: String,
) -> Result<EditPageOutcome, String> {
    let bytes = std::fs::read(&image_path)
        .map_err(|e| format!("Yeni görsel dosyası okunamadı ({image_path}): {e}"))?;
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    let model =
        replace_image(session, page_number, &node_id, &bytes).map_err(|e| e.to_string())?;
    Ok(EditPageOutcome {
        summary: session.summary(),
        model,
    })
}

#[tauri::command]
fn insert_vector_shape_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    page_number: u32,
    spec: VectorShapeSpec,
) -> Result<EditPageOutcome, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    let model = insert_vector_shape(session, page_number, &spec).map_err(|e| e.to_string())?;
    Ok(EditPageOutcome {
        summary: session.summary(),
        model,
    })
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
fn transform_path_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    page_number: u32,
    node_id: String,
    dx: f32,
    dy: f32,
    scale_x: f32,
    scale_y: f32,
    rotation_deg: f32,
) -> Result<EditPageOutcome, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    let model = transform_path(
        session,
        page_number,
        &node_id,
        dx,
        dy,
        scale_x,
        scale_y,
        rotation_deg,
    )
    .map_err(|e| e.to_string())?;
    Ok(EditPageOutcome {
        summary: session.summary(),
        model,
    })
}

#[tauri::command]
fn delete_page_object_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    page_number: u32,
    node_id: String,
) -> Result<EditPageOutcome, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    let model = delete_object(session, page_number, &node_id).map_err(|e| e.to_string())?;
    Ok(EditPageOutcome {
        summary: session.summary(),
        model,
    })
}

#[tauri::command]
fn align_page_objects_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    page_number: u32,
    node_ids: Vec<String>,
    alignment: AlignmentKind,
) -> Result<EditPageOutcome, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    let model =
        align_objects(session, page_number, &node_ids, alignment).map_err(|e| e.to_string())?;
    Ok(EditPageOutcome {
        summary: session.summary(),
        model,
    })
}

#[tauri::command]
fn apply_headers_footers_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    config: HeaderFooterConfig,
) -> Result<DocumentSummary, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    apply_headers_footers(session, &config, &state.font_registry).map_err(|e| e.to_string())?;
    Ok(session.summary())
}

#[tauri::command]
fn remove_headers_footers_cmd(
    state: State<'_, AppState>,
    doc_id: String,
) -> Result<DocumentSummary, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    remove_headers_footers(session).map_err(|e| e.to_string())?;
    Ok(session.summary())
}

#[tauri::command]
fn apply_watermark_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    request: WatermarkRequest,
) -> Result<DocumentSummary, String> {
    let content = if request.is_image {
        let img_path = request
            .image_path
            .as_deref()
            .filter(|p| !p.trim().is_empty())
            .ok_or_else(|| "Görsel filigranı için dosya seçilmelidir.".to_string())?;
        let image_bytes = std::fs::read(img_path)
            .map_err(|e| format!("Filigran görseli okunamadı ({img_path}): {e}"))?;
        WatermarkContent::Image {
            image_bytes,
            scale: request.image_scale.unwrap_or(0.55),
        }
    } else {
        let text = request
            .text
            .unwrap_or_default()
            .trim()
            .to_string();
        if text.is_empty() {
            return Err("Filigran metni boş olamaz.".to_string());
        }
        WatermarkContent::Text {
            text,
            font_family: request
                .font_family
                .unwrap_or_else(|| "Liberation Sans".to_string()),
            font_size: request.font_size.unwrap_or(54.0),
            color_rgb: request.color_rgb.unwrap_or([0.55, 0.12, 0.12]),
        }
    };

    let cfg = WatermarkConfig {
        content,
        opacity: request.opacity,
        angle_deg: request.angle_deg,
        layer: request.layer,
        page_range: request.page_range,
    };

    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    apply_watermark(session, &cfg, &state.font_registry).map_err(|e| e.to_string())?;
    Ok(session.summary())
}

#[tauri::command]
fn remove_watermarks_cmd(
    state: State<'_, AppState>,
    doc_id: String,
) -> Result<DocumentSummary, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    remove_watermarks(session).map_err(|e| e.to_string())?;
    Ok(session.summary())
}

#[tauri::command]
fn apply_background_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    request: BackgroundRequest,
) -> Result<DocumentSummary, String> {
    let content = if request.is_image {
        let img_path = request
            .image_path
            .as_deref()
            .filter(|p| !p.trim().is_empty())
            .ok_or_else(|| "Arka plan görseli için dosya seçilmelidir.".to_string())?;
        let image_bytes = std::fs::read(img_path)
            .map_err(|e| format!("Arka plan görseli okunamadı ({img_path}): {e}"))?;
        BackgroundContent::Image {
            image_bytes,
            opacity: request.opacity.unwrap_or(0.25),
        }
    } else {
        BackgroundContent::SolidColor {
            color_rgb: request.color_rgb.unwrap_or([0.97, 0.96, 0.92]),
        }
    };

    let cfg = BackgroundConfig {
        content,
        page_range: request.page_range,
    };

    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    apply_background(session, &cfg).map_err(|e| e.to_string())?;
    Ok(session.summary())
}

#[tauri::command]
fn remove_backgrounds_cmd(
    state: State<'_, AppState>,
    doc_id: String,
) -> Result<DocumentSummary, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    remove_backgrounds(session).map_err(|e| e.to_string())?;
    Ok(session.summary())
}

#[tauri::command]
fn add_hyperlink_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    page_number: u32,
    rect: [f32; 4],
    target: HyperlinkTarget,
    border_rgb: Option<[f32; 3]>,
) -> Result<HyperlinkOutcome, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    let link =
        add_hyperlink(session, page_number, rect, target, border_rgb).map_err(|e| e.to_string())?;
    Ok(HyperlinkOutcome {
        summary: session.summary(),
        link,
    })
}

#[tauri::command]
fn delete_hyperlink_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    page_number: u32,
    annot_id: (u32, u16),
) -> Result<DocumentSummary, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    delete_hyperlink(session, page_number, annot_id).map_err(|e| e.to_string())?;
    Ok(session.summary())
}

fn detect_media_mime(path: &std::path::Path, kind: MultimediaKind) -> &'static str {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "ogg" | "oga" => "audio/ogg",
        "m4a" | "aac" => "audio/mp4",
        "mp4" | "m4v" => "video/mp4",
        "webm" => "video/webm",
        "obj" => "model/obj",
        "stl" => "model/stl",
        "u3d" => "model/u3d",
        _ => match kind {
            MultimediaKind::Audio => "audio/mpeg",
            MultimediaKind::Video => "video/mp4",
            MultimediaKind::Model3D => "model/obj",
        },
    }
}

#[tauri::command]
fn embed_multimedia_from_file_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    page_number: u32,
    rect: [f32; 4],
    kind: MultimediaKind,
    file_path: String,
) -> Result<MultimediaOutcome, String> {
    let path = PathBuf::from(&file_path);
    let file_bytes = std::fs::read(&path)
        .map_err(|e| format!("Multimedya dosyası okunamadı ({file_path}): {e}"))?;
    let filename = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("medya")
        .to_string();
    let mime_type = detect_media_mime(&path, kind);

    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    let media = embed_multimedia(
        session,
        page_number,
        rect,
        kind,
        &filename,
        mime_type,
        &file_bytes,
        &state.font_registry,
    )
    .map_err(|e| e.to_string())?;
    Ok(MultimediaOutcome {
        summary: session.summary(),
        media,
    })
}

#[tauri::command]
fn get_multimedia_base64_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    annot_id: (u32, u16),
) -> Result<ExtractedMultimediaData, String> {
    let docs = state.documents.read().map_err(|e| e.to_string())?;
    let session = docs.get(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    let (filename, mime_type, bytes) =
        extract_multimedia_bytes(&session.doc, annot_id).map_err(|e| e.to_string())?;
    Ok(ExtractedMultimediaData {
        filename,
        mime_type,
        base64_data: BASE64_STD.encode(&bytes),
    })
}

#[tauri::command]
fn delete_multimedia_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    page_number: u32,
    annot_id: (u32, u16),
) -> Result<DocumentSummary, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    delete_multimedia(session, page_number, annot_id).map_err(|e| e.to_string())?;
    Ok(session.summary())
}

#[tauri::command]
fn merge_files_to_new_doc_cmd(
    state: State<'_, AppState>,
    sources: Vec<MergeSourceInput>,
    add_bookmarks: bool,
    output_path: Option<String>,
) -> Result<DocumentSummary, String> {
    let (prepared, _guard) = prepare_merge_sources(&sources, &state.font_registry)?;
    let mut merged =
        merge_files_to_session(&prepared, add_bookmarks, &state.font_registry)
            .map_err(|e| e.to_string())?;
    if let Some(out) = output_path.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        merged
            .save_as(&PathBuf::from(out))
            .map_err(|e| e.to_string())?;
    }
    let summary = merged.summary();
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    docs.insert(summary.id.clone(), merged);
    Ok(summary)
}

#[tauri::command]
fn append_files_to_doc_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    sources: Vec<MergeSourceInput>,
    insert_after_page: Option<u32>,
    add_bookmarks: bool,
) -> Result<AppendMergeOutcome, String> {
    let (prepared, _guard) = prepare_merge_sources(&sources, &state.font_registry)?;
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    let report = append_files_to_session(
        session,
        &prepared,
        insert_after_page,
        add_bookmarks,
        &state.font_registry,
    )
    .map_err(|e| e.to_string())?;
    state.render_engine.invalidate_document(&doc_id);
    Ok(AppendMergeOutcome {
        summary: session.summary(),
        report,
    })
}

#[tauri::command]
fn split_document_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    output_dir: String,
    filename_prefix: String,
    mode: SplitMode,
) -> Result<SplitReport, String> {
    let docs = state.documents.read().map_err(|e| e.to_string())?;
    let session = docs.get(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    split_document(
        &session.doc,
        &PathBuf::from(&output_dir),
        &filename_prefix,
        &mode,
    )
    .map_err(|e| e.to_string())
}

#[tauri::command]
fn reorder_pages_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    new_order: Vec<u32>,
) -> Result<DocumentSummary, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    reorder_pages(session, &new_order).map_err(|e| e.to_string())?;
    state.render_engine.invalidate_document(&doc_id);
    Ok(session.summary())
}

#[tauri::command]
fn rotate_pages_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    page_numbers: Vec<u32>,
    delta_deg: i32,
) -> Result<DocumentSummary, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    rotate_pages(session, &page_numbers, delta_deg).map_err(|e| e.to_string())?;
    state.render_engine.invalidate_document(&doc_id);
    Ok(session.summary())
}

#[tauri::command]
fn delete_pages_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    page_numbers: Vec<u32>,
) -> Result<DocumentSummary, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    delete_pages(session, &page_numbers).map_err(|e| e.to_string())?;
    state.render_engine.invalidate_document(&doc_id);
    Ok(session.summary())
}

#[tauri::command]
fn duplicate_pages_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    page_numbers: Vec<u32>,
) -> Result<DocumentSummary, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    duplicate_pages(session, &page_numbers).map_err(|e| e.to_string())?;
    state.render_engine.invalidate_document(&doc_id);
    Ok(session.summary())
}

#[tauri::command]
fn extract_pages_to_new_doc_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    page_numbers: Vec<u32>,
) -> Result<DocumentSummary, String> {
    let extracted = {
        let docs = state.documents.read().map_err(|e| e.to_string())?;
        let session = docs.get(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
        extract_pages_to_session(&session.doc, &page_numbers).map_err(|e| e.to_string())?
    };
    let summary = extracted.summary();
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    docs.insert(summary.id.clone(), extracted);
    Ok(summary)
}

#[tauri::command]
fn extract_pages_to_file_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    page_numbers: Vec<u32>,
    output_path: String,
) -> Result<SaveReport, String> {
    let docs = state.documents.read().map_err(|e| e.to_string())?;
    let session = docs.get(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    extract_pages_to_file(&session.doc, &page_numbers, &PathBuf::from(&output_path))
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn replace_pages_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    target_start_page: u32,
    target_end_page: u32,
    source_pdf_path: String,
    source_start_page: u32,
) -> Result<ReplacePagesOutcome, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    let replaced_count = replace_pages_preserving_links(
        session,
        target_start_page,
        target_end_page,
        &PathBuf::from(&source_pdf_path),
        source_start_page,
    )
    .map_err(|e| e.to_string())?;
    state.render_engine.invalidate_document(&doc_id);
    Ok(ReplacePagesOutcome {
        summary: session.summary(),
        replaced_count,
    })
}

#[tauri::command]
fn insert_blank_pages_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    insert_after_page: u32,
    count: u32,
    size: StandardPageSize,
    orientation: PageOrientation,
) -> Result<DocumentSummary, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    insert_blank_pages(session, insert_after_page, count, size, orientation)
        .map_err(|e| e.to_string())?;
    state.render_engine.invalidate_document(&doc_id);
    Ok(session.summary())
}

#[tauri::command]
fn list_local_scanners_cmd() -> Result<Vec<ScannerDevice>, String> {
    list_local_scanners().map_err(|e| e.to_string())
}

#[tauri::command]
fn scan_and_insert_page_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    insert_after_page: u32,
    options: ScanOptions,
) -> Result<DocumentSummary, String> {
    let scanned = scan_single_page(&options).map_err(|e| e.to_string())?;
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    insert_scanned_page(session, insert_after_page, &scanned).map_err(|e| e.to_string())?;
    state.render_engine.invalidate_document(&doc_id);
    Ok(session.summary())
}

#[tauri::command]
fn insert_scanned_image_file_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    insert_after_page: u32,
    image_path: String,
    dpi: u32,
) -> Result<DocumentSummary, String> {
    let scanned =
        load_scanned_image_file(&PathBuf::from(&image_path), dpi).map_err(|e| e.to_string())?;
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    insert_scanned_page(session, insert_after_page, &scanned).map_err(|e| e.to_string())?;
    state.render_engine.invalidate_document(&doc_id);
    Ok(session.summary())
}

#[tauri::command]
fn crop_pages_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    spec: CropSpec,
    range: PageRangeFilter,
    update_media_box: bool,
) -> Result<PageOpOutcome, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    let affected_pages =
        crop_pages(session, &spec, &range, update_media_box).map_err(|e| e.to_string())?;
    state.render_engine.invalidate_document(&doc_id);
    Ok(PageOpOutcome {
        summary: session.summary(),
        affected_pages,
    })
}

#[tauri::command]
fn resize_pages_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    target_size: StandardPageSize,
    orientation: PageOrientation,
    scale_content: bool,
    range: PageRangeFilter,
) -> Result<PageOpOutcome, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    let affected_pages = resize_pages(session, target_size, orientation, scale_content, &range)
        .map_err(|e| e.to_string())?;
    state.render_engine.invalidate_document(&doc_id);
    Ok(PageOpOutcome {
        summary: session.summary(),
        affected_pages,
    })
}

#[tauri::command]
fn apply_bates_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    config: BatesConfig,
) -> Result<BatesSingleOutcome, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    let result = apply_bates_numbering(session, &config, &state.font_registry)
        .map_err(|e| e.to_string())?;
    state.render_engine.invalidate_document(&doc_id);
    Ok(BatesSingleOutcome {
        summary: session.summary(),
        result,
    })
}

#[tauri::command]
fn remove_bates_cmd(
    state: State<'_, AppState>,
    doc_id: String,
) -> Result<PageOpOutcome, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    let affected_pages = remove_bates_numbering(session).map_err(|e| e.to_string())?;
    state.render_engine.invalidate_document(&doc_id);
    Ok(PageOpOutcome {
        summary: session.summary(),
        affected_pages,
    })
}

#[tauri::command]
fn apply_bates_to_files_cmd(
    state: State<'_, AppState>,
    input_paths: Vec<String>,
    output_dir: String,
    config: BatesConfig,
) -> Result<BatesBatchReport, String> {
    let paths: Vec<PathBuf> = input_paths.into_iter().map(PathBuf::from).collect();
    apply_bates_to_files(
        &paths,
        &PathBuf::from(&output_dir),
        &config,
        &state.font_registry,
    )
    .map_err(|e| e.to_string())
}

// =========================================================================
// Faz 5 — Açıklamalar, Ölçümler, Türkçe Damgalar, Ekler, Karşılaştırma & XFDF
// =========================================================================

#[tauri::command]
fn list_annotations_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    page_number: Option<u32>,
    filter: Option<AnnotationFilter>,
    sort_by: Option<AnnotationSortBy>,
) -> Result<Vec<AnnotationRecord>, String> {
    let docs = state.documents.read().map_err(|e| e.to_string())?;
    let session = docs.get(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    let raw = list_annotations(&session.doc, page_number);
    Ok(filter_and_sort_annotations(
        &raw,
        filter.as_ref(),
        sort_by.unwrap_or(AnnotationSortBy::Page),
    ))
}

#[tauri::command]
fn get_page_text_spans_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    page_number: u32,
) -> Result<Vec<TextSpan>, String> {
    let docs = state.documents.read().map_err(|e| e.to_string())?;
    let session = docs.get(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    let pt = extract_page_text(&session.doc, page_number).map_err(|e| e.to_string())?;
    Ok(pt.spans)
}

#[tauri::command]
fn add_text_markup_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    req: TextMarkupRequest,
) -> Result<AnnotMutationOutcome, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    let annotation = add_text_markup(session, &req).map_err(|e| e.to_string())?;
    state.render_engine.invalidate_document(&doc_id);
    Ok(AnnotMutationOutcome {
        summary: session.summary(),
        annotation,
    })
}

#[tauri::command]
fn add_sticky_note_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    req: StickyNoteRequest,
) -> Result<AnnotMutationOutcome, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    let annotation = add_sticky_note(session, &req).map_err(|e| e.to_string())?;
    state.render_engine.invalidate_document(&doc_id);
    Ok(AnnotMutationOutcome {
        summary: session.summary(),
        annotation,
    })
}

#[tauri::command]
fn reply_to_annotation_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    page_number: u32,
    parent_annot_id: (u32, u16),
    author: String,
    contents: String,
) -> Result<AnnotMutationOutcome, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    let annotation = reply_to_annotation(session, page_number, parent_annot_id, &author, &contents)
        .map_err(|e| e.to_string())?;
    state.render_engine.invalidate_document(&doc_id);
    Ok(AnnotMutationOutcome {
        summary: session.summary(),
        annotation,
    })
}

#[tauri::command]
fn add_callout_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    req: CalloutRequest,
) -> Result<AnnotMutationOutcome, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    let annotation = add_callout(session, &state.font_registry, &req).map_err(|e| e.to_string())?;
    state.render_engine.invalidate_document(&doc_id);
    Ok(AnnotMutationOutcome {
        summary: session.summary(),
        annotation,
    })
}

#[tauri::command]
fn add_ink_drawing_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    req: InkRequest,
) -> Result<AnnotMutationOutcome, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    let annotation = add_ink_drawing(session, &req).map_err(|e| e.to_string())?;
    state.render_engine.invalidate_document(&doc_id);
    Ok(AnnotMutationOutcome {
        summary: session.summary(),
        annotation,
    })
}

#[tauri::command]
fn add_shape_annotation_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    req: ShapeRequest,
) -> Result<AnnotMutationOutcome, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    let annotation = add_shape_annotation(session, &req).map_err(|e| e.to_string())?;
    state.render_engine.invalidate_document(&doc_id);
    Ok(AnnotMutationOutcome {
        summary: session.summary(),
        annotation,
    })
}

#[tauri::command]
fn update_annotation_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    req: UpdateAnnotationRequest,
) -> Result<AnnotMutationOutcome, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    let annotation =
        update_annotation(session, &state.font_registry, &req).map_err(|e| e.to_string())?;
    state.render_engine.invalidate_document(&doc_id);
    Ok(AnnotMutationOutcome {
        summary: session.summary(),
        annotation,
    })
}

#[tauri::command]
fn delete_annotation_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    page_number: u32,
    annot_id: (u32, u16),
) -> Result<AnnotDeleteOutcome, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    let deleted_ids =
        delete_annotation(session, page_number, annot_id).map_err(|e| e.to_string())?;
    state.render_engine.invalidate_document(&doc_id);
    Ok(AnnotDeleteOutcome {
        summary: session.summary(),
        deleted_ids,
    })
}

#[tauri::command]
fn get_page_scale_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    page_number: u32,
) -> Result<PageScaleCalibration, String> {
    let docs = state.documents.read().map_err(|e| e.to_string())?;
    let session = docs.get(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    get_page_scale(&session.doc, page_number).map_err(|e| e.to_string())
}

#[tauri::command]
fn set_page_scale_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    page_number: u32,
    calibration: PageScaleCalibration,
    apply_to_all_pages: bool,
) -> Result<PageScaleOutcome, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    let cal = set_page_scale(session, page_number, &calibration, apply_to_all_pages)
        .map_err(|e| e.to_string())?;
    state.render_engine.invalidate_document(&doc_id);
    Ok(PageScaleOutcome {
        summary: session.summary(),
        calibration: cal,
    })
}

#[tauri::command]
fn calibrate_scale_from_segment_cmd(
    p1: [f32; 2],
    p2: [f32; 2],
    known_length: f64,
    unit: MeasureUnit,
    precision: u8,
) -> Result<PageScaleCalibration, String> {
    calibrate_scale_from_segment(p1, p2, known_length, unit, precision).map_err(|e| e.to_string())
}

#[allow(clippy::too_many_arguments)]
#[tauri::command]
fn add_distance_measurement_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    page_number: u32,
    p1: [f32; 2],
    p2: [f32; 2],
    color_rgb: [f32; 3],
    border_width: f32,
    opacity: f32,
    author: String,
    contents: Option<String>,
) -> Result<AnnotMutationOutcome, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    let annotation = add_distance_measurement(
        session,
        &state.font_registry,
        page_number,
        p1,
        p2,
        color_rgb,
        border_width,
        opacity,
        &author,
        contents.as_deref(),
    )
    .map_err(|e| e.to_string())?;
    state.render_engine.invalidate_document(&doc_id);
    Ok(AnnotMutationOutcome {
        summary: session.summary(),
        annotation,
    })
}

#[allow(clippy::too_many_arguments)]
#[tauri::command]
fn add_perimeter_measurement_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    page_number: u32,
    vertices: Vec<[f32; 2]>,
    color_rgb: [f32; 3],
    border_width: f32,
    opacity: f32,
    author: String,
    contents: Option<String>,
) -> Result<AnnotMutationOutcome, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    let annotation = add_perimeter_measurement(
        session,
        &state.font_registry,
        page_number,
        &vertices,
        color_rgb,
        border_width,
        opacity,
        &author,
        contents.as_deref(),
    )
    .map_err(|e| e.to_string())?;
    state.render_engine.invalidate_document(&doc_id);
    Ok(AnnotMutationOutcome {
        summary: session.summary(),
        annotation,
    })
}

#[allow(clippy::too_many_arguments)]
#[tauri::command]
fn add_area_measurement_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    page_number: u32,
    vertices: Vec<[f32; 2]>,
    color_rgb: [f32; 3],
    interior_rgb: Option<[f32; 3]>,
    border_width: f32,
    opacity: f32,
    author: String,
    contents: Option<String>,
) -> Result<AnnotMutationOutcome, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    let annotation = add_area_measurement(
        session,
        &state.font_registry,
        page_number,
        &vertices,
        color_rgb,
        interior_rgb,
        border_width,
        opacity,
        &author,
        contents.as_deref(),
    )
    .map_err(|e| e.to_string())?;
    state.render_engine.invalidate_document(&doc_id);
    Ok(AnnotMutationOutcome {
        summary: session.summary(),
        annotation,
    })
}

#[tauri::command]
fn add_dynamic_stamp_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    req: DynamicStampRequest,
) -> Result<AnnotMutationOutcome, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    let annotation =
        add_dynamic_stamp(session, &state.font_registry, &req).map_err(|e| e.to_string())?;
    state.render_engine.invalidate_document(&doc_id);
    Ok(AnnotMutationOutcome {
        summary: session.summary(),
        annotation,
    })
}

#[allow(clippy::too_many_arguments)]
#[tauri::command]
fn add_image_stamp_from_file_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    page_number: u32,
    image_path: String,
    rect: [f32; 4],
    opacity: f32,
    angle_deg: f32,
    author: String,
    contents: Option<String>,
) -> Result<AnnotMutationOutcome, String> {
    let p = PathBuf::from(&image_path);
    let bytes = std::fs::read(&p).map_err(|e| format!("Damga görseli okunamadı: {e}"))?;
    let filename = p
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "damga.png".to_string());
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    let annotation = add_image_stamp(
        session,
        &ImageStampRequest {
            page_number,
            image_bytes: bytes,
            filename,
            rect,
            opacity,
            angle_deg,
            author,
            contents,
        },
    )
    .map_err(|e| e.to_string())?;
    state.render_engine.invalidate_document(&doc_id);
    Ok(AnnotMutationOutcome {
        summary: session.summary(),
        annotation,
    })
}

#[tauri::command]
fn list_attachments_cmd(
    state: State<'_, AppState>,
    doc_id: String,
) -> Result<Vec<EmbeddedAttachmentInfo>, String> {
    let docs = state.documents.read().map_err(|e| e.to_string())?;
    let session = docs.get(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    Ok(list_attachments(&session.doc))
}

#[tauri::command]
fn add_document_attachment_from_file_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    file_path: String,
    description: String,
) -> Result<AttachmentMutationOutcome, String> {
    let p = PathBuf::from(&file_path);
    let bytes = std::fs::read(&p).map_err(|e| format!("Eklenecek dosya okunamadı: {e}"))?;
    let filename = p
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "ekli_dosya".to_string());
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    let attachment =
        add_document_attachment(session, &filename, &description, &bytes).map_err(|e| e.to_string())?;
    Ok(AttachmentMutationOutcome {
        summary: session.summary(),
        attachment,
    })
}

#[allow(clippy::too_many_arguments)]
#[tauri::command]
fn add_page_attachment_from_file_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    page_number: u32,
    point: [f32; 2],
    file_path: String,
    description: String,
    color_rgb: [f32; 3],
    author: String,
) -> Result<AnnotMutationOutcome, String> {
    let p = PathBuf::from(&file_path);
    let bytes = std::fs::read(&p).map_err(|e| format!("Eklenecek dosya okunamadı: {e}"))?;
    let filename = p
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "ekli_dosya".to_string());
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    let annotation = add_page_attachment(
        session,
        page_number,
        point,
        &filename,
        &description,
        &bytes,
        color_rgb,
        &author,
    )
    .map_err(|e| e.to_string())?;
    state.render_engine.invalidate_document(&doc_id);
    Ok(AnnotMutationOutcome {
        summary: session.summary(),
        annotation,
    })
}

#[tauri::command]
fn extract_attachment_to_file_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    filespec_or_annot_id: (u32, u16),
    output_path: String,
) -> Result<String, String> {
    let docs = state.documents.read().map_err(|e| e.to_string())?;
    let session = docs.get(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    let (_fname, bytes) =
        extract_attachment_bytes(&session.doc, filespec_or_annot_id).map_err(|e| e.to_string())?;
    let out = PathBuf::from(&output_path);
    if let Some(parent) = out.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::write(&out, &bytes).map_err(|e| format!("Ek dosya yazılamadı: {e}"))?;
    Ok(output_path)
}

#[tauri::command]
fn delete_attachment_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    filespec_id: (u32, u16),
    page_number: Option<u32>,
    annot_id: Option<(u32, u16)>,
) -> Result<AttachmentDeleteOutcome, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    delete_attachment(session, filespec_id, page_number, annot_id).map_err(|e| e.to_string())?;
    if page_number.is_some() {
        state.render_engine.invalidate_document(&doc_id);
    }
    Ok(AttachmentDeleteOutcome {
        summary: session.summary(),
        deleted: true,
    })
}

#[tauri::command]
fn compare_documents_cmd(
    state: State<'_, AppState>,
    old_source: CompareSource,
    new_source: CompareSource,
    options: CompareOptions,
) -> Result<CompareReport, String> {
    let old_file = match &old_source {
        CompareSource::FilePath { path } => {
            Some(PdfSession::open(&PathBuf::from(path)).map_err(|e| e.to_string())?)
        }
        CompareSource::OpenDoc { .. } => None,
    };
    let new_file = match &new_source {
        CompareSource::FilePath { path } => {
            Some(PdfSession::open(&PathBuf::from(path)).map_err(|e| e.to_string())?)
        }
        CompareSource::OpenDoc { .. } => None,
    };

    let docs = state.documents.read().map_err(|e| e.to_string())?;
    let (old_doc, old_name) = match &old_source {
        CompareSource::OpenDoc { doc_id } => {
            let s = docs.get(doc_id).ok_or_else(|| doc_not_found(doc_id))?;
            (&s.doc, s.display_name())
        }
        CompareSource::FilePath { .. } => {
            let s = old_file.as_ref().unwrap();
            (&s.doc, s.display_name())
        }
    };
    let (new_doc, new_name) = match &new_source {
        CompareSource::OpenDoc { doc_id } => {
            let s = docs.get(doc_id).ok_or_else(|| doc_not_found(doc_id))?;
            (&s.doc, s.display_name())
        }
        CompareSource::FilePath { .. } => {
            let s = new_file.as_ref().unwrap();
            (&s.doc, s.display_name())
        }
    };

    compare_documents(
        &state.render_engine,
        old_doc,
        &old_name,
        new_doc,
        &new_name,
        &options,
    )
    .map_err(|e| e.to_string())
}

#[tauri::command]
fn render_compare_page_pair_cmd(
    state: State<'_, AppState>,
    old_source: CompareSource,
    new_source: CompareSource,
    page_number: u32,
    dpi: Option<f32>,
    threshold: Option<u8>,
) -> Result<ComparePageRenderPairBase64, String> {
    let old_file = match &old_source {
        CompareSource::FilePath { path } => {
            Some(PdfSession::open(&PathBuf::from(path)).map_err(|e| e.to_string())?)
        }
        CompareSource::OpenDoc { .. } => None,
    };
    let new_file = match &new_source {
        CompareSource::FilePath { path } => {
            Some(PdfSession::open(&PathBuf::from(path)).map_err(|e| e.to_string())?)
        }
        CompareSource::OpenDoc { .. } => None,
    };

    let docs = state.documents.read().map_err(|e| e.to_string())?;
    let old_doc = match &old_source {
        CompareSource::OpenDoc { doc_id } => {
            &docs.get(doc_id).ok_or_else(|| doc_not_found(doc_id))?.doc
        }
        CompareSource::FilePath { .. } => &old_file.as_ref().unwrap().doc,
    };
    let new_doc = match &new_source {
        CompareSource::OpenDoc { doc_id } => {
            &docs.get(doc_id).ok_or_else(|| doc_not_found(doc_id))?.doc
        }
        CompareSource::FilePath { .. } => &new_file.as_ref().unwrap().doc,
    };

    let pair = render_compare_page_pair(
        &state.render_engine,
        old_doc,
        new_doc,
        page_number,
        dpi.unwrap_or(96.0),
        threshold.unwrap_or(24),
    )
    .map_err(|e| e.to_string())?;

    Ok(ComparePageRenderPairBase64 {
        page_number: pair.page_number,
        old_png_base64: BASE64_STD.encode(&pair.old_png),
        new_png_base64: BASE64_STD.encode(&pair.new_png),
        diff_overlay_png_base64: BASE64_STD.encode(&pair.diff_overlay_png),
        diff_ratio: pair.diff_ratio,
    })
}

#[tauri::command]
fn export_compare_report_cmd(
    state: State<'_, AppState>,
    report: CompareReport,
    format: CompareReportFormat,
    output_path: String,
) -> Result<String, String> {
    let out = PathBuf::from(&output_path);
    match format {
        CompareReportFormat::Pdf => {
            export_compare_report_pdf(&report, &state.font_registry, &out)
                .map(|p| p.to_string_lossy().into_owned())
                .map_err(|e| e.to_string())
        }
        CompareReportFormat::Html => export_compare_report_html(&report, &out)
            .map(|p| p.to_string_lossy().into_owned())
            .map_err(|e| e.to_string()),
    }
}

#[tauri::command]
fn export_xfdf_to_file_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    output_path: String,
    filter: Option<AnnotationFilter>,
) -> Result<usize, String> {
    let docs = state.documents.read().map_err(|e| e.to_string())?;
    let session = docs.get(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    let all = list_annotations(&session.doc, None);
    let count = filter_and_sort_annotations(&all, filter.as_ref(), AnnotationSortBy::Page).len();
    let xml = export_annotations_xfdf(&session.doc, &session.display_name(), filter.as_ref());
    let out = PathBuf::from(&output_path);
    if let Some(parent) = out.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::write(&out, xml.as_bytes()).map_err(|e| format!("XFDF yazılamadı: {e}"))?;
    Ok(count)
}

#[tauri::command]
fn import_xfdf_from_file_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    xfdf_path: String,
    mode: XfdfImportMode,
) -> Result<XfdfImportOutcome, String> {
    let raw_bytes =
        std::fs::read(PathBuf::from(&xfdf_path)).map_err(|e| format!("XFDF okunamadı: {e}"))?;
    let xml_str = String::from_utf8_lossy(&raw_bytes).into_owned();
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    let report = import_annotations_xfdf(session, &state.font_registry, &xml_str, mode)
        .map_err(|e| e.to_string())?;
    state.render_engine.invalidate_document(&doc_id);
    Ok(XfdfImportOutcome {
        summary: session.summary(),
        report,
    })
}

#[tauri::command]
fn export_comment_summary_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    filter: Option<AnnotationFilter>,
    sort_by: AnnotationSortBy,
    format: CommentSummaryFormat,
    output_path: String,
) -> Result<SummaryExportReport, String> {
    let docs = state.documents.read().map_err(|e| e.to_string())?;
    let session = docs.get(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    export_comment_summary(
        &session.doc,
        &session.display_name(),
        filter.as_ref(),
        sort_by,
        format,
        &state.font_registry,
        &PathBuf::from(&output_path),
    )
    .map_err(|e| e.to_string())
}

#[tauri::command]
fn convert_pdf_to_docx_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    output_path: String,
    options: DocxExportOptions,
) -> Result<ConversionReport, String> {
    let docs = state.documents.read().map_err(|e| e.to_string())?;
    let session = docs.get(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    pdf_to_docx(&session.doc, &PathBuf::from(&output_path), &options).map_err(|e| e.to_string())
}

#[tauri::command]
fn convert_pdf_to_xlsx_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    output_path: String,
    options: XlsxExportOptions,
) -> Result<ConversionReport, String> {
    let docs = state.documents.read().map_err(|e| e.to_string())?;
    let session = docs.get(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    pdf_to_xlsx(&session.doc, &PathBuf::from(&output_path), &options).map_err(|e| e.to_string())
}

#[tauri::command]
fn convert_pdf_to_pptx_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    output_path: String,
    options: PptxExportOptions,
) -> Result<ConversionReport, String> {
    let docs = state.documents.read().map_err(|e| e.to_string())?;
    let session = docs.get(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    pdf_to_pptx(
        &session.doc,
        &state.render_engine,
        &PathBuf::from(&output_path),
        &options,
    )
    .map_err(|e| e.to_string())
}

#[tauri::command]
fn convert_pdf_to_html_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    output_path: String,
    options: HtmlExportOptions,
) -> Result<ConversionReport, String> {
    let docs = state.documents.read().map_err(|e| e.to_string())?;
    let session = docs.get(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    pdf_to_html(
        &session.doc,
        &state.render_engine,
        &PathBuf::from(&output_path),
        &options,
    )
    .map_err(|e| e.to_string())
}

#[tauri::command]
fn convert_pdf_to_images_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    output_dir: String,
    filename_prefix: String,
    options: ImageExportOptions,
) -> Result<ImageExportReport, String> {
    let docs = state.documents.read().map_err(|e| e.to_string())?;
    let session = docs.get(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    pdf_to_images(
        &session.doc,
        &state.render_engine,
        &PathBuf::from(&output_dir),
        &filename_prefix,
        &options,
    )
    .map_err(|e| e.to_string())
}

#[tauri::command]
fn convert_files_to_pdf_cmd(
    state: State<'_, AppState>,
    input_paths: Vec<String>,
    options: ToPdfOptions,
    output_path: Option<String>,
    open_in_tab: bool,
) -> Result<ConvertToPdfOutcome, String> {
    let paths: Vec<PathBuf> = input_paths.into_iter().map(PathBuf::from).collect();
    let (mut session, mut report) =
        convert_files_to_pdf_session(&paths, &options, &state.font_registry)
            .map_err(|e| e.to_string())?;

    if let Some(out) = output_path.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let save_rep = session
            .save_as(&PathBuf::from(out))
            .map_err(|e| e.to_string())?;
        report.output_path = Some(save_rep.path.to_string_lossy().into_owned());
        report.bytes_written = save_rep.bytes_written as usize;
    }

    let summary = if open_in_tab {
        let sum = session.summary();
        let mut docs = state.documents.write().map_err(|e| e.to_string())?;
        docs.insert(sum.id.clone(), session);
        Some(sum)
    } else {
        None
    };

    Ok(ConvertToPdfOutcome { summary, report })
}

#[tauri::command]
fn detect_local_office_engines_cmd() -> LocalOfficeCapabilities {
    detect_local_office_engines()
}

#[tauri::command]
fn get_ocr_status_cmd() -> OcrEnvironmentStatus {
    get_ocr_environment_status()
}

#[tauri::command]
fn run_ocr_on_document_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    options: OcrOptions,
) -> Result<OcrRunOutcome, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    let report = run_ocr_on_document(
        session,
        &state.render_engine,
        &state.font_registry,
        &options,
    )
    .map_err(|e| e.to_string())?;
    state.render_engine.invalidate_document(&doc_id);
    Ok(OcrRunOutcome {
        summary: session.summary(),
        report,
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct OptimizeRunOutcome {
    summary: DocumentSummary,
    report: odak_optimize_preflight::OptimizeReport,
    saved_path: Option<String>,
    bytes_written: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct FlattenRunOutcome {
    summary: DocumentSummary,
    report: odak_optimize_preflight::FlattenReport,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StandardConvertOutcome {
    summary: DocumentSummary,
    report: odak_optimize_preflight::StandardConversionReport,
}

#[tauri::command]
fn get_icc_environment_status_cmd() -> odak_optimize_preflight::IccEnvironmentStatus {
    odak_optimize_preflight::get_icc_environment_status()
}

#[tauri::command]
fn optimize_pdf_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    options: odak_optimize_preflight::OptimizeOptions,
    save_output_path: Option<String>,
) -> Result<OptimizeRunOutcome, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    let report = odak_optimize_preflight::optimize_document(session, &options)
        .map_err(|e| e.to_string())?;

    let (saved_path, bytes_written) = if let Some(ref p) = save_output_path {
        let trimmed = p.trim();
        if !trimmed.is_empty() {
            let saved = odak_optimize_preflight::save_session_with_optimization_options(
                session,
                Some(std::path::Path::new(trimmed)),
                options.use_object_streams,
            )
            .map_err(|e| e.to_string())?;
            (
                Some(saved.path.to_string_lossy().into_owned()),
                Some(saved.bytes_written),
            )
        } else {
            (None, None)
        }
    } else {
        (None, None)
    };

    state.render_engine.invalidate_document(&doc_id);
    Ok(OptimizeRunOutcome {
        summary: session.summary(),
        report,
        saved_path,
        bytes_written,
    })
}

#[tauri::command]
fn flatten_pdf_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    options: odak_optimize_preflight::FlattenOptions,
) -> Result<FlattenRunOutcome, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    let report = odak_optimize_preflight::flatten_document(session, &state.font_registry, &options)
        .map_err(|e| e.to_string())?;
    state.render_engine.invalidate_document(&doc_id);
    Ok(FlattenRunOutcome {
        summary: session.summary(),
        report,
    })
}

#[tauri::command]
fn run_preflight_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    options: odak_optimize_preflight::PreflightOptions,
) -> Result<odak_optimize_preflight::PreflightSummary, String> {
    let docs = state.documents.read().map_err(|e| e.to_string())?;
    let session = docs.get(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    odak_optimize_preflight::run_preflight_check(&session.doc, &options)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn apply_preflight_autofix_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    profile: odak_optimize_preflight::PreflightProfile,
) -> Result<StandardConvertOutcome, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    let report = odak_optimize_preflight::apply_preflight_autofix(
        session,
        &state.font_registry,
        profile,
    )
    .map_err(|e| e.to_string())?;
    state.render_engine.invalidate_document(&doc_id);
    Ok(StandardConvertOutcome {
        summary: session.summary(),
        report,
    })
}

#[tauri::command]
fn convert_to_pdf_a_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    options: odak_optimize_preflight::PdfAConvertOptions,
    output_path: Option<String>,
) -> Result<StandardConvertOutcome, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    let save_path_buf = output_path
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(std::path::PathBuf::from);
    let report = odak_optimize_preflight::convert_to_pdf_a(
        session,
        &state.font_registry,
        &options,
        save_path_buf.as_deref(),
    )
    .map_err(|e| e.to_string())?;
    state.render_engine.invalidate_document(&doc_id);
    Ok(StandardConvertOutcome {
        summary: session.summary(),
        report,
    })
}

#[tauri::command]
fn convert_to_pdf_x_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    options: odak_optimize_preflight::PdfXConvertOptions,
    output_path: Option<String>,
) -> Result<StandardConvertOutcome, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    let save_path_buf = output_path
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(std::path::PathBuf::from);
    let report = odak_optimize_preflight::convert_to_pdf_x(
        session,
        &state.font_registry,
        &options,
        save_path_buf.as_deref(),
    )
    .map_err(|e| e.to_string())?;
    state.render_engine.invalidate_document(&doc_id);
    Ok(StandardConvertOutcome {
        summary: session.summary(),
        report,
    })
}

#[tauri::command]
fn export_preflight_report_html_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    summary: odak_optimize_preflight::PreflightSummary,
    output_path: String,
) -> Result<String, String> {
    let doc_name = {
        let docs = state.documents.read().map_err(|e| e.to_string())?;
        let session = docs.get(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
        session.display_name()
    };
    let path = std::path::Path::new(output_path.trim());
    odak_optimize_preflight::export_preflight_report_html(&summary, &doc_name, path)
        .map_err(|e| e.to_string())?;
    Ok(output_path)
}

#[derive(Debug, Clone, Serialize)]
struct FormMutateOutcome {
    summary: DocumentSummary,
    fields: Vec<odak_forms::FormFieldRecord>,
}

#[derive(Debug, Clone, Serialize)]
struct FormRecalcOutcome {
    summary: DocumentSummary,
    report: odak_forms::FormRecalcReport,
}

#[derive(Debug, Clone, Serialize)]
struct FormImportOutcome {
    summary: DocumentSummary,
    report: odak_forms::FormImportReport,
    fields: Vec<odak_forms::FormFieldRecord>,
}

#[tauri::command]
fn list_form_fields_cmd(
    state: State<'_, AppState>,
    doc_id: String,
) -> Result<Vec<odak_forms::FormFieldRecord>, String> {
    let docs = state.documents.read().map_err(|e| e.to_string())?;
    let session = docs.get(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    Ok(odak_forms::list_form_fields(&session.doc))
}

#[tauri::command]
fn detect_form_fields_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    page_number: u32,
) -> Result<Vec<odak_forms::DetectedFieldCandidate>, String> {
    let docs = state.documents.read().map_err(|e| e.to_string())?;
    let session = docs.get(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    odak_forms::detect_form_fields_on_page(&session.doc, page_number).map_err(|e| e.to_string())
}

#[tauri::command]
fn apply_detected_form_fields_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    candidates: Vec<odak_forms::DetectedFieldCandidate>,
) -> Result<FormMutateOutcome, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    let fields =
        odak_forms::apply_detected_form_fields(session, &state.font_registry, &candidates)
            .map_err(|e| e.to_string())?;
    state.render_engine.invalidate_document(&doc_id);
    Ok(FormMutateOutcome {
        summary: session.summary(),
        fields,
    })
}

#[tauri::command]
fn create_form_field_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    req: odak_forms::CreateFormFieldRequest,
) -> Result<FormMutateOutcome, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    odak_forms::create_form_field(session, &state.font_registry, &req)
        .map_err(|e| e.to_string())?;
    let fields = odak_forms::list_form_fields(&session.doc);
    state.render_engine.invalidate_document(&doc_id);
    Ok(FormMutateOutcome {
        summary: session.summary(),
        fields,
    })
}

#[tauri::command]
fn update_form_field_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    req: odak_forms::UpdateFormFieldRequest,
) -> Result<FormRecalcOutcome, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    let report = odak_forms::update_form_field(session, &state.font_registry, &req)
        .map_err(|e| e.to_string())?;
    state.render_engine.invalidate_document(&doc_id);
    Ok(FormRecalcOutcome {
        summary: session.summary(),
        report,
    })
}

#[tauri::command]
fn set_form_field_value_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    field_name: String,
    value: String,
) -> Result<FormRecalcOutcome, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    let report =
        odak_forms::set_form_field_value(session, &state.font_registry, &field_name, &value)
            .map_err(|e| e.to_string())?;
    state.render_engine.invalidate_document(&doc_id);
    Ok(FormRecalcOutcome {
        summary: session.summary(),
        report,
    })
}

#[tauri::command]
fn delete_form_field_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    widget_id: (u32, u16),
) -> Result<FormMutateOutcome, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    let fields = odak_forms::delete_form_field(session, widget_id).map_err(|e| e.to_string())?;
    state.render_engine.invalidate_document(&doc_id);
    Ok(FormMutateOutcome {
        summary: session.summary(),
        fields,
    })
}

#[tauri::command]
fn clear_form_values_cmd(
    state: State<'_, AppState>,
    doc_id: String,
) -> Result<FormRecalcOutcome, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    let report = odak_forms::clear_form_values(session, &state.font_registry)
        .map_err(|e| e.to_string())?;
    state.render_engine.invalidate_document(&doc_id);
    Ok(FormRecalcOutcome {
        summary: session.summary(),
        report,
    })
}

#[tauri::command]
fn recalculate_form_cmd(
    state: State<'_, AppState>,
    doc_id: String,
) -> Result<FormRecalcOutcome, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    let report = odak_forms::recalculate_and_validate_form(session, &state.font_registry)
        .map_err(|e| e.to_string())?;
    state.render_engine.invalidate_document(&doc_id);
    Ok(FormRecalcOutcome {
        summary: session.summary(),
        report,
    })
}

#[tauri::command]
fn preview_form_js_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    script: String,
    target_field_name: String,
    initial_value: String,
) -> Result<odak_forms::JsPreviewResult, String> {
    let field_map: std::collections::HashMap<String, String> = {
        let docs = state.documents.read().map_err(|e| e.to_string())?;
        let session = docs.get(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
        odak_forms::collect_unique_field_values(&session.doc)
            .into_iter()
            .collect()
    };
    Ok(odak_forms::preview_js_script(
        &script,
        &target_field_name,
        &initial_value,
        &field_map,
    ))
}

#[tauri::command]
fn export_form_data_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    format: odak_forms::FormDataFormat,
    output_path: String,
) -> Result<usize, String> {
    let docs = state.documents.read().map_err(|e| e.to_string())?;
    let session = docs.get(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    let path = std::path::Path::new(output_path.trim());
    odak_forms::export_form_data(session, format, path).map_err(|e| e.to_string())
}

#[tauri::command]
fn import_form_data_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    input_path: String,
    format: Option<odak_forms::FormDataFormat>,
) -> Result<FormImportOutcome, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    let path = std::path::Path::new(input_path.trim());
    let report = odak_forms::import_form_data(session, &state.font_registry, path, format)
        .map_err(|e| e.to_string())?;
    let fields = odak_forms::list_form_fields(&session.doc);
    state.render_engine.invalidate_document(&doc_id);
    Ok(FormImportOutcome {
        summary: session.summary(),
        report,
        fields,
    })
}

#[tauri::command]
fn aggregate_forms_spreadsheet_cmd(
    input_paths: Vec<String>,
    output_path: String,
    options: odak_forms::FormAggregateOptions,
) -> Result<odak_forms::FormAggregationReport, String> {
    let paths: Vec<std::path::PathBuf> = input_paths
        .into_iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(std::path::PathBuf::from)
        .collect();
    let out = std::path::Path::new(output_path.trim());
    odak_forms::aggregate_forms_to_spreadsheet(&paths, out, &options).map_err(|e| e.to_string())
}

// ---------- Faz 9: Çevrimdışı Sesli Okuma (TTS) ve PDF/UA Erişilebilirlik ----------

#[derive(Debug, Clone, Serialize)]
struct StructureMutateOutcome {
    summary: DocumentSummary,
    tags: Vec<odak_accessibility::StructTagNode>,
}

#[derive(Debug, Clone, Serialize)]
struct AccessibilityFixOutcome {
    summary: DocumentSummary,
    report: odak_accessibility::AccessibilityReport,
    tags: Vec<odak_accessibility::StructTagNode>,
}

#[tauri::command]
fn list_tts_voices_cmd() -> Result<Vec<odak_platform_win::TtsVoice>, String> {
    odak_platform_win::list_local_voices().map_err(|e| e.to_string())
}

#[tauri::command]
async fn speak_tts_text_cmd(
    state: State<'_, AppState>,
    req: odak_platform_win::TtsSpeakRequest,
) -> Result<(), String> {
    let controller = state.tts_controller.clone();
    tauri::async_runtime::spawn_blocking(move || controller.speak_blocking(&req))
        .await
        .map_err(|e| format!("TTS görevi çalıştırılamadı: {e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn stop_tts_cmd(state: State<'_, AppState>) -> Result<(), String> {
    state.tts_controller.stop().map_err(|e| e.to_string())
}

#[tauri::command]
fn get_reading_order_sentences_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    page_number: Option<u32>,
) -> Result<Vec<odak_accessibility::ReadingOrderSentence>, String> {
    let docs = state.documents.read().map_err(|e| e.to_string())?;
    let session = docs.get(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    odak_accessibility::extract_document_reading_sentences(&session.doc, page_number)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn get_structure_tree_cmd(
    state: State<'_, AppState>,
    doc_id: String,
) -> Result<Vec<odak_accessibility::StructTagNode>, String> {
    let docs = state.documents.read().map_err(|e| e.to_string())?;
    let session = docs.get(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    Ok(odak_accessibility::read_structure_tree(&session.doc))
}

#[tauri::command]
fn auto_tag_document_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    options: odak_accessibility::AutoTagOptions,
) -> Result<StructureMutateOutcome, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    let tags = odak_accessibility::auto_tag_document(session, &options)
        .map_err(|e| e.to_string())?;
    state.render_engine.invalidate_document(&doc_id);
    Ok(StructureMutateOutcome {
        summary: session.summary(),
        tags,
    })
}

#[tauri::command]
fn update_structure_tag_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    req: odak_accessibility::TagUpdateRequest,
) -> Result<StructureMutateOutcome, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    let tags = odak_accessibility::update_structure_tag(session, &req)
        .map_err(|e| e.to_string())?;
    state.render_engine.invalidate_document(&doc_id);
    Ok(StructureMutateOutcome {
        summary: session.summary(),
        tags,
    })
}

#[tauri::command]
fn add_structure_tag_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    req: odak_accessibility::AddTagRequest,
) -> Result<StructureMutateOutcome, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    let tags = odak_accessibility::add_structure_tag(session, &req)
        .map_err(|e| e.to_string())?;
    state.render_engine.invalidate_document(&doc_id);
    Ok(StructureMutateOutcome {
        summary: session.summary(),
        tags,
    })
}

#[tauri::command]
fn delete_structure_tag_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    object_id: (u32, u16),
) -> Result<StructureMutateOutcome, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    let tags = odak_accessibility::delete_structure_tag(session, object_id)
        .map_err(|e| e.to_string())?;
    state.render_engine.invalidate_document(&doc_id);
    Ok(StructureMutateOutcome {
        summary: session.summary(),
        tags,
    })
}

#[tauri::command]
fn reorder_structure_tag_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    object_id: (u32, u16),
    delta: i32,
) -> Result<StructureMutateOutcome, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    let tags = odak_accessibility::reorder_structure_tag(session, object_id, delta)
        .map_err(|e| e.to_string())?;
    state.render_engine.invalidate_document(&doc_id);
    Ok(StructureMutateOutcome {
        summary: session.summary(),
        tags,
    })
}

#[tauri::command]
fn check_accessibility_cmd(
    state: State<'_, AppState>,
    doc_id: String,
) -> Result<odak_accessibility::AccessibilityReport, String> {
    let docs = state.documents.read().map_err(|e| e.to_string())?;
    let session = docs.get(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    Ok(odak_accessibility::check_pdf_ua_compliance(&session.doc))
}

#[tauri::command]
fn autofix_accessibility_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    default_lang: String,
) -> Result<AccessibilityFixOutcome, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    let report = odak_accessibility::autofix_pdf_ua_issues(session, &default_lang)
        .map_err(|e| e.to_string())?;
    let tags = odak_accessibility::read_structure_tree(&session.doc);
    state.render_engine.invalidate_document(&doc_id);
    Ok(AccessibilityFixOutcome {
        summary: session.summary(),
        report,
        tags,
    })
}

#[tauri::command]
fn set_accessibility_meta_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    lang: String,
    title: Option<String>,
    display_doc_title: bool,
    mark_pdf_ua_xmp: bool,
) -> Result<AccessibilityFixOutcome, String> {
    let mut docs = state.documents.write().map_err(|e| e.to_string())?;
    let session = docs.get_mut(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
    odak_accessibility::set_document_accessibility_meta(
        session,
        &lang,
        title.as_deref(),
        display_doc_title,
        mark_pdf_ua_xmp,
    )
    .map_err(|e| e.to_string())?;
    let report = odak_accessibility::check_pdf_ua_compliance(&session.doc);
    let tags = odak_accessibility::read_structure_tree(&session.doc);
    state.render_engine.invalidate_document(&doc_id);
    Ok(AccessibilityFixOutcome {
        summary: session.summary(),
        report,
        tags,
    })
}

#[tauri::command]
fn export_accessibility_report_html_cmd(
    state: State<'_, AppState>,
    doc_id: String,
    report: odak_accessibility::AccessibilityReport,
    output_path: String,
) -> Result<String, String> {
    let doc_name = {
        let docs = state.documents.read().map_err(|e| e.to_string())?;
        let session = docs.get(&doc_id).ok_or_else(|| doc_not_found(&doc_id))?;
        session.display_name()
    };
    let path = std::path::Path::new(output_path.trim());
    odak_accessibility::export_accessibility_report_html(&report, &doc_name, path)
        .map_err(|e| e.to_string())?;
    Ok(output_path)
}

fn parse_clip_query(query: Option<&str>) -> Option<[u32; 4]> {
    let q = query?;
    for pair in q.split('&') {
        if let Some(val) = pair.strip_prefix("clip=") {
            let nums: Vec<u32> = val
                .split(',')
                .filter_map(|s| s.parse::<u32>().ok())
                .collect();
            if nums.len() == 4 {
                return Some([nums[0], nums[1], nums[2], nums[3]]);
            }
        }
    }
    None
}

fn handle_tile_protocol(
    app: &tauri::AppHandle,
    request: &tauri::http::Request<Vec<u8>>,
) -> tauri::http::Response<Vec<u8>> {
    let error_resp = |status: u16, msg: &str| {
        tauri::http::Response::builder()
            .status(status)
            .header("Content-Type", "text/plain; charset=utf-8")
            .body(msg.as_bytes().to_vec())
            .unwrap()
    };

    let path = request.uri().path().trim_start_matches('/');
    let parts: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    let state = app.state::<AppState>();

    let Ok(docs) = state.documents.read() else {
        return error_resp(500, "Belge durumu kilitlenemedi");
    };

    // /thumb/{doc_id}/{revision}/{page}/{max_w}
    if parts.len() == 5 && parts[0] == "thumb" {
        let doc_id = parts[1];
        let Ok(page_number) = parts[3].parse::<u32>() else {
            return error_resp(400, "Geçersiz sayfa");
        };
        let Ok(max_w) = parts[4].parse::<u32>() else {
            return error_resp(400, "Geçersiz genişlik");
        };
        let Some(session) = docs.get(doc_id) else {
            return error_resp(404, "Belge bulunamadı");
        };
        let Ok(pdf_bytes) = build_ocg_filtered_pdf_bytes(&session.doc) else {
            return error_resp(500, "PDF hazırlanamadı");
        };
        let Ok(img) = state
            .render_engine
            .render_thumbnail(&pdf_bytes, page_number, max_w)
        else {
            return error_resp(500, "Küçük resim çizilemedi");
        };
        let Ok(png) = img.to_png_bytes() else {
            return error_resp(500, "PNG kodlanamadı");
        };
        return tauri::http::Response::builder()
            .status(200)
            .header("Content-Type", "image/png")
            .header("Cache-Control", "public, max-age=31536000, immutable")
            .body(png)
            .unwrap();
    }

    // /{doc_id}/{revision}/{page}/{dpi}?clip=x,y,w,h
    if parts.len() == 4 {
        let doc_id = parts[0];
        let Ok(revision) = parts[1].parse::<u64>() else {
            return error_resp(400, "Geçersiz sürüm");
        };
        let Ok(page_number) = parts[2].parse::<u32>() else {
            return error_resp(400, "Geçersiz sayfa");
        };
        let Ok(dpi) = parts[3].parse::<f32>() else {
            return error_resp(400, "Geçersiz DPI");
        };
        let Some(session) = docs.get(doc_id) else {
            return error_resp(404, "Belge bulunamadı");
        };
        let clip_px = parse_clip_query(request.uri().query());
        let req = TileRequest {
            page_number,
            dpi,
            clip_px,
        };
        match state
            .render_engine
            .render_page_png_cached(doc_id, revision, &session.doc, &req)
        {
            Ok(png) => {
                return tauri::http::Response::builder()
                    .status(200)
                    .header("Content-Type", "image/png")
                    .header("Cache-Control", "public, max-age=31536000, immutable")
                    .body(png)
                    .unwrap();
            }
            Err(err) => return error_resp(500, &err.to_string()),
        }
    }

    error_resp(404, "Geçersiz karo yolu")
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .register_uri_scheme_protocol("pdf-tile", |ctx, request| {
            handle_tile_protocol(ctx.app_handle(), &request)
        })
        .setup(|app| {
            let index_path = app
                .path()
                .app_local_data_dir()
                .ok()
                .map(|dir| dir.join("index").join("fts.sqlite"));
            app.manage(AppState::new(index_path));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            create_blank_document,
            open_document,
            close_document,
            save_document,
            save_document_as,
            get_document_summary,
            undo_document,
            redo_document,
            get_metadata,
            set_metadata,
            get_bookmarks,
            save_bookmarks,
            get_ocg_layers,
            create_ocg_layer_cmd,
            set_ocg_visibility,
            set_ocg_locked,
            merge_ocg_layers,
            render_page_png_base64,
            render_thumbnail_base64,
            search_current_document,
            get_reflow_content,
            index_folder,
            get_folder_index_stats,
            get_render_backend,
            search_folder_index,
            list_available_fonts,
            inspect_page_editable,
            edit_paragraph_cmd,
            add_text_block_cmd,
            join_text_blocks_cmd,
            link_text_blocks_cmd,
            edit_flow_chain_cmd,
            unlink_text_blocks_cmd,
            insert_image_from_file_cmd,
            transform_image_cmd,
            crop_image_cmd,
            replace_image_from_file_cmd,
            insert_vector_shape_cmd,
            transform_path_cmd,
            delete_page_object_cmd,
            align_page_objects_cmd,
            apply_headers_footers_cmd,
            remove_headers_footers_cmd,
            apply_watermark_cmd,
            remove_watermarks_cmd,
            apply_background_cmd,
            remove_backgrounds_cmd,
            add_hyperlink_cmd,
            delete_hyperlink_cmd,
            embed_multimedia_from_file_cmd,
            get_multimedia_base64_cmd,
            delete_multimedia_cmd,
            merge_files_to_new_doc_cmd,
            append_files_to_doc_cmd,
            split_document_cmd,
            reorder_pages_cmd,
            rotate_pages_cmd,
            delete_pages_cmd,
            duplicate_pages_cmd,
            extract_pages_to_new_doc_cmd,
            extract_pages_to_file_cmd,
            replace_pages_cmd,
            insert_blank_pages_cmd,
            list_local_scanners_cmd,
            scan_and_insert_page_cmd,
            insert_scanned_image_file_cmd,
            crop_pages_cmd,
            resize_pages_cmd,
            apply_bates_cmd,
            remove_bates_cmd,
            apply_bates_to_files_cmd,
            list_annotations_cmd,
            get_page_text_spans_cmd,
            add_text_markup_cmd,
            add_sticky_note_cmd,
            reply_to_annotation_cmd,
            add_callout_cmd,
            add_ink_drawing_cmd,
            add_shape_annotation_cmd,
            update_annotation_cmd,
            delete_annotation_cmd,
            get_page_scale_cmd,
            set_page_scale_cmd,
            calibrate_scale_from_segment_cmd,
            add_distance_measurement_cmd,
            add_perimeter_measurement_cmd,
            add_area_measurement_cmd,
            add_dynamic_stamp_cmd,
            add_image_stamp_from_file_cmd,
            list_attachments_cmd,
            add_document_attachment_from_file_cmd,
            add_page_attachment_from_file_cmd,
            extract_attachment_to_file_cmd,
            delete_attachment_cmd,
            compare_documents_cmd,
            render_compare_page_pair_cmd,
            export_compare_report_cmd,
            export_xfdf_to_file_cmd,
            import_xfdf_from_file_cmd,
            export_comment_summary_cmd,
            convert_pdf_to_docx_cmd,
            convert_pdf_to_xlsx_cmd,
            convert_pdf_to_pptx_cmd,
            convert_pdf_to_html_cmd,
            convert_pdf_to_images_cmd,
            convert_files_to_pdf_cmd,
            detect_local_office_engines_cmd,
            get_ocr_status_cmd,
            run_ocr_on_document_cmd,
            get_icc_environment_status_cmd,
            optimize_pdf_cmd,
            flatten_pdf_cmd,
            run_preflight_cmd,
            apply_preflight_autofix_cmd,
            convert_to_pdf_a_cmd,
            convert_to_pdf_x_cmd,
            export_preflight_report_html_cmd,
            list_form_fields_cmd,
            detect_form_fields_cmd,
            apply_detected_form_fields_cmd,
            create_form_field_cmd,
            update_form_field_cmd,
            set_form_field_value_cmd,
            delete_form_field_cmd,
            clear_form_values_cmd,
            recalculate_form_cmd,
            preview_form_js_cmd,
            export_form_data_cmd,
            import_form_data_cmd,
            aggregate_forms_spreadsheet_cmd,
            list_tts_voices_cmd,
            speak_tts_text_cmd,
            stop_tts_cmd,
            get_reading_order_sentences_cmd,
            get_structure_tree_cmd,
            auto_tag_document_cmd,
            update_structure_tag_cmd,
            add_structure_tag_cmd,
            delete_structure_tag_cmd,
            reorder_structure_tag_cmd,
            check_accessibility_cmd,
            autofix_accessibility_cmd,
            set_accessibility_meta_cmd,
            export_accessibility_report_html_cmd,
        ])
        .run(tauri::generate_context!())
        .expect("OdakPDF masaüstü uygulaması başlatılırken hata oluştu");
}
