use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};

use crate::error::ConvertOcrError;

/// Dönüştürme motoru tercihi (varsayılan tamamen bağımsız yerleşik Rust motoru).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ConvertEnginePreference {
    #[default]
    NativeStandalone,
    LocalOfficeIfAvailable,
}

/// Sistemdeki isteğe bağlı yerel ofis yazılımlarının çevrimdışı kullanılabilirlik durumu.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalOfficeCapabilities {
    pub libreoffice_path: Option<String>,
    pub ms_office_available: bool,
}

/// Genel belge/dosya dönüştürme işlem raporu.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConversionReport {
    pub output_path: Option<String>,
    pub format_label: String,
    pub pages_processed: u32,
    pub items_exported: usize,
    pub bytes_written: usize,
    pub engine_used: String,
    pub warnings: Vec<String>,
}

/// PDF oluştururken sayfa boyutuna sığdırma kipi.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum PdfPageFitMode {
    #[default]
    FitA4AutoOrient,
    FitA4Portrait,
    FitLetter,
    MatchImageNative,
}

/// Bilgisayarda yerel kurulu LibreOffice veya Microsoft Office olup olmadığını denetler (sıfır ağ).
pub fn detect_local_office_engines() -> LocalOfficeCapabilities {
    LocalOfficeCapabilities {
        libreoffice_path: find_libreoffice_binary().map(|p| p.to_string_lossy().into_owned()),
        ms_office_available: detect_local_ms_office(),
    }
}

fn find_libreoffice_binary() -> Option<PathBuf> {
    let names = if cfg!(target_os = "windows") {
        vec!["soffice.exe", "soffice.com"]
    } else {
        vec!["soffice", "libreoffice"]
    };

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
        for base in [
            r"C:\Program Files\LibreOffice\program\soffice.exe",
            r"C:\Program Files (x86)\LibreOffice\program\soffice.exe",
        ] {
            let p = PathBuf::from(base);
            if p.is_file() {
                return Some(p);
            }
        }
    }

    None
}

fn detect_local_ms_office() -> bool {
    #[cfg(target_os = "windows")]
    {
        let candidates = [
            r"C:\Program Files\Microsoft Office\root\Office16\WINWORD.EXE",
            r"C:\Program Files (x86)\Microsoft Office\root\Office16\WINWORD.EXE",
            r"C:\Program Files\Microsoft Office\Office16\WINWORD.EXE",
        ];
        candidates.iter().any(|p| Path::new(p).is_file())
    }
    #[cfg(not(target_os = "windows"))]
    {
        false
    }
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

/// İsteğe bağlı olarak yerel bilgisayardaki LibreOffice / MS Office ile Office belgesini PDF'e çevirir.
/// Başarısız olursa arayan kod sorunsuz şekilde yerleşik saf Rust motoruna geri düşer.
pub fn try_local_office_to_pdf(
    input_path: &Path,
    temp_out_dir: &Path,
) -> Result<PathBuf, ConvertOcrError> {
    if let Some(soffice) = find_libreoffice_binary() {
        let mut cmd = Command::new(&soffice);
        hide_console_window(&mut cmd);
        let status = cmd
            .args([
                "--headless",
                "--norestore",
                "--convert-to",
                "pdf",
                "--outdir",
            ])
            .arg(temp_out_dir)
            .arg(input_path)
            .output()
            .map_err(|e| {
                ConvertOcrError::ExternalBridge(format!("LibreOffice çalıştırılamadı: {e}"))
            })?;

        if status.status.success() {
            let stem = input_path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("belge");
            let out_pdf = temp_out_dir.join(format!("{stem}.pdf"));
            if out_pdf.is_file() {
                return Ok(out_pdf);
            }
        }
    }

    #[cfg(target_os = "windows")]
    if detect_local_ms_office() {
        if let Ok(pdf_path) = try_windows_ms_office_com(input_path, temp_out_dir) {
            return Ok(pdf_path);
        }
    }

    Err(ConvertOcrError::ExternalBridge(
        "Yerel MS Office veya LibreOffice bulunamadı; yerleşik dönüştürme motoru kullanılacak."
            .into(),
    ))
}

#[cfg(target_os = "windows")]
fn try_windows_ms_office_com(
    input_path: &Path,
    temp_out_dir: &Path,
) -> Result<PathBuf, ConvertOcrError> {
    let ext = input_path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    let stem = input_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("belge");
    let out_pdf = temp_out_dir.join(format!("{stem}.pdf"));

    let script = match ext.as_str() {
        "docx" | "doc" | "rtf" => {
            "$w = New-Object -ComObject Word.Application; $w.Visible = $false; try { $inP = [string]$env:ODAK_OFFICE_IN; $outP = [string]$env:ODAK_OFFICE_OUT; $d = $w.Documents.Open($inP, $false, $true); $d.SaveAs([ref]$outP, [ref]17); $d.Close($false) } finally { $w.Quit() }"
        }
        "xlsx" | "xls" => {
            "$e = New-Object -ComObject Excel.Application; $e.Visible = $false; $e.DisplayAlerts = $false; try { $b = $e.Workbooks.Open($env:ODAK_OFFICE_IN); $b.ExportAsFixedFormat(0, $env:ODAK_OFFICE_OUT); $b.Close($false) } finally { $e.Quit() }"
        }
        "pptx" | "ppt" => {
            "$p = New-Object -ComObject PowerPoint.Application; try { $pr = $p.Presentations.Open($env:ODAK_OFFICE_IN, $true, $false, $false); $pr.SaveAs($env:ODAK_OFFICE_OUT, 32); $pr.Close() } finally { $p.Quit() }"
        }
        _ => {
            return Err(ConvertOcrError::ExternalBridge(
                "MS Office COM bu dosya uzantısı için geçerli değil.".into(),
            ))
        }
    };

    let mut cmd = Command::new("powershell.exe");
    hide_console_window(&mut cmd);
    let output = cmd
        .args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", script])
        .env("ODAK_OFFICE_IN", input_path.as_os_str())
        .env("ODAK_OFFICE_OUT", out_pdf.as_os_str())
        .output()
        .map_err(|e| ConvertOcrError::ExternalBridge(e.to_string()))?;

    if output.status.success() && out_pdf.is_file() {
        Ok(out_pdf)
    } else {
        Err(ConvertOcrError::ExternalBridge(
            String::from_utf8_lossy(&output.stderr).into_owned(),
        ))
    }
}
