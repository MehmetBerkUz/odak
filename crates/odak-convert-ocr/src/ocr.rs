use std::collections::{BTreeMap, HashMap};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

use flate2::write::ZlibEncoder;
use flate2::Compression;
use image::{DynamicImage, GrayImage, Luma};
use lopdf::content::{Content, Operation};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream};
use odak_core::{DocumentTransaction, PdfSession};
use odak_fonts::{
    embed_subset_font_in_tx, encode_shaped_line_to_tj, shape_text_tr, FontRegistry, ShapedLine,
};
use odak_render::{build_ocg_filtered_pdf_bytes, extract_page_text, PdfRenderEngine, TileRequest};
use odak_tr_locale::normalize_nfc;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::ConvertOcrError;
use crate::layout::{page_dimensions_pt, parse_page_range_spec};
use crate::pdf_builder::embed_png_xobject_in_tx;

/// Çevrimdışı OCR dil seçimi.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum OcrLanguage {
    #[default]
    TurEng,
    Tur,
    Eng,
}

impl OcrLanguage {
    pub fn tesseract_code(self) -> &'static str {
        match self {
            Self::TurEng => "tur+eng",
            Self::Tur => "tur",
            Self::Eng => "eng",
        }
    }
}

/// OCR çıktı katmanı kipi.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum OcrOutputMode {
    #[default]
    SearchableImage,
    EditableText,
}

/// OCR çalışma seçenekleri.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OcrOptions {
    pub language: OcrLanguage,
    pub output_mode: OcrOutputMode,
    pub dpi: u32,
    pub page_range: Option<String>,
    pub deskew: bool,
    pub denoise: bool,
    pub enhance_contrast: bool,
    pub skip_pages_with_existing_text: bool,
    pub replace_with_deskewed_image: bool,
}

impl Default for OcrOptions {
    fn default() -> Self {
        Self {
            language: OcrLanguage::TurEng,
            output_mode: OcrOutputMode::SearchableImage,
            dpi: 300,
            page_range: None,
            deskew: true,
            denoise: true,
            enhance_contrast: true,
            skip_pages_with_existing_text: false,
            replace_with_deskewed_image: false,
        }
    }
}

/// Paketlenmiş yerel Tesseract 5 ve dil verilerinin kullanılabilirlik durumu.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OcrEnvironmentStatus {
    pub tesseract_available: bool,
    pub tesseract_version: Option<String>,
    pub tessdata_dir: Option<String>,
    pub has_tur: bool,
    pub has_eng: bool,
}

/// OCR işlem raporu.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OcrReport {
    pub pages_processed: u32,
    pub pages_skipped: u32,
    pub total_words: usize,
    pub average_confidence: f32,
    pub detected_skew_angles: Vec<(u32, f32)>,
    pub sample_text: String,
}

#[derive(Debug, Clone)]
struct OcrWordBox {
    block_num: i32,
    par_num: i32,
    line_num: i32,
    left: f32,
    top: f32,
    width: f32,
    height: f32,
    conf: f32,
    text: String,
}

struct TempFileGuard(PathBuf);
impl Drop for TempFileGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Paketlenmiş çevrimdışı `resources/tessdata` veya yerel sistem `tessdata` klasörünü bulur.
pub fn locate_tessdata_dir() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(p) = exe.parent() {
            candidates.push(p.join("resources").join("tessdata"));
            candidates.push(p.join("tessdata"));
        }
    }
    candidates.push(PathBuf::from("resources/tessdata"));
    candidates.push(PathBuf::from("../resources/tessdata"));
    candidates.push(PathBuf::from("../../resources/tessdata"));
    candidates.push(PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../resources/tessdata"
    )));
    #[cfg(target_os = "windows")]
    {
        candidates.push(PathBuf::from(r"C:\Program Files\Tesseract-OCR\tessdata"));
        candidates.push(PathBuf::from(r"C:\Program Files (x86)\Tesseract-OCR\tessdata"));
    }
    #[cfg(not(target_os = "windows"))]
    {
        candidates.push(PathBuf::from("/usr/share/tesseract-ocr/5/tessdata"));
        candidates.push(PathBuf::from("/usr/share/tesseract-ocr/tessdata"));
    }

    for dir in &candidates {
        if dir.is_dir() && (dir.join("tur.traineddata").is_file() || dir.join("eng.traineddata").is_file()) {
            return Some(dir.canonicalize().unwrap_or_else(|_| dir.clone()));
        }
    }
    candidates.into_iter().find(|d| d.is_dir())
}

/// Paketlenmiş veya yerel sistem `tesseract` yürütülebilir dosyasını bulur.
pub fn locate_tesseract_binary() -> Option<PathBuf> {
    let names = if cfg!(target_os = "windows") {
        vec!["tesseract.exe", "tesseract.bat"]
    } else {
        vec!["tesseract"]
    };

    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            for name in &names {
                for sub in [dir.join(name), dir.join("resources").join("tesseract").join(name)] {
                    if sub.is_file() {
                        return Some(sub);
                    }
                }
            }
        }
    }

    for rel in [
        "resources/tesseract/tesseract.exe",
        "../../resources/tesseract/tesseract.exe",
        "resources/tesseract/tesseract",
    ] {
        let p = PathBuf::from(rel);
        if p.is_file() {
            return Some(p);
        }
    }

    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            for name in &names {
                let cand = dir.join(name);
                if cand.is_file() {
                    return Some(cand);
                }
            }
        }
    }

    #[cfg(target_os = "windows")]
    {
        for p in [
            r"C:\Program Files\Tesseract-OCR\tesseract.exe",
            r"C:\Program Files (x86)\Tesseract-OCR\tesseract.exe",
        ] {
            let pb = PathBuf::from(p);
            if pb.is_file() {
                return Some(pb);
            }
        }
    }

    None
}

#[inline]
fn hide_console_window(_cmd: &mut Command) {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        _cmd.creation_flags(CREATE_NO_WINDOW);
    }
}

/// Yerel Tesseract 5 ve Türkçe/İngilizce model dosyalarının hazır olup olmadığını denetler.
pub fn get_ocr_environment_status() -> OcrEnvironmentStatus {
    let bin = locate_tesseract_binary();
    let tesseract_version = bin.as_ref().and_then(|b| {
        let mut cmd = Command::new(b);
        hide_console_window(&mut cmd);
        cmd.arg("--version")
            .output()
            .ok()
            .filter(|o| o.status.success())
            .and_then(|o| {
                String::from_utf8_lossy(&o.stdout)
                    .lines()
                    .next()
                    .map(|l| l.trim().to_string())
            })
    });

    let tessdata = locate_tessdata_dir();
    let has_tur = tessdata
        .as_ref()
        .is_some_and(|d| d.join("tur.traineddata").is_file());
    let has_eng = tessdata
        .as_ref()
        .is_some_and(|d| d.join("eng.traineddata").is_file());

    OcrEnvironmentStatus {
        tesseract_available: tesseract_version.is_some(),
        tesseract_version,
        tessdata_dir: tessdata.map(|d| d.to_string_lossy().into_owned()),
        has_tur,
        has_eng,
    }
}

/// Tesseract 5 (tur+eng) kullanarak taranmış veya görsel PDF sayfalarına aranabilir veya doğrudan
/// düzenlenebilir gerçek Türkçe/İngilizce metin katmanı uygular (tek Undo işleminde).
pub fn run_ocr_on_document(
    session: &mut PdfSession,
    render_engine: &PdfRenderEngine,
    font_registry: &FontRegistry,
    options: &OcrOptions,
) -> Result<OcrReport, ConvertOcrError> {
    let tess_bin = locate_tesseract_binary().ok_or_else(|| {
        ConvertOcrError::OcrUnavailable(
            "Yerel Tesseract 5 OCR yürütülebilir dosyası bulunamadı.".into(),
        )
    })?;
    let tessdata_dir = locate_tessdata_dir().ok_or_else(|| {
        ConvertOcrError::OcrUnavailable(
            "Çevrimdışı tessdata dil modelleri klasörü bulunamadı.".into(),
        )
    })?;

    match options.language {
        OcrLanguage::Tur if !tessdata_dir.join("tur.traineddata").is_file() => {
            return Err(ConvertOcrError::OcrUnavailable(
                "tur.traineddata dil dosyası bulunamadı.".into(),
            ));
        }
        OcrLanguage::Eng if !tessdata_dir.join("eng.traineddata").is_file() => {
            return Err(ConvertOcrError::OcrUnavailable(
                "eng.traineddata dil dosyası bulunamadı.".into(),
            ));
        }
        OcrLanguage::TurEng
            if !tessdata_dir.join("tur.traineddata").is_file()
                || !tessdata_dir.join("eng.traineddata").is_file() =>
        {
            return Err(ConvertOcrError::OcrUnavailable(
                "tur.traineddata veya eng.traineddata dil dosyası eksik.".into(),
            ));
        }
        _ => {}
    }

    let total_pages = session.page_count();
    let target_pages = parse_page_range_spec(options.page_range.as_deref(), total_pages)?;
    let dpi = options.dpi.clamp(120, 450);

    let pdf_bytes = build_ocg_filtered_pdf_bytes(&session.doc)?;

    struct ProcessedPage {
        page_number: u32,
        img_w: u32,
        img_h: u32,
        skew_deg: f32,
        deskewed_gray: Option<GrayImage>,
        words: Vec<OcrWordBox>,
    }

    let mut processed: Vec<ProcessedPage> = Vec::new();
    let mut pages_skipped = 0u32;
    let mut all_text_buf = String::new();
    let mut total_words = 0usize;
    let mut conf_sum = 0.0f64;
    let mut conf_count = 0usize;
    let mut detected_skew_angles = Vec::new();
    let mut sample_words = Vec::new();

    for &page_num in &target_pages {
        if options.skip_pages_with_existing_text {
            if let Ok(existing) = extract_page_text(&session.doc, page_num) {
                if existing.full_text.chars().any(|c| !c.is_whitespace()) {
                    pages_skipped += 1;
                    continue;
                }
            }
        }

        let rendered = render_engine.render_page(
            &pdf_bytes,
            &TileRequest {
                page_number: page_num,
                dpi: dpi as f32,
                clip_px: None,
            },
        )?;
        let rgba = image::RgbaImage::from_raw(rendered.width, rendered.height, rendered.rgba)
            .ok_or_else(|| {
                ConvertOcrError::OcrFailed("Sayfa piksel tamponu geçersiz.".into())
            })?;
        let mut gray = DynamicImage::ImageRgba8(rgba).to_luma8();

        if options.denoise {
            gray = denoise_median_3x3(&gray);
        }

        let mut skew_deg = 0.0f32;
        let mut deskewed_for_pdf = None;
        if options.deskew {
            skew_deg = estimate_skew_angle_deg(&gray);
            if skew_deg.abs() >= 0.25 {
                gray = deskew_gray_image(&gray, skew_deg);
                detected_skew_angles.push((page_num, skew_deg));
                if options.replace_with_deskewed_image {
                    deskewed_for_pdf = Some(gray.clone());
                }
            }
        }

        if options.enhance_contrast {
            gray = adaptive_sauvola_enhance(&gray);
        }

        let words = run_tesseract_tsv(
            &tess_bin,
            &tessdata_dir,
            &gray,
            options.language.tesseract_code(),
            dpi,
        )?;

        for w in &words {
            all_text_buf.push_str(&w.text);
            all_text_buf.push(' ');
            total_words += 1;
            if w.conf >= 0.0 {
                conf_sum += w.conf as f64;
                conf_count += 1;
            }
            if sample_words.len() < 40 {
                sample_words.push(w.text.clone());
            }
        }

        processed.push(ProcessedPage {
            page_number: page_num,
            img_w: gray.width().max(1),
            img_h: gray.height().max(1),
            skew_deg,
            deskewed_gray: deskewed_for_pdf,
            words,
        });
    }

    if processed.is_empty() {
        return Ok(OcrReport {
            pages_processed: 0,
            pages_skipped,
            total_words: 0,
            average_confidence: 0.0,
            detected_skew_angles: Vec::new(),
            sample_text: String::new(),
        });
    }

    // Tüm sayfaların kelimelerini önceden şekillendirerek tek Unicode alt-küme yazıtipini hazırla
    let probe_text = if all_text_buf.trim().is_empty() {
        "AaÇçĞğIıİiÖöŞşÜü ".to_string()
    } else {
        format!("{all_text_buf} ")
    };
    let resolved_font =
        font_registry.resolve_for_text("Liberation Sans", false, false, &probe_text)?;

    struct LineRenderSpec {
        para_text: Option<String>,
        para_bbox: (f32, f32, f32, f32),
        font_size_pt: f32,
    }

    type PageWordShapesEntry = (u32, Vec<(OcrWordBox, ShapedLine)>, Vec<LineRenderSpec>);
    let mut used_glyphs: BTreeMap<u16, String> = BTreeMap::new();
    let mut page_word_shapes: Vec<PageWordShapesEntry> =
        Vec::with_capacity(processed.len());

    let collect_glyphs = |sh: &ShapedLine, map: &mut BTreeMap<u16, String>| {
        for g in &sh.glyphs {
            if !g.text_slice.is_empty() {
                map.entry(g.glyph_id).or_insert_with(|| g.text_slice.clone());
            } else {
                map.entry(g.glyph_id).or_default();
            }
        }
    };

    for page in &processed {
        let mut shaped_words = Vec::with_capacity(page.words.len());
        let mut line_buckets: BTreeMap<(i32, i32, i32), Vec<OcrWordBox>> = BTreeMap::new();

        for w in &page.words {
            let line_sh = shape_text_tr(&resolved_font.ttf_bytes, resolved_font.face_index, &w.text, 12.0)?;
            collect_glyphs(&line_sh, &mut used_glyphs);
            shaped_words.push((w.clone(), line_sh));
            line_buckets
                .entry((w.block_num, w.par_num, w.line_num))
                .or_default()
                .push(w.clone());
        }

        let mut editable_lines = Vec::new();
        for (_, mut lwords) in line_buckets {
            lwords.sort_by(|a, b| a.left.total_cmp(&b.left));
            let line_str = lwords
                .iter()
                .map(|w| w.text.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            if line_str.trim().is_empty() {
                continue;
            }
            let min_x = lwords.iter().map(|w| w.left).fold(f32::INFINITY, f32::min);
            let min_y = lwords.iter().map(|w| w.top).fold(f32::INFINITY, f32::min);
            let max_x = lwords
                .iter()
                .map(|w| w.left + w.width)
                .fold(f32::NEG_INFINITY, f32::max);
            let max_y = lwords
                .iter()
                .map(|w| w.top + w.height)
                .fold(f32::NEG_INFINITY, f32::max);

            let mut heights: Vec<f32> = lwords.iter().map(|w| w.height).collect();
            heights.sort_by(|a, b| a.total_cmp(b));
            let med_h = heights[heights.len() / 2].max(8.0);
            let pdf_h = (med_h / page.img_h as f32) * 841.89;
            let fs = (pdf_h * 0.90).clamp(7.0, 48.0);

            let shaped = shape_text_tr(&resolved_font.ttf_bytes, resolved_font.face_index, &line_str, fs)?;
            collect_glyphs(&shaped, &mut used_glyphs);
            editable_lines.push(LineRenderSpec {
                para_text: Some(line_str),
                para_bbox: (min_x, min_y, max_x, max_y),
                font_size_pt: fs,
            });
        }

        page_word_shapes.push((page.page_number, shaped_words, editable_lines));
    }

    let pages_processed = processed.len() as u32;

    session.apply_mutation_with::<_, _, ConvertOcrError>(
        "Optik karakter tanıma (OCR) uygula",
        |tx| {
            // Tüm OCR sayfaları arasında paylaşılan tek Unicode Type0 fontu göm
            let ocr_font_handle = embed_subset_font_in_tx(
                tx,
                &resolved_font,
                &used_glyphs,
                "F_ODAK_OCR1".to_string(),
            )?;

            for (idx, p) in processed.iter().enumerate() {
                let page_id = tx
                    .doc()
                    .get_pages()
                    .get(&p.page_number)
                    .copied()
                    .ok_or(odak_core::CoreError::InvalidPage(p.page_number))?;

                let crop_box = read_page_crop_box_tx(tx, page_id);
                let rot = read_page_rotation_tx(tx, page_id);
                let (w_pt, h_pt) = page_dimensions_pt(tx.doc(), page_id);
                let _ = (w_pt, h_pt);

                let font_res_name =
                    fresh_ocr_font_name_tx(tx, page_id, &ocr_font_handle.resource_name)?;
                register_ocr_font_in_page_tx(tx, page_id, &font_res_name, ocr_font_handle.font_obj_id)?;

                let (_, ref shaped_words, ref editable_lines) = page_word_shapes[idx];

                match options.output_mode {
                    OcrOutputMode::SearchableImage => {
                        let mut ops: Vec<Operation> = Vec::new();
                        if let Some(ref deskewed_gray) = p.deskewed_gray {
                            if p.skew_deg.abs() >= 0.25 {
                                let dyn_img = DynamicImage::ImageLuma8(deskewed_gray.clone());
                                let img_id = embed_png_xobject_in_tx(tx, &dyn_img)?;
                                let im_name = register_ocr_xobject_in_page_tx(tx, page_id, img_id)?;
                                let cw = (crop_box[2] - crop_box[0]).max(1.0);
                                let ch = (crop_box[3] - crop_box[1]).max(1.0);
                                ops.push(Operation::new("q", vec![]));
                                ops.push(Operation::new(
                                    "cm",
                                    vec![
                                        Object::Real(cw as f64),
                                        0.into(),
                                        0.into(),
                                        Object::Real(ch as f64),
                                        Object::Real(crop_box[0] as f64),
                                        Object::Real(crop_box[1] as f64),
                                    ],
                                ));
                                ops.push(Operation::new(
                                    "Do",
                                    vec![Object::Name(im_name.into_bytes())],
                                ));
                                ops.push(Operation::new("Q", vec![]));
                            }
                        }

                        if ops.is_empty() {
                            let existing = decode_page_ops_in_tx(tx, page_id)?;
                            if !existing.is_empty() {
                                ops.push(Operation::new("q", vec![]));
                                ops.extend(existing);
                                ops.push(Operation::new("Q", vec![]));
                            }
                        }

                        if !shaped_words.is_empty() {
                            ops.push(Operation::new("q", vec![]));
                            ops.push(Operation::new("BT", vec![]));
                            ops.push(Operation::new("Tr", vec![Object::Integer(3)]));

                            for (wbox, _dummy_sh) in shaped_words {
                                let (pdf_x, pdf_y, word_w_pt, word_h_pt, tm_dir) = map_image_box_to_pdf(
                                    crop_box,
                                    rot,
                                    p.img_w,
                                    p.img_h,
                                    wbox.left,
                                    wbox.top,
                                    wbox.width,
                                    wbox.height,
                                );
                                let fs = (word_h_pt * 0.90).clamp(5.0, 72.0);
                                let sh = shape_text_tr(
                                    &resolved_font.ttf_bytes,
                                    resolved_font.face_index,
                                    &wbox.text,
                                    fs,
                                )?;
                                let tz = if sh.width_pt > 0.5 && word_w_pt > 0.5 {
                                    (word_w_pt / sh.width_pt * 100.0).clamp(40.0, 220.0)
                                } else {
                                    100.0
                                };
                                ops.push(Operation::new(
                                    "Tf",
                                    vec![
                                        Object::Name(font_res_name.as_bytes().to_vec()),
                                        Object::Real(fs as f64),
                                    ],
                                ));
                                ops.push(Operation::new("Tz", vec![Object::Real(tz as f64)]));
                                ops.push(Operation::new(
                                    "Tm",
                                    vec![
                                        Object::Real(tm_dir[0] as f64),
                                        Object::Real(tm_dir[1] as f64),
                                        Object::Real(tm_dir[2] as f64),
                                        Object::Real(tm_dir[3] as f64),
                                        Object::Real(pdf_x as f64),
                                        Object::Real(pdf_y as f64),
                                    ],
                                ));
                                ops.push(Operation::new(
                                    "TJ",
                                    vec![encode_shaped_line_to_tj(&sh, &ocr_font_handle)],
                                ));
                            }

                            ops.push(Operation::new("Tz", vec![100.into()]));
                            ops.push(Operation::new("Tr", vec![0.into()]));
                            ops.push(Operation::new("ET", vec![]));
                            ops.push(Operation::new("Q", vec![]));
                        }

                        write_page_ops_in_tx(tx, page_id, &ops)?;
                    }
                    OcrOutputMode::EditableText => {
                        let mut ops: Vec<Operation> = Vec::new();
                        if !editable_lines.is_empty() {
                            ops.push(Operation::new("BT", vec![]));
                            ops.push(Operation::new("Tr", vec![0.into()]));
                            ops.push(Operation::new(
                                "rg",
                                vec![0.07.into(), 0.09.into(), 0.14.into()],
                            ));

                            for line_spec in editable_lines {
                                let (bx0, by0, bx1, by1) = line_spec.para_bbox;
                                let (pdf_x, pdf_y, _, line_h_pt, tm_dir) = map_image_box_to_pdf(
                                    crop_box,
                                    rot,
                                    p.img_w,
                                    p.img_h,
                                    bx0,
                                    by0,
                                    (bx1 - bx0).max(12.0),
                                    (by1 - by0).max(8.0),
                                );
                                let fs = (line_h_pt * 0.90).clamp(7.0, 48.0);
                                let line_text = line_spec.para_text.as_deref().unwrap_or("");
                                let sh = shape_text_tr(
                                    &resolved_font.ttf_bytes,
                                    resolved_font.face_index,
                                    line_text,
                                    fs,
                                )?;
                                let _ = line_spec.font_size_pt;
                                ops.push(Operation::new(
                                    "Tf",
                                    vec![
                                        Object::Name(font_res_name.as_bytes().to_vec()),
                                        Object::Real(fs as f64),
                                    ],
                                ));
                                ops.push(Operation::new(
                                    "Tm",
                                    vec![
                                        Object::Real(tm_dir[0] as f64),
                                        Object::Real(tm_dir[1] as f64),
                                        Object::Real(tm_dir[2] as f64),
                                        Object::Real(tm_dir[3] as f64),
                                        Object::Real(pdf_x as f64),
                                        Object::Real(pdf_y as f64),
                                    ],
                                ));
                                ops.push(Operation::new(
                                    "TJ",
                                    vec![encode_shaped_line_to_tj(&sh, &ocr_font_handle)],
                                ));
                            }

                            ops.push(Operation::new("ET", vec![]));
                        }
                        write_page_ops_in_tx(tx, page_id, &ops)?;
                    }
                }
            }

            Ok(())
        },
    )?;

    let avg_conf = if conf_count > 0 {
        (conf_sum / conf_count as f64) as f32
    } else {
        0.0
    };

    Ok(OcrReport {
        pages_processed,
        pages_skipped,
        total_words,
        average_confidence: avg_conf,
        detected_skew_angles,
        sample_text: sample_words.join(" "),
    })
}

#[allow(clippy::too_many_arguments)]
fn map_image_box_to_pdf(
    crop_box: [f32; 4],
    rotation_deg: i32,
    img_w: u32,
    img_h: u32,
    left: f32,
    top: f32,
    width: f32,
    height: f32,
) -> (f32, f32, f32, f32, [f32; 4]) {
    let cw = (crop_box[2] - crop_box[0]).max(1.0);
    let ch = (crop_box[3] - crop_box[1]).max(1.0);
    let iw = img_w.max(1) as f32;
    let ih = img_h.max(1) as f32;
    let rot = rotation_deg.rem_euclid(360);

    let vn_x0 = (left / iw).clamp(0.0, 1.0);
    let vn_x1 = ((left + width) / iw).clamp(0.0, 1.0);
    let vn_y_base = ((top + height * 0.82) / ih).clamp(0.0, 1.0);

    match rot {
        90 => {
            let px = crop_box[0] + vn_y_base * cw;
            let py = crop_box[3] - (1.0 - vn_x0) * ch;
            let w_pt = (vn_x1 - vn_x0).abs() * ch;
            let h_pt = (height / ih) * cw;
            (px, py, w_pt, h_pt, [0.0, -1.0, 1.0, 0.0])
        }
        180 => {
            let px = crop_box[0] + (1.0 - vn_x0) * cw;
            let py = crop_box[3] - (1.0 - vn_y_base) * ch;
            let w_pt = (vn_x1 - vn_x0).abs() * cw;
            let h_pt = (height / ih) * ch;
            (px, py, w_pt, h_pt, [-1.0, 0.0, 0.0, -1.0])
        }
        270 => {
            let px = crop_box[0] + (1.0 - vn_y_base) * cw;
            let py = crop_box[3] - vn_x0 * ch;
            let w_pt = (vn_x1 - vn_x0).abs() * ch;
            let h_pt = (height / ih) * cw;
            (px, py, w_pt, h_pt, [0.0, 1.0, -1.0, 0.0])
        }
        _ => {
            let px = crop_box[0] + vn_x0 * cw;
            let py = crop_box[3] - vn_y_base * ch;
            let w_pt = (vn_x1 - vn_x0).abs() * cw;
            let h_pt = (height / ih) * ch;
            (px, py, w_pt, h_pt, [1.0, 0.0, 0.0, 1.0])
        }
    }
}

fn run_tesseract_tsv(
    tess_bin: &Path,
    tessdata_dir: &Path,
    gray: &GrayImage,
    lang: &str,
    dpi: u32,
) -> Result<Vec<OcrWordBox>, ConvertOcrError> {
    let uid = Uuid::new_v4();
    let tmp_png = std::env::temp_dir().join(format!("odak_ocr_{uid}.png"));
    let out_base = std::env::temp_dir().join(format!("odak_ocr_out_{uid}"));
    let out_tsv = std::env::temp_dir().join(format!("odak_ocr_out_{uid}.tsv"));
    let _guard_png = TempFileGuard(tmp_png.clone());
    let _guard_tsv = TempFileGuard(out_tsv.clone());
    gray.save_with_format(&tmp_png, image::ImageFormat::Png)?;

    let mut cmd = Command::new(tess_bin);
    hide_console_window(&mut cmd);
    let out = cmd
        .arg(&tmp_png)
        .arg(&out_base)
        .arg("--tessdata-dir")
        .arg(tessdata_dir)
        .arg("-l")
        .arg(lang)
        .arg("--oem")
        .arg("1")
        .arg("--psm")
        .arg("3")
        .arg("--dpi")
        .arg(dpi.to_string())
        .arg("-c")
        .arg("tessedit_create_tsv=1")
        .arg("-c")
        .arg("tessedit_create_txt=0")
        .output()
        .map_err(|e| ConvertOcrError::OcrFailed(format!("Tesseract çalıştırılamadı: {e}")))?;

    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(ConvertOcrError::OcrFailed(format!(
            "Tesseract hata kodu döndürdü: {}",
            stderr.trim()
        )));
    }

    let tsv = std::fs::read_to_string(&out_tsv).map_err(|e| {
        ConvertOcrError::OcrFailed(format!("Tesseract TSV çıktısı okunamadı: {e}"))
    })?;
    let mut words = Vec::new();
    for (idx, line) in tsv.lines().enumerate() {
        if idx == 0 {
            continue;
        }
        let cols: Vec<&str> = line.split('\t').collect();
        if cols.len() < 12 {
            continue;
        }
        if cols[0].trim() != "5" {
            continue;
        }
        let txt = normalize_nfc(cols[11].trim());
        if txt.is_empty() {
            continue;
        }
        let block_num = cols[2].trim().parse::<i32>().unwrap_or(0);
        let par_num = cols[3].trim().parse::<i32>().unwrap_or(0);
        let line_num = cols[4].trim().parse::<i32>().unwrap_or(0);
        let left = cols[6].trim().parse::<f32>().unwrap_or(0.0);
        let top = cols[7].trim().parse::<f32>().unwrap_or(0.0);
        let width = cols[8].trim().parse::<f32>().unwrap_or(0.0);
        let height = cols[9].trim().parse::<f32>().unwrap_or(0.0);
        let conf = cols[10].trim().parse::<f32>().unwrap_or(-1.0);

        words.push(OcrWordBox {
            block_num,
            par_num,
            line_num,
            left,
            top,
            width,
            height,
            conf,
            text: txt,
        });
    }

    Ok(words)
}

/// Saf Rust 3x3 medyan gürültü azaltma filtresi.
pub fn denoise_median_3x3(gray: &GrayImage) -> GrayImage {
    let w = gray.width();
    let h = gray.height();
    if w < 3 || h < 3 {
        return gray.clone();
    }
    let src = gray.as_raw();
    let mut dst = src.clone();
    let stride = w as usize;

    for y in 1..(h as usize - 1) {
        let r0 = (y - 1) * stride;
        let r1 = y * stride;
        let r2 = (y + 1) * stride;
        for x in 1..(stride - 1) {
            let mut win = [
                src[r0 + x - 1],
                src[r0 + x],
                src[r0 + x + 1],
                src[r1 + x - 1],
                src[r1 + x],
                src[r1 + x + 1],
                src[r2 + x - 1],
                src[r2 + x],
                src[r2 + x + 1],
            ];
            win.select_nth_unstable(4);
            dst[r1 + x] = win[4];
        }
    }

    GrayImage::from_raw(w, h, dst).unwrap_or_else(|| gray.clone())
}

/// Yatay izdüşüm varyans maksimizasyonuyla sayfa eğiklik açısını (`-5.0° .. +5.0°`) kestirir.
/// Saat yönünde eğilmiş yatay metin satırları için pozitif açı (`+θ°`) döndürür.
pub fn estimate_skew_angle_deg(gray: &GrayImage) -> f32 {
    let w = gray.width();
    let h = gray.height();
    if w < 40 || h < 40 {
        return 0.0;
    }

    let step = ((w.max(h) as f32) / 560.0).ceil().max(1.0) as u32;
    let sw = (w / step).max(1);
    let sh = (h / step).max(1);

    let mut sum = 0u64;
    let mut samples = Vec::new();
    for sy in 0..sh {
        for sx in 0..sw {
            let v = gray.get_pixel(sx * step, sy * step)[0];
            sum += v as u64;
            samples.push((sx as f32, sy as f32, v));
        }
    }
    let thresh = ((sum as f32 / samples.len().max(1) as f32) * 0.82).clamp(60.0, 210.0) as u8;
    let dark_pts: Vec<(f32, f32)> = samples
        .into_iter()
        .filter(|&(_, _, v)| v < thresh)
        .map(|(x, y, _)| (x, y))
        .collect();

    if dark_pts.len() < 40 {
        return 0.0;
    }

    let cx = sw as f32 * 0.5;
    let cy = sh as f32 * 0.5;
    let bin_offset = sh as i32;
    let n_bins = (sh as usize) * 3 + 16;

    let score_angle = |deg: f32| -> f64 {
        let rad = deg.to_radians();
        let sin_a = rad.sin();
        let cos_a = rad.cos();
        let mut hist = vec![0u32; n_bins];
        for &(px, py) in &dark_pts {
            let ry = ((py - cy) * cos_a - (px - cx) * sin_a + cy).round() as i32 + bin_offset;
            if ry >= 0 && (ry as usize) < n_bins {
                hist[ry as usize] += 1;
            }
        }
        hist.iter().map(|&c| (c as f64) * (c as f64)).sum()
    };

    let mut best_deg = 0.0f32;
    let mut best_score = score_angle(0.0);

    // Kaba arama (-5.0 .. +5.0 adım 0.5°)
    for i in -10..=10 {
        let deg = i as f32 * 0.5;
        let sc = score_angle(deg);
        if sc > best_score {
            best_score = sc;
            best_deg = deg;
        }
    }

    // İnce arama (±0.6° adım 0.1°)
    let center = best_deg;
    for i in -6..=6 {
        let deg = center + i as f32 * 0.1;
        if deg.abs() > 5.2 {
            continue;
        }
        let sc = score_angle(deg);
        if sc > best_score {
            best_score = sc;
            best_deg = deg;
        }
    }

    best_deg
}

/// Gri tonlamalı görüntüyü çift-doğrusal aradeğerleme ve beyaz kenar dolgusuyla görsel olarak `angle_deg` derece döndürür.
/// Pozitif açı görseli saat yönünde döndürür; `deskew_gray_image` bunun tam tersini uygular.
pub fn rotate_gray_bilinear_white(gray: &GrayImage, cw_deg: f32) -> GrayImage {
    let w = gray.width();
    let h = gray.height();
    if w == 0 || h == 0 || cw_deg.abs() < 0.05 {
        return gray.clone();
    }
    let rad = cw_deg.to_radians();
    let cos_a = rad.cos();
    let sin_a = rad.sin();
    let cx = w as f32 * 0.5;
    let cy = h as f32 * 0.5;

    let src = gray.as_raw();
    let iw = w as i32;
    let ih = h as i32;
    let mut dst = vec![255u8; (w * h) as usize];

    for dy in 0..h {
        let oy = dy as f32 - cy;
        for dx in 0..w {
            let ox = dx as f32 - cx;
            // Ters dönüşüm: hedef (ox, oy) için kaynak = (-cw_deg) döndür
            let sx = cx + ox * cos_a + oy * sin_a;
            let sy = cy - ox * sin_a + oy * cos_a;
            let x0 = sx.floor() as i32;
            let y0 = sy.floor() as i32;
            if x0 < 0 || y0 < 0 || x0 + 1 >= iw || y0 + 1 >= ih {
                continue;
            }
            let fx = sx - x0 as f32;
            let fy = sy - y0 as f32;
            let idx00 = (y0 * iw + x0) as usize;
            let p00 = src[idx00] as f32;
            let p10 = src[idx00 + 1] as f32;
            let p01 = src[idx00 + iw as usize] as f32;
            let p11 = src[idx00 + iw as usize + 1] as f32;
            let v = (p00 * (1.0 - fx) + p10 * fx) * (1.0 - fy)
                + (p01 * (1.0 - fx) + p11 * fx) * fy;
            dst[(dy * w + dx) as usize] = v.round().clamp(0.0, 255.0) as u8;
        }
    }

    GrayImage::from_raw(w, h, dst).unwrap_or_else(|| gray.clone())
}

fn deskew_gray_image(gray: &GrayImage, detected_cw_deg: f32) -> GrayImage {
    rotate_gray_bilinear_white(gray, -detected_cw_deg)
}

/// Tümleşik görüntü (integral image) tabanlı $O(W\cdot H)$ yerel uyarlamalı kontrast artırımı.
/// Türkçe aksanların (`ç, ğ, ş, İ`) kopmasını önlemek için sert 1-bit yerine yumuşak kontrast eğrisi uygular.
pub fn adaptive_sauvola_enhance(gray: &GrayImage) -> GrayImage {
    let w = gray.width() as usize;
    let h = gray.height() as usize;
    if w < 16 || h < 16 {
        return gray.clone();
    }

    let raw = gray.as_raw();
    let stride = w + 1;
    let mut sum = vec![0u64; (h + 1) * stride];
    let mut sq_sum = vec![0u64; (h + 1) * stride];

    for y in 0..h {
        let mut row_s = 0u64;
        let mut row_sq = 0u64;
        for x in 0..w {
            let v = raw[y * w + x] as u64;
            row_s += v;
            row_sq += v * v;
            let idx = (y + 1) * stride + (x + 1);
            sum[idx] = sum[y * stride + (x + 1)] + row_s;
            sq_sum[idx] = sq_sum[y * stride + (x + 1)] + row_sq;
        }
    }

    let r: usize = 12;
    let mut out = Vec::with_capacity(w * h);
    for y in 0..h {
        let y0 = y.saturating_sub(r);
        let y1 = (y + r + 1).min(h);
        for x in 0..w {
            let x0 = x.saturating_sub(r);
            let x1 = (x + r + 1).min(w);
            let area = ((x1 - x0) * (y1 - y0)) as f64;
            let s = (sum[y1 * stride + x1] + sum[y0 * stride + x0]
                - sum[y1 * stride + x0]
                - sum[y0 * stride + x1]) as f64;
            let sq = (sq_sum[y1 * stride + x1] + sq_sum[y0 * stride + x0]
                - sq_sum[y1 * stride + x0]
                - sq_sum[y0 * stride + x1]) as f64;
            let mean = s / area;
            let var = (sq / area - mean * mean).max(0.0);
            let std = var.sqrt();
            let thresh = mean * (1.0 + 0.22 * (std / 128.0 - 1.0));
            let p = raw[y * w + x] as f64;

            let boosted = if p < thresh - 10.0 {
                (p * 0.55).clamp(0.0, 255.0)
            } else if p > thresh + 8.0 {
                (255.0 - (255.0 - p) * 0.25).clamp(0.0, 255.0)
            } else {
                p
            };
            out.push(boosted.round() as u8);
        }
    }

    let mut img = GrayImage::from_raw(w as u32, h as u32, out).unwrap_or_else(|| gray.clone());
    // Ufak izole gürültü yok etmek yerine gri değerini koru
    let _ = Luma([255u8]);
    let _ = &mut img;
    img
}

fn read_page_crop_box_tx(tx: &DocumentTransaction<'_>, page_id: ObjectId) -> [f32; 4] {
    for key in [b"CropBox".as_slice(), b"MediaBox".as_slice()] {
        let mut cur = Some(page_id);
        for _ in 0..32 {
            let Some(id) = cur else { break };
            let Ok(dict) = tx.doc().get_dictionary(id) else {
                break;
            };
            if let Ok(obj) = dict.get(key) {
                let arr = match obj {
                    Object::Reference(rid) => {
                        tx.doc().get_object(*rid).ok().and_then(|o| o.as_array().ok())
                    }
                    Object::Array(a) => Some(a),
                    _ => None,
                };
                if let Some(a) = arr {
                    if a.len() >= 4 {
                        let f = |o: &Object| match o {
                            Object::Real(v) => Some(*v as f32),
                            Object::Integer(v) => Some(*v as f32),
                            _ => None,
                        };
                        if let (Some(x0), Some(y0), Some(x1), Some(y1)) =
                            (f(&a[0]), f(&a[1]), f(&a[2]), f(&a[3]))
                        {
                            return [x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1)];
                        }
                    }
                }
            }
            cur = dict.get(b"Parent").ok().and_then(|o| o.as_reference().ok());
        }
    }
    [0.0, 0.0, 595.28, 841.89]
}

fn read_page_rotation_tx(tx: &DocumentTransaction<'_>, page_id: ObjectId) -> i32 {
    let mut cur = Some(page_id);
    for _ in 0..32 {
        let Some(id) = cur else { break };
        let Ok(dict) = tx.doc().get_dictionary(id) else {
            break;
        };
        if let Ok(obj) = dict.get(b"Rotate") {
            if let Ok(r) = obj.as_i64() {
                return r as i32;
            }
        }
        cur = dict.get(b"Parent").ok().and_then(|o| o.as_reference().ok());
    }
    0
}

fn decode_page_ops_in_tx(
    tx: &DocumentTransaction<'_>,
    page_id: ObjectId,
) -> Result<Vec<Operation>, ConvertOcrError> {
    let contents_obj = tx
        .get_object(page_id)?
        .as_dict()
        .ok()
        .and_then(|d| d.get(b"Contents").ok().cloned());
    let mut stream_ids = Vec::new();
    match contents_obj {
        Some(Object::Reference(id)) => {
            if let Ok(Object::Array(arr)) = tx.get_object(id) {
                for it in arr {
                    if let Ok(sid) = it.as_reference() {
                        stream_ids.push(sid);
                    }
                }
            } else {
                stream_ids.push(id);
            }
        }
        Some(Object::Array(arr)) => {
            for it in arr {
                if let Ok(sid) = it.as_reference() {
                    stream_ids.push(sid);
                }
            }
        }
        _ => {}
    }

    let mut raw = Vec::new();
    for sid in stream_ids {
        if let Ok(Object::Stream(s)) = tx.doc().get_object(sid) {
            let decompressed = s
                .decompressed_content()
                .unwrap_or_else(|_| s.content.clone());
            if !raw.is_empty() {
                raw.push(b'\n');
            }
            raw.extend_from_slice(&decompressed);
        }
    }
    if raw.is_empty() {
        return Ok(Vec::new());
    }
    let content = Content::decode(&raw).map_err(|e| odak_core::CoreError::PdfParse(e.to_string()))?;
    Ok(content.operations)
}

fn write_page_ops_in_tx(
    tx: &mut DocumentTransaction<'_>,
    page_id: ObjectId,
    ops: &[Operation],
) -> Result<(), ConvertOcrError> {
    let raw = (Content {
        operations: ops.to_vec(),
    })
    .encode()
    .map_err(|e| odak_core::CoreError::PdfParse(e.to_string()))?;
    let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
    enc.write_all(&raw)?;
    let comp = enc.finish()?;
    let mut sdict = Dictionary::new();
    sdict.set("Filter", Object::Name(b"FlateDecode".to_vec()));
    let cid = tx.add_object(Stream::new(sdict, comp));
    let pdict = tx.get_object_mut(page_id)?.as_dict_mut().unwrap();
    pdict.set("Contents", Object::Reference(cid));
    Ok(())
}

fn resolve_inherited_page_resources_ocr(doc: &Document, page_id: ObjectId) -> Option<Dictionary> {
    let mut cur = doc
        .get_dictionary(page_id)
        .ok()
        .and_then(|d| d.get(b"Parent").ok())
        .and_then(|o| o.as_reference().ok());
    for _ in 0..16 {
        let pid = cur?;
        let Ok(pdict) = doc.get_dictionary(pid) else {
            return None;
        };
        if let Ok(res_obj) = pdict.get(b"Resources") {
            match res_obj {
                Object::Dictionary(d) => return Some(d.clone()),
                Object::Reference(rid) => {
                    if let Ok(d) = doc.get_dictionary(*rid) {
                        return Some(d.clone());
                    }
                }
                _ => {}
            }
        }
        cur = pdict.get(b"Parent").ok().and_then(|o| o.as_reference().ok());
    }
    None
}

fn ensure_unique_page_resources_id_tx(
    tx: &mut DocumentTransaction<'_>,
    page_id: ObjectId,
) -> Result<ObjectId, ConvertOcrError> {
    let existing = tx
        .get_object(page_id)?
        .as_dict()
        .ok()
        .and_then(|d| d.get(b"Resources").ok().cloned());
    match existing {
        Some(Object::Reference(res_id)) => {
            let ref_count = tx
                .doc()
                .objects
                .values()
                .filter(|obj| {
                    obj.as_dict()
                        .ok()
                        .and_then(|d| d.get(b"Resources").ok())
                        .and_then(|o| o.as_reference().ok())
                        == Some(res_id)
                })
                .count();
            if ref_count <= 1 {
                Ok(res_id)
            } else {
                let cloned = tx.get_object(res_id)?.clone();
                let new_id = tx.add_object(cloned);
                let pdict = tx.get_object_mut(page_id)?.as_dict_mut().unwrap();
                pdict.set("Resources", Object::Reference(new_id));
                Ok(new_id)
            }
        }
        Some(Object::Dictionary(d)) => {
            let new_id = tx.add_object(d);
            let pdict = tx.get_object_mut(page_id)?.as_dict_mut().unwrap();
            pdict.set("Resources", Object::Reference(new_id));
            Ok(new_id)
        }
        _ => {
            let base = resolve_inherited_page_resources_ocr(tx.doc(), page_id).unwrap_or_default();
            let new_id = tx.add_object(base);
            let pdict = tx.get_object_mut(page_id)?.as_dict_mut().unwrap();
            pdict.set("Resources", Object::Reference(new_id));
            Ok(new_id)
        }
    }
}

fn fresh_ocr_font_name_tx(
    tx: &mut DocumentTransaction<'_>,
    page_id: ObjectId,
    preferred: &str,
) -> Result<String, ConvertOcrError> {
    let res_id = ensure_unique_page_resources_id_tx(tx, page_id)?;
    let font_map = tx
        .get_object(res_id)?
        .as_dict()
        .ok()
        .and_then(|r| r.get(b"Font").ok())
        .and_then(|f| match f {
            Object::Dictionary(d) => Some(d.clone()),
            Object::Reference(fid) => tx.doc().get_dictionary(*fid).ok().cloned(),
            _ => None,
        })
        .unwrap_or_default();
    if !font_map.has(preferred.as_bytes()) {
        return Ok(preferred.to_string());
    }
    let mut i = 2usize;
    loop {
        let cand = format!("F_ODAK_OCR{i}");
        if !font_map.has(cand.as_bytes()) {
            return Ok(cand);
        }
        i += 1;
    }
}

fn register_ocr_font_in_page_tx(
    tx: &mut DocumentTransaction<'_>,
    page_id: ObjectId,
    res_name: &str,
    font_obj_id: ObjectId,
) -> Result<(), ConvertOcrError> {
    let res_id = ensure_unique_page_resources_id_tx(tx, page_id)?;
    let entry = tx
        .get_object(res_id)?
        .as_dict()
        .ok()
        .and_then(|r| r.get(b"Font").ok().cloned());
    let mut d = match entry {
        Some(Object::Reference(fid)) => {
            tx.get_object(fid)?.as_dict().ok().cloned().unwrap_or_default()
        }
        Some(Object::Dictionary(existing)) => existing,
        _ => Dictionary::new(),
    };
    d.set(res_name.as_bytes().to_vec(), Object::Reference(font_obj_id));
    let res_dict = tx.get_object_mut(res_id)?.as_dict_mut().unwrap();
    res_dict.set("Font", Object::Dictionary(d));
    Ok(())
}

fn register_ocr_xobject_in_page_tx(
    tx: &mut DocumentTransaction<'_>,
    page_id: ObjectId,
    xobj_id: ObjectId,
) -> Result<String, ConvertOcrError> {
    let res_id = ensure_unique_page_resources_id_tx(tx, page_id)?;
    let entry = tx
        .get_object(res_id)?
        .as_dict()
        .ok()
        .and_then(|r| r.get(b"XObject").ok().cloned());
    let mut dict = match entry {
        Some(Object::Reference(cid)) => {
            tx.get_object(cid)?.as_dict().ok().cloned().unwrap_or_default()
        }
        Some(Object::Dictionary(d)) => d,
        _ => Dictionary::new(),
    };
    let mut c = 1usize;
    let name = loop {
        let cand = format!("ImOCR{c}");
        if !dict.has(cand.as_bytes()) {
            break cand;
        }
        c += 1;
    };
    dict.set(name.as_bytes().to_vec(), Object::Reference(xobj_id));
    let res_dict = tx.get_object_mut(res_id)?.as_dict_mut().unwrap();
    res_dict.set("XObject", Object::Dictionary(dict));
    let _ = HashMap::<String, ObjectId>::new();
    Ok(name)
}
