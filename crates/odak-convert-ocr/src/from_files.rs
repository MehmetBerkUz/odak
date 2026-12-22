use std::path::{Path, PathBuf};

use odak_core::{
    new_bookmark, read_bookmarks, write_bookmarks, BookmarkNode, PdfSession,
};
use odak_fonts::FontRegistry;
use odak_pages::cloner::{
    build_text_pages_in_tx, clone_pages_batch_into_tx, remap_bookmarks_for_page_map,
    resolve_root_pages_id_tx, set_root_pages_kids_in_tx, write_bookmarks_in_tx,
};
use odak_pages::{merge_files_to_session, MergeSourceInput};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::docx::docx_to_pdf_session;
use crate::error::ConvertOcrError;
use crate::html::html_to_pdf_session;
use crate::images::images_to_pdf_session;
use crate::office_bridge::{
    try_local_office_to_pdf, ConversionReport, ConvertEnginePreference, PdfPageFitMode,
};
use crate::pptx::pptx_to_pdf_session;
use crate::xlsx::xlsx_to_pdf_session;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToPdfOptions {
    pub fit_mode: PdfPageFitMode,
    pub dpi: u32,
    pub margin_pt: f32,
    pub add_bookmarks: bool,
    pub engine_preference: ConvertEnginePreference,
}

impl Default for ToPdfOptions {
    fn default() -> Self {
        Self {
            fit_mode: PdfPageFitMode::FitA4AutoOrient,
            dpi: 150,
            margin_pt: 24.0,
            add_bookmarks: true,
            engine_preference: ConvertEnginePreference::NativeStandalone,
        }
    }
}

struct TempDirGuard(PathBuf);
impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Tek bir yerel dosyayı (Word, Excel, PowerPoint, HTML, görsel, TXT/MD veya PDF)
/// Türkçe UTF-8 uyumlu `PdfSession` oturumuna ve kullanılan motor bilgisine dönüştürür.
pub fn convert_file_to_pdf_session(
    input_path: &Path,
    options: &ToPdfOptions,
    registry: &FontRegistry,
) -> Result<(PdfSession, String), ConvertOcrError> {
    if !input_path.is_file() {
        return Err(ConvertOcrError::Io(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("Dosya bulunamadı: {}", input_path.display()),
        )));
    }
    let ext = input_path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    if options.engine_preference == ConvertEnginePreference::LocalOfficeIfAvailable
        && matches!(
            ext.as_str(),
            "docx" | "xlsx" | "pptx" | "doc" | "xls" | "ppt" | "rtf"
        )
    {
        let tmp_dir = std::env::temp_dir().join(format!("odak_office_{}", Uuid::new_v4()));
        if std::fs::create_dir_all(&tmp_dir).is_ok() {
            let _guard = TempDirGuard(tmp_dir.clone());
            if let Ok(pdf_path) = try_local_office_to_pdf(input_path, &tmp_dir) {
                let mut sess = PdfSession::open(&pdf_path)?;
                sess.path = None;
                sess.dirty = true;
                return Ok((sess, "Yerel Office Motoru".to_string()));
            }
        }
    }

    match ext.as_str() {
        "pdf" => {
            let sess = PdfSession::open(input_path)?;
            Ok((sess, "OdakPDF Çekirdek".to_string()))
        }
        "docx" => {
            let sess = docx_to_pdf_session(input_path, registry)?;
            Ok((sess, "OdakPDF Yerleşik Word Motoru".to_string()))
        }
        "xlsx" => {
            let sess = xlsx_to_pdf_session(input_path, registry)?;
            Ok((sess, "OdakPDF Yerleşik Excel Motoru".to_string()))
        }
        "pptx" => {
            let sess = pptx_to_pdf_session(input_path, registry)?;
            Ok((sess, "OdakPDF Yerleşik PowerPoint Motoru".to_string()))
        }
        "html" | "htm" => {
            let sess = html_to_pdf_session(input_path, registry)?;
            Ok((sess, "OdakPDF Yerleşik Çevrimdışı HTML Motoru".to_string()))
        }
        "png" | "jpg" | "jpeg" | "tif" | "tiff" | "webp" | "bmp" => {
            let sess = images_to_pdf_session(
                &[input_path.to_path_buf()],
                options.fit_mode,
                options.dpi,
                options.margin_pt,
            )?;
            Ok((sess, "OdakPDF Yerleşik Görsel Motoru".to_string()))
        }
        "txt" | "md" => {
            let raw = std::fs::read_to_string(input_path).map_err(|e| {
                ConvertOcrError::InvalidParams(format!(
                    "Metin dosyası UTF-8 olarak okunamadı ({}): {e}",
                    input_path.display()
                ))
            })?;
            let clean = raw.strip_prefix('\u{FEFF}').unwrap_or(&raw);
            let mut work = PdfSession::create_blank(595.28, 841.89);
            work.apply_mutation_with::<_, _, ConvertOcrError>(
                "Metin dosyasını PDF'e dönüştür",
                |tx| {
                    let root_id = resolve_root_pages_id_tx(tx)?;
                    let kids = build_text_pages_in_tx(tx, root_id, clean, registry)?;
                    set_root_pages_kids_in_tx(tx, root_id, &kids)?;
                    Ok(())
                },
            )?;
            let bytes = work.to_bytes()?;
            let mut fresh = PdfSession::from_bytes(&bytes)?;
            fresh.dirty = true;
            Ok((fresh, "OdakPDF Yerleşik Metin Motoru".to_string()))
        }
        other => Err(ConvertOcrError::UnsupportedFormat(format!(
            "'.{other}' uzantılı dosya doğrudan yerel dönüştürmede desteklenmiyor. Desteklenenler: DOCX, XLSX, PPTX, HTML, PNG, JPEG, TIFF, WebP, BMP, TXT, MD, PDF."
        ))),
    }
}

/// Farklı türlerdeki bir veya birden çok yerel dosyayı tek bir birleştirilmiş PDF oturumuna dönüştürür.
pub fn convert_files_to_pdf_session(
    input_paths: &[PathBuf],
    options: &ToPdfOptions,
    registry: &FontRegistry,
) -> Result<(PdfSession, ConversionReport), ConvertOcrError> {
    if input_paths.is_empty() {
        return Err(ConvertOcrError::InvalidParams(
            "PDF'e dönüştürmek için en az bir dosya seçin.".into(),
        ));
    }

    if input_paths.len() == 1 {
        let (mut sess, engine) = convert_file_to_pdf_session(&input_paths[0], options, registry)?;
        if options.add_bookmarks && read_bookmarks(&sess.doc).is_empty() {
            let label = input_paths[0]
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Belge")
                .to_string();
            let _ = write_bookmarks(&mut sess, &[new_bookmark(label, Some(1))]);
        }
        sess.path = None;
        sess.dirty = true;
        let pages = sess.page_count();
        return Ok((
            sess,
            ConversionReport {
                output_path: None,
                format_label: "PDF (.pdf)".to_string(),
                pages_processed: pages,
                items_exported: 1,
                bytes_written: 0,
                engine_used: engine,
                warnings: Vec::new(),
            },
        ));
    }

    let tmp_dir = std::env::temp_dir().join(format!("odak_conv_batch_{}", Uuid::new_v4()));
    std::fs::create_dir_all(&tmp_dir)?;
    let _guard = TempDirGuard(tmp_dir.clone());

    let mut merge_sources: Vec<MergeSourceInput> = Vec::with_capacity(input_paths.len());
    let mut engines_used: Vec<String> = Vec::new();
    let mut sessions_buf: Vec<(String, PdfSession)> = Vec::new();

    for (idx, path) in input_paths.iter().enumerate() {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        let label = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Belge")
            .to_string();

        if matches!(
            ext.as_str(),
            "pdf" | "png" | "jpg" | "jpeg" | "tif" | "tiff" | "webp" | "bmp" | "txt" | "md"
        ) && ext != "tif"
            && ext != "tiff"
        {
            // Çok sayfalı TIFF hariç temel türler doğrudan odak-pages ile de birleşebilir,
            // ancak tutarlı sığdırma ve TIFF kareleri için görselleri convert_file_to_pdf_session ile işliyoruz.
            if ext == "pdf" {
                merge_sources.push(MergeSourceInput {
                    path: path.clone(),
                    bookmark_title: Some(label),
                });
                continue;
            }
        }

        let (mut converted, eng) = convert_file_to_pdf_session(path, options, registry)?;
        engines_used.push(eng);
        let temp_pdf = tmp_dir.join(format!("part_{idx}.pdf"));
        converted.save_as(&temp_pdf)?;
        sessions_buf.push((label.clone(), converted));
        merge_sources.push(MergeSourceInput {
            path: temp_pdf,
            bookmark_title: Some(label),
        });
    }

    // merge_files_to_session tüm PDF kaynaklarını yer imleriyle eksiksiz birleştirir
    let _ = sessions_buf;
    let merged = if merge_sources.is_empty() {
        merge_via_direct_sessions(input_paths, options, registry)?
    } else {
        merge_files_to_session(&merge_sources, options.add_bookmarks, registry)?
    };
    let pages = merged.page_count();
    let engine_summary = if engines_used.is_empty() {
        "OdakPDF Yerleşik Birleştirme Motoru".to_string()
    } else {
        engines_used[0].clone()
    };

    Ok((
        merged,
        ConversionReport {
            output_path: None,
            format_label: "PDF (.pdf)".to_string(),
            pages_processed: pages,
            items_exported: input_paths.len(),
            bytes_written: 0,
            engine_used: engine_summary,
            warnings: Vec::new(),
        },
    ))
}

#[allow(dead_code)]
fn merge_via_direct_sessions(
    input_paths: &[PathBuf],
    options: &ToPdfOptions,
    registry: &FontRegistry,
) -> Result<PdfSession, ConvertOcrError> {
    let mut work = PdfSession::create_blank(595.28, 841.89);
    work.apply_mutation_with::<_, _, ConvertOcrError>("Dosyaları birleştir", |tx| {
        let root_id = resolve_root_pages_id_tx(tx)?;
        let mut all_kids = Vec::new();
        let mut bms: Vec<BookmarkNode> = Vec::new();
        for path in input_paths {
            let (sess, _) = convert_file_to_pdf_session(path, options, registry)?;
            let start = (all_kids.len() + 1) as u32;
            let pids: Vec<_> = sess.doc.get_pages().into_values().collect();
            let mut id_map = std::collections::HashMap::new();
            let cloned = clone_pages_batch_into_tx(&sess.doc, &pids, tx, root_id, &mut id_map)?;
            all_kids.extend(cloned);
            if options.add_bookmarks {
                let offset = start - 1;
                let mut remap = std::collections::HashMap::new();
                for p in 1..=(pids.len() as u32) {
                    remap.insert(p, p + offset);
                }
                let children = remap_bookmarks_for_page_map(&read_bookmarks(&sess.doc), &remap);
                let mut node = new_bookmark(
                    path.file_stem().and_then(|s| s.to_str()).unwrap_or("Belge"),
                    Some(start),
                );
                node.children = children;
                bms.push(node);
            }
        }
        set_root_pages_kids_in_tx(tx, root_id, &all_kids)?;
        if options.add_bookmarks && !bms.is_empty() {
            let pmap = all_kids
                .iter()
                .enumerate()
                .map(|(i, &pid)| ((i + 1) as u32, pid))
                .collect();
            write_bookmarks_in_tx(tx, &bms, &pmap)?;
        }
        Ok(())
    })?;
    let bytes = work.to_bytes()?;
    let mut fresh = PdfSession::from_bytes(&bytes)?;
    fresh.dirty = true;
    Ok(fresh)
}
