use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use lopdf::{Document, ObjectId};
use odak_core::{
    read_bookmarks, save_document_atomic, BookmarkDestType, BookmarkNode, PdfSession,
};
use odak_fonts::FontRegistry;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::cloner::{
    build_image_page_in_tx, build_text_pages_in_tx, clone_pages_batch_into_tx,
    flatten_pages_tree_in_tx, parse_page_range_expression, remap_bookmarks_for_page_map,
    resolve_root_pages_id_tx, set_root_pages_kids_in_tx, write_bookmarks_in_tx,
};
use crate::error::PagesError;

/// Birleştirilecek tek bir yerel kaynak dosyası (PDF, görsel veya UTF-8 düz metin).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MergeSourceInput {
    pub path: PathBuf,
    pub bookmark_title: Option<String>,
}

/// Dosya birleştirme sonucunun özeti.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MergeReport {
    pub output_path: Option<String>,
    pub total_pages: u32,
    pub merged_files: usize,
}

/// Belge bölme kipleri.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SplitMode {
    PagesPerFile { pages_per_file: u32 },
    MaxBytes { max_bytes: u64 },
    ByTopLevelBookmarks,
    CustomRanges { ranges: Vec<String> },
}

/// Bölünen her çıktı PDF dosyası için rapor girdisi.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SplitFileEntry {
    pub path: String,
    pub start_page: u32,
    pub end_page: u32,
    pub page_count: u32,
    pub bytes_written: usize,
    pub bookmark_title: Option<String>,
}

/// Toplu belge bölme işlemi raporu.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SplitReport {
    pub output_dir: String,
    pub files: Vec<SplitFileEntry>,
}

#[derive(Clone, Copy)]
enum SourceKind {
    Pdf,
    Image,
    Text,
}

fn classify_source_kind(path: &Path) -> Result<SourceKind, PagesError> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "pdf" => Ok(SourceKind::Pdf),
        "png" | "jpg" | "jpeg" | "webp" | "bmp" | "tif" | "tiff" => Ok(SourceKind::Image),
        "txt" | "md" => Ok(SourceKind::Text),
        _ => Err(PagesError::UnsupportedFormat(format!(
            "Desteklenmeyen dosya biçimi: '{}'. Desteklenenler: PDF, PNG, JPEG, WebP, BMP, TIFF, TXT, MD.",
            path.display()
        ))),
    }
}

/// Birden fazla PDF, görsel ve UTF-8 metin dosyasını tek bir yeni `PdfSession` oturumunda birleştirir.
pub fn merge_files_to_session(
    sources: &[MergeSourceInput],
    add_bookmarks: bool,
    registry: &FontRegistry,
) -> Result<PdfSession, PagesError> {
    if sources.is_empty() {
        return Err(PagesError::Message(
            "Birleştirmek için en az bir dosya seçin.".into(),
        ));
    }

    let mut work = PdfSession::create_blank(595.28, 841.89);
    let mut final_kids: Vec<ObjectId> = Vec::new();
    let mut final_bookmarks: Vec<BookmarkNode> = Vec::new();

    work.apply_mutation_with::<_, _, PagesError>("Dosyaları birleştir", |tx| {
        let root_pages_id = resolve_root_pages_id_tx(tx)?;

        for src in sources {
            let kind = classify_source_kind(&src.path)?;
            let start_page_idx = (final_kids.len() + 1) as u32;
            let default_label = src
                .path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Belge")
                .to_string();
            let label = src
                .bookmark_title
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(&default_label)
                .to_string();

            match kind {
                SourceKind::Pdf => {
                    let src_sess = PdfSession::open(&src.path)?;
                    let src_pids: Vec<ObjectId> =
                        src_sess.doc.get_pages().into_values().collect();
                    if src_pids.is_empty() {
                        continue;
                    }
                    let mut id_map = HashMap::new();
                    let cloned = clone_pages_batch_into_tx(
                        &src_sess.doc,
                        &src_pids,
                        tx,
                        root_pages_id,
                        &mut id_map,
                    )?;
                    final_kids.extend(cloned);

                    if add_bookmarks {
                        let offset = start_page_idx - 1;
                        let src_bms = read_bookmarks(&src_sess.doc);
                        let mut remap = HashMap::new();
                        for p in 1..=(src_pids.len() as u32) {
                            remap.insert(p, p + offset);
                        }
                        let shifted = remap_bookmarks_for_page_map(&src_bms, &remap);
                        final_bookmarks.push(BookmarkNode {
                            id: format!("bm-merge-{}", Uuid::new_v4()),
                            title: label,
                            target_page: Some(start_page_idx),
                            dest_type: BookmarkDestType::Fit,
                            dest_top: None,
                            dest_zoom: None,
                            color_rgb: None,
                            bold: true,
                            italic: false,
                            expanded: true,
                            children: shifted,
                        });
                    }
                }
                SourceKind::Image => {
                    let bytes = std::fs::read(&src.path)?;
                    let pid = build_image_page_in_tx(tx, root_pages_id, &bytes, None, true)?;
                    final_kids.push(pid);
                    if add_bookmarks {
                        final_bookmarks.push(BookmarkNode {
                            id: format!("bm-merge-{}", Uuid::new_v4()),
                            title: label,
                            target_page: Some(start_page_idx),
                            dest_type: BookmarkDestType::Fit,
                            dest_top: None,
                            dest_zoom: None,
                            color_rgb: None,
                            bold: false,
                            italic: false,
                            expanded: true,
                            children: Vec::new(),
                        });
                    }
                }
                SourceKind::Text => {
                    let raw_text = std::fs::read_to_string(&src.path).map_err(|e| {
                        PagesError::Message(format!(
                            "Metin dosyası UTF-8 olarak okunamadı ({}): {e}",
                            src.path.display()
                        ))
                    })?;
                    let clean_text = raw_text.strip_prefix('\u{FEFF}').unwrap_or(&raw_text);
                    let text_pids =
                        build_text_pages_in_tx(tx, root_pages_id, clean_text, registry)?;
                    final_kids.extend(text_pids);
                    if add_bookmarks {
                        final_bookmarks.push(BookmarkNode {
                            id: format!("bm-merge-{}", Uuid::new_v4()),
                            title: label,
                            target_page: Some(start_page_idx),
                            dest_type: BookmarkDestType::Fit,
                            dest_top: None,
                            dest_zoom: None,
                            color_rgb: None,
                            bold: false,
                            italic: false,
                            expanded: true,
                            children: Vec::new(),
                        });
                    }
                }
            }
        }

        if final_kids.is_empty() {
            return Err(PagesError::EmptyDocument);
        }
        set_root_pages_kids_in_tx(tx, root_pages_id, &final_kids)?;

        if add_bookmarks && !final_bookmarks.is_empty() {
            let page_map: BTreeMap<u32, ObjectId> = final_kids
                .iter()
                .enumerate()
                .map(|(i, &pid)| ((i + 1) as u32, pid))
                .collect();
            write_bookmarks_in_tx(tx, &final_bookmarks, &page_map)?;
        }

        Ok(())
    })?;

    let bytes = work.to_bytes()?;
    let mut fresh = PdfSession::from_bytes(&bytes)?;
    fresh.dirty = true;
    Ok(fresh)
}

/// Açık `PdfSession` oturumuna geri alınabilir biçimde bir veya daha fazla dosyayı ekler.
pub fn append_files_to_session(
    session: &mut PdfSession,
    sources: &[MergeSourceInput],
    insert_after_page: Option<u32>,
    add_bookmarks: bool,
    registry: &FontRegistry,
) -> Result<MergeReport, PagesError> {
    if sources.is_empty() {
        return Err(PagesError::Message(
            "Eklemek için en az bir dosya seçin.".into(),
        ));
    }

    let current_total = session.page_count();
    let after_page = insert_after_page.unwrap_or(current_total).min(current_total);
    let existing_bookmarks = read_bookmarks(&session.doc);

    // Önce kaynak dosyaları kendi geçici oturumumuzda birleştirip ardından açık oturuma tek işlemle ekleyelim
    let staged = merge_files_to_session(sources, add_bookmarks, registry)?;
    let staged_pids: Vec<ObjectId> = staged.doc.get_pages().into_values().collect();
    let staged_count = staged_pids.len() as u32;
    let staged_bookmarks = read_bookmarks(&staged.doc);

    session.apply_mutation_with::<_, _, PagesError>("Dosyaları belgeye ekle", |tx| {
        let (root_pages_id, mut kids) = flatten_pages_tree_in_tx(tx)?;
        let mut id_map = HashMap::new();
        let inserted = clone_pages_batch_into_tx(
            &staged.doc,
            &staged_pids,
            tx,
            root_pages_id,
            &mut id_map,
        )?;
        let split_at = after_page as usize;
        let tail = kids.split_off(split_at);
        kids.extend(inserted);
        kids.extend(tail);
        set_root_pages_kids_in_tx(tx, root_pages_id, &kids)?;

        if add_bookmarks || !existing_bookmarks.is_empty() {
            let mut remap_existing = HashMap::new();
            for p in 1..=current_total {
                let shifted = if p > after_page { p + staged_count } else { p };
                remap_existing.insert(p, shifted);
            }
            let mut combined = remap_bookmarks_for_page_map(&existing_bookmarks, &remap_existing);

            if add_bookmarks && !staged_bookmarks.is_empty() {
                let mut remap_staged = HashMap::new();
                for p in 1..=staged_count {
                    remap_staged.insert(p, p + after_page);
                }
                combined.extend(remap_bookmarks_for_page_map(&staged_bookmarks, &remap_staged));
            }

            let page_map: BTreeMap<u32, ObjectId> = kids
                .iter()
                .enumerate()
                .map(|(i, &pid)| ((i + 1) as u32, pid))
                .collect();
            write_bookmarks_in_tx(tx, &combined, &page_map)?;
        }

        Ok(())
    })?;

    Ok(MergeReport {
        output_path: session
            .path
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned()),
        total_pages: session.page_count(),
        merged_files: sources.len(),
    })
}

/// Bir PDF belgesini sayfa sayısına, hedef bayt boyutuna, üst düzey yer imlerine veya
/// özel sayfa aralıklarına göre birden çok PDF dosyasına böler ve atomik olarak kaydeder.
pub fn split_document(
    doc: &Document,
    output_dir: &Path,
    filename_prefix: &str,
    mode: &SplitMode,
) -> Result<SplitReport, PagesError> {
    let page_map = doc.get_pages();
    let total = page_map.len() as u32;
    if total == 0 {
        return Err(PagesError::EmptyDocument);
    }

    std::fs::create_dir_all(output_dir)?;
    let prefix = sanitize_filename_part(if filename_prefix.trim().is_empty() {
        "belge"
    } else {
        filename_prefix.trim()
    });
    let bookmarks = read_bookmarks(doc);

    let chunk_specs: Vec<(Vec<u32>, Option<String>)> = match mode {
        SplitMode::PagesPerFile { pages_per_file } => {
            let step = (*pages_per_file).max(1);
            let mut list = Vec::new();
            let mut start = 1u32;
            while start <= total {
                let end = (start + step - 1).min(total);
                list.push(((start..=end).collect(), None));
                start = end + 1;
            }
            list
        }
        SplitMode::ByTopLevelBookmarks => {
            let mut anchors: Vec<(u32, String)> = Vec::new();
            let mut seen_pages = HashSet::new();
            for bm in &bookmarks {
                if let Some(p) = bm.target_page {
                    if p >= 1 && p <= total && seen_pages.insert(p) {
                        anchors.push((p, bm.title.clone()));
                    }
                }
            }
            anchors.sort_by_key(|(p, _)| *p);
            if anchors.is_empty() {
                vec![((1..=total).collect(), Some("Tum_Sayfalar".to_string()))]
            } else {
                let mut list = Vec::new();
                if anchors[0].0 > 1 {
                    list.push(((1..anchors[0].0).collect(), Some("Baslangic".to_string())));
                }
                for idx in 0..anchors.len() {
                    let s = anchors[idx].0;
                    let e = if idx + 1 < anchors.len() {
                        anchors[idx + 1].0 - 1
                    } else {
                        total
                    };
                    if s <= e {
                        list.push(((s..=e).collect(), Some(anchors[idx].1.clone())));
                    }
                }
                list
            }
        }
        SplitMode::CustomRanges { ranges } => {
            if ranges.is_empty() {
                return Err(PagesError::InvalidRange(
                    "Özel bölme için en az bir sayfa aralığı girin.".into(),
                ));
            }
            let mut list = Vec::new();
            for expr in ranges {
                let pages = parse_page_range_expression(expr, total)?;
                list.push((pages, None));
            }
            list
        }
        SplitMode::MaxBytes { max_bytes } => {
            let limit = (*max_bytes).max(1024);
            let mut list = Vec::new();
            let mut start = 1u32;
            while start <= total {
                let mut end = start;
                while end < total {
                    let candidate_pages: Vec<u32> = (start..=end + 1).collect();
                    let mut cand_sess = build_chunk_session(doc, &candidate_pages, &bookmarks)?;
                    let bytes = cand_sess.to_bytes()?;
                    if bytes.len() as u64 <= limit {
                        end += 1;
                    } else {
                        break;
                    }
                }
                list.push(((start..=end).collect(), None));
                start = end + 1;
            }
            list
        }
    };

    let mut entries = Vec::with_capacity(chunk_specs.len());
    for (idx, (pages, title_opt)) in chunk_specs.into_iter().enumerate() {
        let start_page = *pages.first().unwrap_or(&1);
        let end_page = *pages.last().unwrap_or(&start_page);
        let suffix = title_opt
            .as_deref()
            .map(|t| format!("_{}", sanitize_filename_part(t)))
            .unwrap_or_default();
        let file_name = format!("{prefix}_bolum_{:03}{suffix}.pdf", idx + 1);
        let out_path = output_dir.join(&file_name);

        let mut chunk_sess = build_chunk_session(doc, &pages, &bookmarks)?;
        let save_rep = save_document_atomic(&mut chunk_sess.doc, &out_path)?;

        entries.push(SplitFileEntry {
            path: save_rep.path.to_string_lossy().into_owned(),
            start_page,
            end_page,
            page_count: save_rep.page_count,
            bytes_written: save_rep.bytes_written as usize,
            bookmark_title: title_opt,
        });
    }

    Ok(SplitReport {
        output_dir: output_dir.to_string_lossy().into_owned(),
        files: entries,
    })
}

pub(crate) fn build_chunk_session(
    src_doc: &Document,
    pages: &[u32],
    src_bookmarks: &[BookmarkNode],
) -> Result<PdfSession, PagesError> {
    if pages.is_empty() {
        return Err(PagesError::EmptyDocument);
    }
    let src_map = src_doc.get_pages();
    let max_p = src_map.len() as u32;
    let mut src_pids = Vec::with_capacity(pages.len());
    let mut page_remap = HashMap::new();

    for (new_idx, &old_p) in pages.iter().enumerate() {
        if old_p == 0 || old_p > max_p {
            return Err(PagesError::InvalidRange(format!(
                "Geçersiz sayfa numarası: {old_p} (1-{max_p})"
            )));
        }
        let pid = src_map[&old_p];
        src_pids.push(pid);
        page_remap.entry(old_p).or_insert((new_idx + 1) as u32);
    }

    let mut work = PdfSession::create_blank(595.28, 841.89);
    let remapped_bms = remap_bookmarks_for_page_map(src_bookmarks, &page_remap);

    work.apply_mutation_with::<_, _, PagesError>("Bölüm oluştur", |tx| {
        let root_pages_id = resolve_root_pages_id_tx(tx)?;
        let mut id_map = HashMap::new();
        let new_kids =
            clone_pages_batch_into_tx(src_doc, &src_pids, tx, root_pages_id, &mut id_map)?;
        set_root_pages_kids_in_tx(tx, root_pages_id, &new_kids)?;

        if !remapped_bms.is_empty() {
            let new_page_map: BTreeMap<u32, ObjectId> = new_kids
                .iter()
                .enumerate()
                .map(|(i, &pid)| ((i + 1) as u32, pid))
                .collect();
            write_bookmarks_in_tx(tx, &remapped_bms, &new_page_map)?;
        }
        Ok(())
    })?;

    let bytes = work.to_bytes()?;
    let mut clean = PdfSession::from_bytes(&bytes)?;
    clean.dirty = true;
    Ok(clean)
}

fn sanitize_filename_part(input: &str) -> String {
    let mut out = String::new();
    for ch in input.trim().chars() {
        if ch.is_alphanumeric() || ch == '-' || ch == '_' {
            out.push(ch);
        } else if ch.is_whitespace() && !out.ends_with('_') {
            out.push('_');
        }
        if out.chars().count() >= 48 {
            break;
        }
    }
    let trimmed = out.trim_matches('_').to_string();
    if trimmed.is_empty() {
        "bolum".to_string()
    } else {
        trimmed
    }
}
