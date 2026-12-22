use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::PlatformError;

/// Sistemde algılanan yerel tarayıcı aygıtı özeti.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScannerDevice {
    pub id: String,
    pub name: String,
    pub manufacturer: String,
    pub backend: String,
}

/// Tarama renk kipi.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[derive(Default)]
pub enum ScanColorMode {
    #[default]
    Color,
    Grayscale,
    BlackWhite,
}


/// Tek sayfa yerel tarama seçenekleri.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScanOptions {
    pub device_id: Option<String>,
    pub dpi: u32,
    pub color_mode: ScanColorMode,
    pub page_width_mm: Option<f32>,
    pub page_height_mm: Option<f32>,
}

impl Default for ScanOptions {
    fn default() -> Self {
        Self {
            device_id: None,
            dpi: 200,
            color_mode: ScanColorMode::Color,
            page_width_mm: None,
            page_height_mm: None,
        }
    }
}

/// Tarayıcıdan veya yerel taranmış görsel dosyasından alınan tek sayfa çıktısı.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScannedPage {
    pub image_bytes: Vec<u8>,
    pub mime_type: String,
    pub dpi: u32,
    pub source_name: String,
}

/// Sistemde bağlı yerel tarayıcıları (Windows'ta WIA 2.0, Linux'ta yerel SANE `scanimage`) listeler.
pub fn list_local_scanners() -> Result<Vec<ScannerDevice>, PlatformError> {
    list_scanners_impl()
}

/// Bağlı yerel tarayıcıdan tek sayfa tarama alır.
pub fn scan_single_page(options: &ScanOptions) -> Result<ScannedPage, PlatformError> {
    scan_single_page_impl(options)
}

/// Önceden taranmış yerel görsel dosyasını (PNG/JPEG/TIFF/BMP/WebP) `ScannedPage` olarak yükler.
pub fn load_scanned_image_file(path: &Path, dpi: u32) -> Result<ScannedPage, PlatformError> {
    let bytes = std::fs::read(path)?;
    if bytes.len() < 8 {
        return Err(PlatformError::InvalidImage(
            "Seçilen görsel dosyası boş veya geçersiz.".into(),
        ));
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    let mime_type = match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "tif" | "tiff" => "image/tiff",
        "bmp" => "image/bmp",
        "webp" => "image/webp",
        _ => {
            if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
                "image/png"
            } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
                "image/jpeg"
            } else if bytes.starts_with(b"BM") {
                "image/bmp"
            } else {
                return Err(PlatformError::InvalidImage(format!(
                    "Desteklenmeyen taranmış görsel uzantısı: .{ext}"
                )));
            }
        }
    }
    .to_string();

    let source_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("taranan_sayfa")
        .to_string();

    Ok(ScannedPage {
        image_bytes: bytes,
        mime_type,
        dpi: dpi.clamp(72, 1200),
        source_name,
    })
}

#[cfg(target_os = "windows")]
#[derive(Debug, Deserialize)]
struct RawWiaDevice {
    id: String,
    name: String,
    manufacturer: String,
}

#[cfg(target_os = "windows")]
fn list_scanners_impl() -> Result<Vec<ScannerDevice>, PlatformError> {
    use std::os::windows::process::CommandExt;
    use std::process::Command;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let script = r#"
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
try {
  $dm = New-Object -ComObject WIA.DeviceManager
  $items = @()
  foreach ($info in $dm.DeviceInfos) {
    if ($info.Type -eq 1) {
      $name = try { [string]$info.Properties['Name'].Value } catch { 'WIA Tarayıcı' }
      $mfg = try { [string]$info.Properties['Manufacturer'].Value } catch { '' }
      $items += [PSCustomObject]@{ id = [string]$info.DeviceID; name = $name; manufacturer = $mfg }
    }
  }
  ConvertTo-Json -InputObject $items -Compress
} catch {
  '[]'
}
"#;
    let out = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()?;

    if !out.status.success() {
        return Ok(Vec::new());
    }
    let raw = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if raw.is_empty() || raw == "null" {
        return Ok(Vec::new());
    }
    let parsed: Vec<RawWiaDevice> = if raw.starts_with('[') {
        serde_json::from_str(&raw).unwrap_or_default()
    } else {
        serde_json::from_str::<RawWiaDevice>(&raw)
            .map(|one| vec![one])
            .unwrap_or_default()
    };

    Ok(parsed
        .into_iter()
        .map(|d| ScannerDevice {
            id: d.id,
            name: d.name,
            manufacturer: d.manufacturer,
            backend: "Windows WIA 2.0".to_string(),
        })
        .collect())
}

#[cfg(target_os = "windows")]
fn scan_single_page_impl(options: &ScanOptions) -> Result<ScannedPage, PlatformError> {
    use std::os::windows::process::CommandExt;
    use std::process::Command;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let dpi = options.dpi.clamp(72, 1200);
    let intent = match options.color_mode {
        ScanColorMode::Color => "1",
        ScanColorMode::Grayscale => "2",
        ScanColorMode::BlackWhite => "4",
    };

    let uniq = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let tmp_path = std::env::temp_dir().join(format!(
        "odak_scan_{}_{}.bmp",
        std::process::id(),
        uniq
    ));
    let _ = std::fs::remove_file(&tmp_path);

    let script = r#"
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$dm = New-Object -ComObject WIA.DeviceManager
$target = $null
foreach ($info in $dm.DeviceInfos) {
  if ($info.Type -eq 1) {
    if (-not $env:ODAK_SCAN_DEVICE -or $info.DeviceID -eq $env:ODAK_SCAN_DEVICE) {
      $target = $info
      break
    }
  }
}
if ($null -eq $target) {
  Write-Error 'NO_WIA_DEVICE'
  exit 2
}
$devName = try { [string]$target.Properties['Name'].Value } catch { 'WIA Tarayıcı' }
$dev = $target.Connect()
$item = $dev.Items[1]
$dpi = [int]$env:ODAK_SCAN_DPI
$intent = [int]$env:ODAK_SCAN_INTENT
foreach ($p in $item.Properties) {
  if ($p.PropertyID -eq 6147 -or $p.PropertyID -eq 6148) { try { $p.Value = $dpi } catch {} }
  if ($p.PropertyID -eq 6146) { try { $p.Value = $intent } catch {} }
}
$img = $item.Transfer('{B96B3CAB-0728-11D3-9D7B-0000F81EF32E}')
$img.SaveFile($env:ODAK_SCAN_OUT)
Write-Output $devName
"#;

    let out = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", script])
        .env("ODAK_SCAN_OUT", tmp_path.as_os_str())
        .env("ODAK_SCAN_DEVICE", options.device_id.as_deref().unwrap_or(""))
        .env("ODAK_SCAN_DPI", dpi.to_string())
        .env("ODAK_SCAN_INTENT", intent)
        .creation_flags(CREATE_NO_WINDOW)
        .output()?;

    let img_bytes = std::fs::read(&tmp_path);
    let _ = std::fs::remove_file(&tmp_path);

    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        if stderr.contains("NO_WIA_DEVICE") || out.status.code() == Some(2) {
            return Err(PlatformError::NoScannerFound(
                "Bilgisayara bağlı bir WIA tarayıcı bulunamadı.".into(),
            ));
        }
        return Err(PlatformError::ScanFailed(stderr.trim().to_string()));
    }

    let bytes = img_bytes.map_err(|e| {
        PlatformError::ScanFailed(format!("Tarama çıktısı okunamadı: {e}"))
    })?;
    let source_name = String::from_utf8_lossy(&out.stdout).trim().to_string();

    Ok(ScannedPage {
        image_bytes: bytes,
        mime_type: "image/bmp".to_string(),
        dpi,
        source_name: if source_name.is_empty() {
            "WIA Tarayıcı".to_string()
        } else {
            source_name
        },
    })
}

#[cfg(not(target_os = "windows"))]
fn list_scanners_impl() -> Result<Vec<ScannerDevice>, PlatformError> {
    let Ok(out) = std::process::Command::new("scanimage")
        .args(["-f", "%d|%v|%m%n"])
        .output()
    else {
        return Ok(Vec::new());
    };
    if !out.status.success() {
        return Ok(Vec::new());
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut devices = Vec::new();
    for line in text.lines() {
        let parts: Vec<&str> = line.split('|').collect();
        if !parts.is_empty() && !parts[0].trim().is_empty() {
            let id = parts[0].trim().to_string();
            let manufacturer = parts.get(1).copied().unwrap_or("").trim().to_string();
            let model = parts.get(2).copied().unwrap_or("").trim();
            let name = if model.is_empty() {
                id.clone()
            } else if manufacturer.is_empty() {
                model.to_string()
            } else {
                format!("{manufacturer} {model}")
            };
            devices.push(ScannerDevice {
                id,
                name,
                manufacturer,
                backend: "SANE".to_string(),
            });
        }
    }
    Ok(devices)
}

#[cfg(not(target_os = "windows"))]
fn scan_single_page_impl(options: &ScanOptions) -> Result<ScannedPage, PlatformError> {
    let dpi = options.dpi.clamp(72, 1200);
    let mode = match options.color_mode {
        ScanColorMode::Color => "Color",
        ScanColorMode::Grayscale => "Gray",
        ScanColorMode::BlackWhite => "Lineart",
    };

    let mut cmd = std::process::Command::new("scanimage");
    if let Some(id) = options.device_id.as_deref().filter(|s| !s.trim().is_empty()) {
        cmd.args(["-d", id]);
    }
    cmd.args(["--format=png", "--resolution", &dpi.to_string(), "--mode", mode]);

    let out = match cmd.output() {
        Ok(o) => o,
        Err(_) => {
            return Err(PlatformError::NoScannerFound(
                "Bağlı yerel tarayıcı bulunamadı. Taranmış yerel görsel dosyasından sayfa ekleyebilirsiniz."
                    .into(),
            ));
        }
    };

    if !out.status.success() || out.stdout.len() < 8 {
        let err = String::from_utf8_lossy(&out.stderr);
        if err.contains("no SANE devices found") || out.stdout.is_empty() {
            return Err(PlatformError::NoScannerFound(
                "Bağlı yerel tarayıcı bulunamadı. Taranmış yerel görsel dosyasından sayfa ekleyebilirsiniz."
                    .into(),
            ));
        }
        return Err(PlatformError::ScanFailed(err.trim().to_string()));
    }

    Ok(ScannedPage {
        image_bytes: out.stdout,
        mime_type: "image/png".to_string(),
        dpi,
        source_name: options
            .device_id
            .clone()
            .unwrap_or_else(|| "SANE Tarayıcı".to_string()),
    })
}
