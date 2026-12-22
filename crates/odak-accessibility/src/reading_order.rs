use lopdf::Document;
use odak_render::{extract_page_text, extract_reflow_blocks, ReflowBlockKind, TextSpan};
use odak_tr_locale::{normalize_nfc, to_lowercase_tr};

use crate::error::AccessibilityError;
use crate::model::{ReadingOrderSentence, StructRole, StructTagNode};
use crate::struct_tree::read_structure_tree;

const TR_ABBREVS: &[&str] = &[
    "dr", "prof", "doç", "yrd", "av", "t.c", "tc", "no", "vb", "vs", "örn", "md", "sy", "bkz",
    "yy", "alb", "org", "gen", "uzm", "müh", "mim", "st", "mr", "mrs", "ms", "inc", "ltd", "a.ş",
    "şti",
];

const TR_COMMON_WORDS: &[&str] = &[
    "ve", "bir", "ile", "için", "bu", "olan", "olarak", "tarih", "sayfa", "belge", "tutar",
    "toplam", "bölüm", "madde", "göre", "ancak", "kadar", "sonra", "önce", "üzerine", "tarafından",
    "şekil", "tablo", "özet", "sonuç", "türkçe", "türkiye", "istanbul", "ankara",
];

/// Cümlenin Türkçe (`tr-TR`) veya İngilizce (`en-US`) olduğunu çevrimdışı olarak algılar.
pub fn detect_sentence_language(text: &str) -> &'static str {
    let lower = to_lowercase_tr(&normalize_nfc(text));
    if lower
        .chars()
        .any(|c| matches!(c, 'ç' | 'ğ' | 'ı' | 'ö' | 'ş' | 'ü'))
    {
        return "tr-TR";
    }
    let tr_hits = lower
        .split(|c: char| !c.is_alphabetic())
        .filter(|tok| !tok.is_empty() && TR_COMMON_WORDS.contains(tok))
        .count();
    if tr_hits >= 1 {
        "tr-TR"
    } else {
        "en-US"
    }
}

fn is_abbreviation_before_dot(buf: &str) -> bool {
    let trimmed = buf.trim_end();
    if trimmed.is_empty() {
        return false;
    }
    let last_token = trimmed
        .split_whitespace()
        .last()
        .unwrap_or("")
        .trim_start_matches(['(', '[', '"', '“', '\''])
        .trim_end_matches('.');
    if last_token.is_empty() {
        return false;
    }
    let lower = to_lowercase_tr(last_token);
    if TR_ABBREVS.contains(&lower.as_str()) {
        return true;
    }
    // Tek büyük harfli kısaltmalar (ör. "M. B. Uz" veya "A.")
    if last_token.chars().count() == 1
        && last_token.chars().all(|c| c.is_alphabetic() && c.is_uppercase())
    {
        return true;
    }
    // Çok noktalı kısaltmalar (ör. "T.C." -> "T.C")
    if lower.contains('.') && lower.len() <= 6 && !lower.chars().all(|c| c.is_ascii_digit() || c == '.') {
        return true;
    }
    false
}

/// Türkçe kısaltmaları (`Dr.`, `T.C.`, `Prof.`, `örn.`, `vb.`), tarihleri (`18.12.2026`) ve
/// sayıları (`1.250,50`) bölmeden metni temiz cümlelere ayırır.
pub fn split_turkish_sentences(text: &str) -> Vec<String> {
    let normalized = normalize_nfc(text);
    let chars: Vec<char> = normalized.chars().collect();
    let mut sentences = Vec::new();
    let mut cur = String::new();
    let mut i = 0usize;

    while i < chars.len() {
        let ch = chars[i];
        if ch == '\r' {
            i += 1;
            continue;
        }
        if ch == '\n' {
            let trimmed = cur.trim();
            if !trimmed.is_empty() {
                sentences.push(collapse_ws(trimmed));
                cur.clear();
            }
            i += 1;
            continue;
        }

        cur.push(ch);

        if matches!(ch, '.' | '!' | '?') {
            let prev = if i > 0 { Some(chars[i - 1]) } else { None };
            let next = chars.get(i + 1).copied();

            // Ondalık sayı veya tarih içi nokta (ör. 18.12.2026, 1.250,50)
            if ch == '.' {
                let prev_digit = prev.map(|c| c.is_ascii_digit()).unwrap_or(false);
                let next_digit = next.map(|c| c.is_ascii_digit()).unwrap_or(false);
                if prev_digit && next_digit {
                    i += 1;
                    continue;
                }
                // "T.C." gibi arada boşluk olmayan çok noktalı kısaltmalar
                if next.map(|c| c.is_alphabetic() || c == '.').unwrap_or(false) {
                    i += 1;
                    continue;
                }
                // Sonraki boşluktan önce kapanış tırnağı varsa onu da dahil et
                if is_abbreviation_before_dot(&cur) {
                    i += 1;
                    continue;
                }
            }

            // Ardışık ünlem/soru işaretlerini ("?!") veya kapanış tırnak/parantezlerini topla
            let mut j = i + 1;
            while j < chars.len()
                && matches!(chars[j], '.' | '!' | '?' | '"' | '”' | '\'' | ')' | ']')
            {
                cur.push(chars[j]);
                j += 1;
            }
            let at_end = j >= chars.len();
            let followed_by_ws = chars.get(j).map(|c| c.is_whitespace()).unwrap_or(false);

            if at_end || followed_by_ws {
                let trimmed = cur.trim();
                if !trimmed.is_empty() {
                    sentences.push(collapse_ws(trimmed));
                    cur.clear();
                }
                i = j;
                continue;
            }
        }
        i += 1;
    }

    let tail = cur.trim();
    if !tail.is_empty() {
        sentences.push(collapse_ws(tail));
    }
    sentences
}

fn collapse_ws(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn union_bbox(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [
        a[0].min(b[0]),
        a[1].min(b[1]),
        a[2].max(b[2]),
        a[3].max(b[3]),
    ]
}

fn merge_line_rects(spans: &[&TextSpan]) -> Vec<[f32; 4]> {
    if spans.is_empty() {
        return Vec::new();
    }
    let mut sorted: Vec<&TextSpan> = spans.to_vec();
    sorted.sort_by(|a, b| {
        b.bbox[1]
            .total_cmp(&a.bbox[1])
            .then_with(|| a.bbox[0].total_cmp(&b.bbox[0]))
    });

    let mut merged: Vec<[f32; 4]> = Vec::new();
    for sp in sorted {
        let mid_y = (sp.bbox[1] + sp.bbox[3]) * 0.5;
        if let Some(last) = merged.last_mut() {
            let last_mid = (last[1] + last[3]) * 0.5;
            if (mid_y - last_mid).abs() <= 6.0 {
                *last = union_bbox(*last, sp.bbox);
                continue;
            }
        }
        merged.push(sp.bbox);
    }
    merged
}

fn find_sentence_rects(sentence: &str, spans: &[TextSpan]) -> Vec<[f32; 4]> {
    let words: Vec<String> = to_lowercase_tr(sentence)
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.len() >= 2)
        .map(|w| w.to_string())
        .collect();
    if words.is_empty() || spans.is_empty() {
        return Vec::new();
    }

    let mut matched: Vec<&TextSpan> = Vec::new();
    for sp in spans {
        let sp_lower = to_lowercase_tr(&sp.text);
        if words.iter().any(|w| sp_lower.contains(w.as_str())) {
            matched.push(sp);
        }
    }
    merge_line_rects(&matched)
}

fn collect_figure_alts(nodes: &[StructTagNode], page_number: u32, out: &mut Vec<(String, Option<[f32; 4]>)>) {
    for n in nodes {
        if n.role == StructRole::Figure && n.page_number == Some(page_number) {
            if let Some(alt) = &n.alt_text {
                let t = alt.trim();
                if !t.is_empty() {
                    out.push((format!("Görsel açıklaması: {t}"), n.bbox));
                }
            }
        }
        collect_figure_alts(&n.children, page_number, out);
    }
}

/// Tek sayfanın okuma sırasındaki cümlelerini ve senkronize görsel vurgulama kutularını çıkarır.
pub fn extract_page_reading_sentences(
    doc: &Document,
    page_number: u32,
) -> Result<Vec<ReadingOrderSentence>, AccessibilityError> {
    let pages = doc.get_pages();
    if !pages.contains_key(&page_number) {
        return Err(AccessibilityError::InvalidInput(format!(
            "Sayfa bulunamadı: {page_number}"
        )));
    }

    let page_text = extract_page_text(doc, page_number)?;
    let blocks = extract_reflow_blocks(doc, Some((page_number, page_number)));
    let mut results = Vec::new();

    if blocks.is_empty() {
        for sent in split_turkish_sentences(&page_text.full_text) {
            let lang = detect_sentence_language(&sent).to_string();
            let rects = find_sentence_rects(&sent, &page_text.spans);
            results.push(ReadingOrderSentence {
                index: results.len(),
                page_number,
                text: sent,
                detected_lang: lang,
                role: StructRole::P,
                rects,
            });
        }
    } else {
        for blk in blocks {
            if blk.kind == ReflowBlockKind::ImagePlaceholder {
                continue;
            }
            let role = match blk.kind {
                ReflowBlockKind::Heading1 => StructRole::H1,
                ReflowBlockKind::Heading2 => StructRole::H2,
                ReflowBlockKind::ListItem => StructRole::LI,
                ReflowBlockKind::Paragraph => StructRole::P,
                ReflowBlockKind::ImagePlaceholder => StructRole::Figure,
            };
            for sent in split_turkish_sentences(&blk.text) {
                let lang = detect_sentence_language(&sent).to_string();
                let rects = find_sentence_rects(&sent, &page_text.spans);
                results.push(ReadingOrderSentence {
                    index: results.len(),
                    page_number,
                    text: sent,
                    detected_lang: lang,
                    role,
                    rects,
                });
            }
        }
    }

    // /StructTreeRoot içindeki /Figure alternatif metinlerini okuma sırasına ekle
    let tree = read_structure_tree(doc);
    let mut fig_alts = Vec::new();
    collect_figure_alts(&tree, page_number, &mut fig_alts);
    for (alt_line, bbox) in fig_alts {
        results.push(ReadingOrderSentence {
            index: results.len(),
            page_number,
            detected_lang: detect_sentence_language(&alt_line).to_string(),
            text: alt_line,
            role: StructRole::Figure,
            rects: bbox.into_iter().collect(),
        });
    }

    Ok(results)
}

/// Tek sayfa (`Some(p)`) veya tüm belge (`None`) için sıralı TTS cümle listesini üretir.
pub fn extract_document_reading_sentences(
    doc: &Document,
    page_filter: Option<u32>,
) -> Result<Vec<ReadingOrderSentence>, AccessibilityError> {
    if let Some(p) = page_filter {
        return extract_page_reading_sentences(doc, p);
    }
    let pages: Vec<u32> = doc.get_pages().keys().copied().collect();
    let mut all = Vec::new();
    for p in pages {
        let mut page_sents = extract_page_reading_sentences(doc, p)?;
        for s in &mut page_sents {
            s.index = all.len();
            all.push(s.clone());
        }
    }
    Ok(all)
}
