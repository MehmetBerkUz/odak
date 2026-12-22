use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use ttf_parser::{name_id, Face};

use crate::error::FontError;

/// Yazıtipi aile ve kalın/italik stil seçimi.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FontStyle {
    pub family: String,
    pub bold: bool,
    pub italic: bool,
}

impl Default for FontStyle {
    fn default() -> Self {
        Self {
            family: "Liberation Sans".to_string(),
            bold: false,
            italic: false,
        }
    }
}

/// Çözümlenmiş TrueType yazıtipi verisi ve üstbilgisi.
#[derive(Debug, Clone)]
pub struct ResolvedFont {
    pub family_name: String,
    pub postscript_name: String,
    pub ttf_bytes: Arc<Vec<u8>>,
    pub face_index: u32,
    pub bold: bool,
    pub italic: bool,
}

#[derive(Debug, Clone)]
struct IndexedFontEntry {
    family_name: String,
    postscript_name: String,
    bold: bool,
    italic: bool,
    path: Option<PathBuf>,
    bytes: Option<Arc<Vec<u8>>>,
}

/// Çevrimdışı paketlenmiş Unicode yazıtiplerini (`resources/fonts/`) ve isteğe bağlı yerel sistem
/// TrueType yazıtiplerini yöneten, Türkçe karakter eksikliğinde otomatik Unicode yükseltmesi yapan kayıt defteri.
pub struct FontRegistry {
    entries: Vec<IndexedFontEntry>,
}

impl Default for FontRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl FontRegistry {
    pub fn new() -> Self {
        let mut entries = Vec::new();
        for dir in candidate_font_dirs() {
            if dir.exists() && dir.is_dir() {
                scan_font_dir(&dir, &mut entries, true, 0);
            }
        }
        // Yerel sistem yazıtiplerini (Windows / Linux) yollarıyla indeksle
        for sys_dir in system_font_dirs() {
            if sys_dir.exists() && sys_dir.is_dir() {
                scan_font_dir(&sys_dir, &mut entries, false, 0);
            }
        }
        Self { entries }
    }

    /// Kullanılabilir tüm yazıtipi aile adlarını döndürür.
    pub fn list_families(&self) -> Vec<String> {
        let mut set = BTreeSet::new();
        for e in &self.entries {
            set.insert(e.family_name.clone());
        }
        set.into_iter().collect()
    }

    /// Verilen TTF baytlarının metindeki tüm yazdırılabilir karakterleri içerip içermediğini denetler.
    pub fn supports_text(ttf_bytes: &[u8], face_index: u32, text: &str) -> bool {
        let Ok(face) = Face::parse(ttf_bytes, face_index) else {
            return false;
        };
        for ch in text.chars() {
            if ch.is_control() {
                continue;
            }
            if face.glyph_index(ch).is_none() {
                return false;
            }
        }
        true
    }

    /// Verilen aile/stil ve metin için tüm Türkçe ve İngilizce karakterleri destekleyen yazıtipini çözümler.
    pub fn resolve_for_text(
        &self,
        family: &str,
        bold: bool,
        italic: bool,
        text: &str,
    ) -> Result<ResolvedFont, FontError> {
        let mapped_family = map_standard_family_alias(family);

        let mut candidates: Vec<&IndexedFontEntry> = self
            .entries
            .iter()
            .filter(|e| e.family_name.eq_ignore_ascii_case(mapped_family))
            .collect();

        if candidates.is_empty() {
            candidates = self
                .entries
                .iter()
                .filter(|e| e.family_name.eq_ignore_ascii_case("Liberation Sans"))
                .collect();
        }

        // Tam stil eşleşmesini öne al
        candidates.sort_by_key(|e| {
            let style_score =
                u8::from(e.bold != bold) * 2 + u8::from(e.italic != italic);
            let bundled_score = u8::from(e.bytes.is_none());
            (style_score, bundled_score)
        });

        for entry in candidates {
            if let Ok(resolved) = materialize_entry(entry) {
                if Self::supports_text(&resolved.ttf_bytes, resolved.face_index, text) {
                    return Ok(resolved);
                }
            }
        }

        // İstenen ailede Türkçe glif eksikse paketlenmiş Liberation Sans'a güvenli yükseltme yap
        let mut fallback: Vec<&IndexedFontEntry> = self
            .entries
            .iter()
            .filter(|e| e.family_name.eq_ignore_ascii_case("Liberation Sans"))
            .collect();
        fallback.sort_by_key(|e| u8::from(e.bold != bold) * 2 + u8::from(e.italic != italic));

        for entry in fallback {
            if let Ok(resolved) = materialize_entry(entry) {
                if Self::supports_text(&resolved.ttf_bytes, resolved.face_index, text) {
                    return Ok(resolved);
                }
            }
        }

        // Herhangi bir paketlenmiş yazıtipiyle dene
        for entry in &self.entries {
            if entry.bytes.is_some() {
                if let Ok(resolved) = materialize_entry(entry) {
                    return Ok(resolved);
                }
            }
        }

        Err(FontError::NotFound(format!(
            "'{family}' ve yedek Unicode yazıtipleri resources/fonts altında bulunamadı."
        )))
    }
}

fn materialize_entry(entry: &IndexedFontEntry) -> Result<ResolvedFont, FontError> {
    let bytes = if let Some(b) = &entry.bytes {
        b.clone()
    } else if let Some(p) = &entry.path {
        Arc::new(std::fs::read(p)?)
    } else {
        return Err(FontError::NotFound(entry.family_name.clone()));
    };
    Ok(ResolvedFont {
        family_name: entry.family_name.clone(),
        postscript_name: entry.postscript_name.clone(),
        ttf_bytes: bytes,
        face_index: 0,
        bold: entry.bold,
        italic: entry.italic,
    })
}

fn map_standard_family_alias(family: &str) -> &str {
    let cleaned = family
        .split('+')
        .next_back()
        .unwrap_or(family)
        .trim();
    let lower = cleaned.to_ascii_lowercase();
    if lower.contains("courier") || lower.contains("consolas") || lower.contains("mono") {
        "Liberation Mono"
    } else if lower.contains("times") || lower.contains("georgia") || lower.contains("serif") {
        "Liberation Serif"
    } else if lower.contains("helvetica")
        || lower.contains("arial")
        || lower.contains("calibri")
        || lower.contains("segoe")
        || lower.contains("sans")
    {
        "Liberation Sans"
    } else {
        cleaned
    }
}

fn candidate_font_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(p) = exe.parent() {
            dirs.push(p.join("resources").join("fonts"));
            dirs.push(p.join("fonts"));
        }
    }
    dirs.push(PathBuf::from("resources/fonts"));
    dirs.push(PathBuf::from("../resources/fonts"));
    dirs.push(PathBuf::from("../../resources/fonts"));
    dirs.push(PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../resources/fonts"
    )));
    dirs
}

fn system_font_dirs() -> Vec<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        let mut dirs = Vec::new();
        if let Ok(windir) = std::env::var("WINDIR") {
            dirs.push(PathBuf::from(windir).join("Fonts"));
        } else {
            dirs.push(PathBuf::from(r"C:\Windows\Fonts"));
        }
        dirs
    }
    #[cfg(not(target_os = "windows"))]
    {
        vec![PathBuf::from("/usr/share/fonts/truetype/dejavu")]
    }
}

fn scan_font_dir(
    dir: &Path,
    entries: &mut Vec<IndexedFontEntry>,
    eager_load: bool,
    depth: usize,
) {
    if depth > 2 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        let path = entry.path();
        if path.is_dir() {
            scan_font_dir(&path, entries, eager_load, depth + 1);
            continue;
        }
        let is_ttf = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("ttf"));
        if !is_ttf {
            continue;
        }
        let Ok(raw) = std::fs::read(&path) else {
            continue;
        };
        let Ok(face) = Face::parse(&raw, 0) else {
            continue;
        };
        let family_name = read_name_string(&face, name_id::TYPOGRAPHIC_FAMILY)
            .or_else(|| read_name_string(&face, name_id::FAMILY))
            .unwrap_or_else(|| {
                path.file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            });
        let postscript_name = read_name_string(&face, name_id::POST_SCRIPT_NAME)
            .unwrap_or_else(|| family_name.replace(' ', ""));
        let bold = face.is_bold()
            || postscript_name.to_ascii_lowercase().contains("bold");
        let italic = face.is_italic()
            || face.is_oblique()
            || postscript_name.to_ascii_lowercase().contains("italic")
            || postscript_name.to_ascii_lowercase().contains("oblique");

        if entries.iter().any(|e| {
            e.family_name == family_name && e.bold == bold && e.italic == italic
        }) {
            continue;
        }

        entries.push(IndexedFontEntry {
            family_name,
            postscript_name,
            bold,
            italic,
            path: Some(path),
            bytes: if eager_load {
                Some(Arc::new(raw))
            } else {
                None
            },
        });
    }
}

fn read_name_string(face: &Face<'_>, id: u16) -> Option<String> {
    for name in face.names() {
        if name.name_id == id {
            if let Some(s) = name.to_string() {
                let trimmed = s.trim();
                if !trimmed.is_empty() {
                    return Some(trimmed.to_string());
                }
            }
        }
    }
    None
}
