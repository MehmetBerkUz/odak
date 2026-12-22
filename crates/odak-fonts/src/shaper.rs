use std::str::FromStr;

use odak_tr_locale::normalize_nfc;
use rustybuzz::{Face, Language, UnicodeBuffer};

use crate::error::FontError;

/// Şekillendirilmiş tek bir OpenType glifi ve kaynak UTF-8 karakter dilimi.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShapedGlyph {
    pub glyph_id: u16,
    pub x_advance_units: i32,
    pub x_offset_units: i32,
    pub y_offset_units: i32,
    pub text_slice: String,
}

/// Şekillendirilmiş ve satır içi genişliği hesaplanmış tek metin satırı.
#[derive(Debug, Clone)]
pub struct ShapedLine {
    pub text: String,
    pub glyphs: Vec<ShapedGlyph>,
    pub width_pt: f32,
}

/// Metni HarfBuzz (`rustybuzz`) üzerinde `tr` (TRK `locl`) dil etiketiyle şekillendirir.
pub fn shape_text_tr(
    ttf_bytes: &[u8],
    face_index: u32,
    text: &str,
    font_size_pt: f32,
) -> Result<ShapedLine, FontError> {
    let nfc = normalize_nfc(text);
    let face = Face::from_slice(ttf_bytes, face_index)
        .ok_or_else(|| FontError::ShapeFailed("Yazıtipi HarfBuzz tarafından ayrıştırılamadı.".into()))?;
    let upem = face.units_per_em().max(1) as f32;

    if nfc.is_empty() {
        return Ok(ShapedLine {
            text: String::new(),
            glyphs: Vec::new(),
            width_pt: 0.0,
        });
    }

    let mut buffer = UnicodeBuffer::new();
    buffer.push_str(&nfc);
    if let Ok(lang) = Language::from_str("tr") {
        buffer.set_language(lang);
    }

    let glyph_buffer = rustybuzz::shape(&face, &[], buffer);
    let infos = glyph_buffer.glyph_infos();
    let positions = glyph_buffer.glyph_positions();

    // Her küme başlangıcından bir sonraki küme başlangıcına kadar olan UTF-8 dilimini belirle
    let mut cluster_starts: Vec<usize> = infos.iter().map(|i| i.cluster as usize).collect();
    cluster_starts.sort_unstable();
    cluster_starts.dedup();

    let mut seen_clusters = std::collections::HashSet::new();
    let mut glyphs = Vec::with_capacity(infos.len());
    let mut total_units = 0i32;

    for (info, pos) in infos.iter().zip(positions.iter()) {
        let cluster_byte = (info.cluster as usize).min(nfc.len());
        let text_slice = if seen_clusters.insert(cluster_byte) {
            let next_byte = cluster_starts
                .iter()
                .copied()
                .find(|&c| c > cluster_byte)
                .unwrap_or(nfc.len())
                .min(nfc.len());
            nfc.get(cluster_byte..next_byte)
                .unwrap_or("")
                .to_string()
        } else {
            String::new()
        };

        total_units += pos.x_advance;
        glyphs.push(ShapedGlyph {
            glyph_id: info.glyph_id as u16,
            x_advance_units: pos.x_advance,
            x_offset_units: pos.x_offset,
            y_offset_units: pos.y_offset,
            text_slice,
        });
    }

    let width_pt = (total_units as f32 / upem) * font_size_pt;
    Ok(ShapedLine {
        text: nfc,
        glyphs,
        width_pt,
    })
}

/// Paragrafı gerçek HarfBuzz genişliklerine göre verilen `max_width_pt` sütun genişliğine sarar.
pub fn wrap_paragraph_tr(
    ttf_bytes: &[u8],
    face_index: u32,
    text: &str,
    font_size_pt: f32,
    max_width_pt: f32,
) -> Result<Vec<ShapedLine>, FontError> {
    let nfc = normalize_nfc(text);
    let max_w = max_width_pt.max(font_size_pt * 1.5);
    let mut lines = Vec::new();

    for raw_line in nfc.split('\n') {
        let trimmed_end = raw_line.trim_end_matches('\r');
        if trimmed_end.is_empty() {
            lines.push(shape_text_tr(ttf_bytes, face_index, "", font_size_pt)?);
            continue;
        }

        let words: Vec<&str> = trimmed_end.split_whitespace().collect();
        if words.is_empty() {
            lines.push(shape_text_tr(ttf_bytes, face_index, "", font_size_pt)?);
            continue;
        }

        let mut current = String::new();
        for word in words {
            let candidate = if current.is_empty() {
                word.to_string()
            } else {
                format!("{current} {word}")
            };
            let shaped_cand = shape_text_tr(ttf_bytes, face_index, &candidate, font_size_pt)?;
            if shaped_cand.width_pt <= max_w {
                current = candidate;
                continue;
            }

            if !current.is_empty() {
                lines.push(shape_text_tr(ttf_bytes, face_index, &current, font_size_pt)?);
                current.clear();
            }

            // Tek sözcük tek başına satırdan genişse karakter sınırlarından güvenle böl
            let single = shape_text_tr(ttf_bytes, face_index, word, font_size_pt)?;
            if single.width_pt <= max_w {
                current = word.to_string();
            } else {
                let mut chunk = String::new();
                for ch in word.chars() {
                    let mut next = chunk.clone();
                    next.push(ch);
                    let shaped_next =
                        shape_text_tr(ttf_bytes, face_index, &next, font_size_pt)?;
                    if shaped_next.width_pt > max_w && !chunk.is_empty() {
                        lines.push(shape_text_tr(ttf_bytes, face_index, &chunk, font_size_pt)?);
                        chunk.clear();
                    }
                    chunk.push(ch);
                }
                current = chunk;
            }
        }

        if !current.is_empty() {
            lines.push(shape_text_tr(ttf_bytes, face_index, &current, font_size_pt)?);
        }
    }

    if lines.is_empty() {
        lines.push(shape_text_tr(ttf_bytes, face_index, "", font_size_pt)?);
    }
    Ok(lines)
}
