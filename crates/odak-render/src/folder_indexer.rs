use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use odak_core::PdfSession;
use odak_tr_locale::FolderIndex;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::error::RenderError;
use crate::text::extract_all_pages_text;

/// Yerel klasör dizinleme işleminin özet raporu.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FolderIndexReport {
    pub folder: String,
    pub scanned_files: usize,
    pub indexed_files: usize,
    pub skipped_unchanged: usize,
    pub failed_files: usize,
    pub total_pages: usize,
}

struct ExtractedDocForIndex {
    path: PathBuf,
    mtime_secs: i64,
    file_size: u64,
    title: String,
    author: String,
    pages: Vec<String>,
}

/// Belirtilen yerel klasördeki tüm `.pdf` dosyalarını özyinelemeli olarak tarar,
/// değişmemiş dosyaları atlar, değişenleri paralel çıkarımla SQLite FTS5 dizinine işler.
pub fn index_local_folder(
    index: &mut FolderIndex,
    root_dir: &Path,
) -> Result<FolderIndexReport, RenderError> {
    if !root_dir.exists() || !root_dir.is_dir() {
        return Err(RenderError::InvalidParams(format!(
            "Geçerli bir klasör yolu değil: {}",
            root_dir.display()
        )));
    }

    let mut pdf_files = Vec::new();
    collect_pdf_files(root_dir, &mut pdf_files);
    pdf_files.sort();

    let scanned_files = pdf_files.len();
    let existing_set: HashSet<PathBuf> = pdf_files.iter().cloned().collect();

    let mut to_process = Vec::new();
    let mut skipped_unchanged = 0usize;

    for path in pdf_files {
        let Ok(meta) = std::fs::metadata(&path) else {
            continue;
        };
        let file_size = meta.len();
        let mtime_secs = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);

        if index.needs_reindex(&path, mtime_secs, file_size)? {
            to_process.push((path, mtime_secs, file_size));
        } else {
            skipped_unchanged += 1;
        }
    }

    // Değişen veya yeni PDF'leri paralel olarak ayrıştır
    let results: Vec<Option<ExtractedDocForIndex>> = to_process
        .par_iter()
        .map(|(path, mtime_secs, file_size)| {
            let session = PdfSession::open(path).ok()?;
            let doc_meta = session.metadata();
            let title = if doc_meta.title.trim().is_empty() {
                session.display_name()
            } else {
                doc_meta.title
            };
            let pages: Vec<String> = extract_all_pages_text(&session.doc)
                .into_iter()
                .map(|p| p.full_text)
                .collect();
            Some(ExtractedDocForIndex {
                path: path.clone(),
                mtime_secs: *mtime_secs,
                file_size: *file_size,
                title,
                author: doc_meta.author,
                pages,
            })
        })
        .collect();

    let mut indexed_files = 0usize;
    let mut failed_files = 0usize;

    for item in results {
        match item {
            Some(doc_data) => {
                index.upsert_document(
                    &doc_data.path,
                    doc_data.mtime_secs,
                    doc_data.file_size,
                    &doc_data.title,
                    &doc_data.author,
                    &doc_data.pages,
                )?;
                indexed_files += 1;
            }
            None => failed_files += 1,
        }
    }

    let _ = index.prune_missing_files_under(root_dir, &existing_set)?;
    let stats = index.stats()?;

    Ok(FolderIndexReport {
        folder: root_dir.to_string_lossy().into_owned(),
        scanned_files,
        indexed_files,
        skipped_unchanged,
        failed_files,
        total_pages: stats.page_count,
    })
}

fn collect_pdf_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_pdf_files(&path, out);
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"))
        {
            out.push(path);
        }
    }
}
