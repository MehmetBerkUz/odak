use std::fs::{File, OpenOptions};
use std::io::BufWriter;
use std::path::{Path, PathBuf};

use lopdf::Document;
use memmap2::Mmap;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::CoreError;

/// Atomik PDF kaydetme işleminin sonuç özeti.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaveReport {
    pub bytes_written: u64,
    pub page_count: u32,
    pub path: PathBuf,
}

struct TempFileGuard {
    path: PathBuf,
    disarmed: bool,
}

impl TempFileGuard {
    fn new(path: PathBuf) -> Self {
        Self {
            path,
            disarmed: false,
        }
    }

    fn disarm(&mut self) {
        self.disarmed = true;
    }
}

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        if !self.disarmed {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

/// PDF belgesini geçici dosyaya yazıp fiziksel diske senkronlar, yapısal bütünlüğünü doğrular
/// ve hedef dosyanın üzerine bozulmaya karşı korumalı atomik taşıma uygular.
pub fn save_document_atomic(
    doc: &mut Document,
    target_path: &Path,
) -> Result<SaveReport, CoreError> {
    save_document_atomic_with_options(doc, target_path, None)
}

/// İsteğe bağlı `lopdf::SaveOptions` (ör. `/ObjStm` ve XRef akışları veya PDF/A-1b için düz XRef)
/// kullanarak atomik PDF kaydı gerçekleştirir.
pub fn save_document_atomic_with_options(
    doc: &mut Document,
    target_path: &Path,
    options: Option<lopdf::SaveOptions>,
) -> Result<SaveReport, CoreError> {
    let parent = target_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));

    std::fs::create_dir_all(parent)?;

    let file_stem = target_path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "belge.pdf".to_string());
    let temp_name = format!("{file_stem}.{}.odak-tmp", Uuid::new_v4());
    let temp_path = parent.join(temp_name);
    let mut guard = TempFileGuard::new(temp_path.clone());

    let expected_pages = doc.get_pages().len() as u32;

    {
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp_path)?;
        let mut writer = BufWriter::new(file);
        match options {
            Some(opts) => {
                if !opts.use_xref_streams {
                    doc.reference_table.cross_reference_type =
                        lopdf::xref::XrefType::CrossReferenceTable;
                }
                doc.save_with_options(&mut writer, opts)
            }
            None => doc.save_to(&mut writer),
        }
        .map_err(|e| CoreError::AtomicSave(format!("PDF serileştirme hatası: {e}")))?;
        use std::io::Write;
        writer.flush()?;
        writer.get_ref().sync_all()?;
    }

    // Yazılan geçici dosya üzerinde hızlı yapısal bütünlük doğrulaması
    let bytes_written = std::fs::metadata(&temp_path)?.len();
    {
        let verify_file = File::open(&temp_path)?;
        // SAFETY: Geçici dosya yalnızca bu işlem tarafından yazıldı ve şu anda kapatılmış durumda.
        let mmap = unsafe { Mmap::map(&verify_file)? };
        let verified = Document::load_mem(&mmap).map_err(|e| {
            CoreError::AtomicSave(format!("Kayıt sonrası doğrulama başarısız: {e}"))
        })?;
        let has_root = verified.trailer.get(b"Root").is_ok();
        if !has_root {
            return Err(CoreError::AtomicSave(
                "Kayıt doğrulamasında /Catalog (Root) nesnesi eksik.".into(),
            ));
        }
        let verified_pages = verified.get_pages().len() as u32;
        if verified_pages != expected_pages {
            return Err(CoreError::AtomicSave(format!(
                "Sayfa sayısı uyuşmazlığı: beklenen {expected_pages}, doğrulanan {verified_pages}"
            )));
        }
    }

    atomic_replace_file(&temp_path, target_path)?;
    guard.disarm();

    #[cfg(not(target_os = "windows"))]
    if let Ok(dir) = File::open(parent) {
        let _ = dir.sync_all();
    }

    Ok(SaveReport {
        bytes_written,
        page_count: expected_pages,
        path: target_path.to_path_buf(),
    })
}

#[cfg(target_os = "windows")]
fn atomic_replace_file(src: &Path, dst: &Path) -> Result<(), CoreError> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{
        MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
    };

    let src_wide: Vec<u16> = src.as_os_str().encode_wide().chain(Some(0)).collect();
    let dst_wide: Vec<u16> = dst.as_os_str().encode_wide().chain(Some(0)).collect();

    let ok = unsafe {
        MoveFileExW(
            src_wide.as_ptr(),
            dst_wide.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if ok == 0 {
        return Err(CoreError::AtomicSave(format!(
            "Windows atomik dosya değiştirme başarısız: {}",
            std::io::Error::last_os_error()
        )));
    }
    Ok(())
}

#[cfg(not(target_os = "windows"))]
fn atomic_replace_file(src: &Path, dst: &Path) -> Result<(), CoreError> {
    std::fs::rename(src, dst).map_err(|e| {
        CoreError::AtomicSave(format!("Hedef dosya atomik olarak güncellenemedi: {e}"))
    })
}
