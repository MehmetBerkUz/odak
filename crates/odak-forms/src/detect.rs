use std::collections::{BTreeSet, HashSet};

use lopdf::{Document, Object, ObjectId};
use odak_core::PdfSession;
use odak_fonts::FontRegistry;
use odak_render::{extract_page_text, TextSpan};
use odak_stream_editor::parse_page_editable_model;
use odak_tr_locale::{normalize_nfc, to_lowercase_tr};

use crate::acroform::{create_form_field_in_tx, list_form_fields, write_field_record_to_tx};
use crate::error::FormError;
use crate::model::{
    normalize_rect_f32, CreateFormFieldRequest, DetectedFieldCandidate, FieldFormatKind,
    FormFieldKind, FormFieldRecord, FormTextAlign,
};

fn is_forbidden_signature_context(label: &str) -> bool {
    let lower = to_lowercase_tr(label);
    lower.contains("imza") || lower.contains("signature") || lower.contains("imzala")
}

/// Türkçe etiket metninden temiz ve anlamlı form alan adı üretir.
pub fn slugify_turkish_field_name(raw: &str, fallback_idx: usize) -> String {
    let lower = to_lowercase_tr(&normalize_nfc(raw));
    let mut slug = String::new();
    let mut last_us = false;
    for ch in lower.chars() {
        let mapped = match ch {
            'ç' => Some('c'),
            'ğ' => Some('g'),
            'ı' => Some('i'),
            'ö' => Some('o'),
            'ş' => Some('s'),
            'ü' => Some('u'),
            c if c.is_ascii_alphanumeric() => Some(c),
            _ => None,
        };
        if let Some(c) = mapped {
            slug.push(c);
            last_us = false;
        } else if !last_us && !slug.is_empty() {
            slug.push('_');
            last_us = true;
        }
    }
    let trimmed = slug.trim_matches('_').to_string();
    if trimmed.is_empty() {
        format!("alan_{fallback_idx}")
    } else {
        trimmed
    }
}

fn infer_format_from_label(label: &str) -> FieldFormatKind {
    let lower = to_lowercase_tr(label);
    if lower.contains("kimlik") || lower.contains("tckn") || lower.contains("t.c.") {
        FieldFormatKind::TurkishTcKimlik
    } else if lower.contains("e-posta") || lower.contains("eposta") || lower.contains("email") {
        FieldFormatKind::Email
    } else if lower.contains("tarih") || lower.contains("doğum") || lower.contains("date") {
        FieldFormatKind::DateTr
    } else if lower.contains("tutar")
        || lower.contains("toplam")
        || lower.contains("fiyat")
        || lower.contains("ücret")
        || lower.contains("miktar")
        || lower.contains("kdv")
    {
        FieldFormatKind::NumberTr
    } else {
        FieldFormatKind::None
    }
}

fn rect_area(r: [f32; 4]) -> f32 {
    (r[2] - r[0]).max(0.0) * (r[3] - r[1]).max(0.0)
}

fn rects_overlap_ratio(a: [f32; 4], b: [f32; 4]) -> f32 {
    let ix1 = a[0].max(b[0]);
    let iy1 = a[1].max(b[1]);
    let ix2 = a[2].min(b[2]);
    let iy2 = a[3].min(b[3]);
    if ix2 <= ix1 || iy2 <= iy1 {
        return 0.0;
    }
    let inter = (ix2 - ix1) * (iy2 - iy1);
    let min_area = rect_area(a).min(rect_area(b)).max(1.0);
    inter / min_area
}

fn find_nearest_left_label(
    words: &[(String, [f32; 4])],
    target: [f32; 4],
) -> String {
    let mid_y = (target[1] + target[3]) * 0.5;
    let mut nearby: Vec<(f32, &str)> = Vec::new();
    for (txt, wb) in words {
        let wy = (wb[1] + wb[3]) * 0.5;
        if (wy - mid_y).abs() <= 14.0 && wb[2] <= target[0] + 8.0 && target[0] - wb[2] <= 180.0 {
            nearby.push((wb[0], txt.as_str()));
        }
    }
    if nearby.is_empty() {
        // Kutunun hemen üstündeki etiketi kontrol et
        for (txt, wb) in words {
            if wb[1] >= target[3] - 2.0
                && wb[1] - target[3] <= 18.0
                && wb[0] <= target[2]
                && wb[2] >= target[0] - 20.0
            {
                nearby.push((wb[0], txt.as_str()));
            }
        }
    }
    nearby.sort_by(|a, b| a.0.total_cmp(&b.0));
    nearby
        .into_iter()
        .map(|(_, s)| s)
        .collect::<Vec<_>>()
        .join(" ")
        .trim_end_matches(':')
        .trim()
        .to_string()
}

fn box_obj_to_dims(doc: &Document, obj: &Object) -> Option<(f32, f32)> {
    let arr = match obj {
        Object::Reference(id) => doc.get_object(*id).and_then(|o| o.as_array()).ok(),
        Object::Array(a) => Some(a),
        _ => None,
    }?;
    if arr.len() < 4 {
        return None;
    }
    let f = |o: &Object| -> f32 {
        match o {
            Object::Real(v) => *v as f32,
            Object::Integer(v) => *v as f32,
            _ => 0.0,
        }
    };
    let w = (f(&arr[2]) - f(&arr[0])).abs().max(200.0);
    let h = (f(&arr[3]) - f(&arr[1])).abs().max(200.0);
    Some((w, h))
}

fn page_dimensions_pt(doc: &Document, page_id: ObjectId) -> (f32, f32) {
    let mut cur = Some(page_id);
    for _ in 0..16 {
        let Some(id) = cur else {
            break;
        };
        let Ok(d) = doc.get_dictionary(id) else {
            break;
        };
        if let Ok(cb) = d.get(b"CropBox") {
            if let Some(dims) = box_obj_to_dims(doc, cb) {
                return dims;
            }
        }
        if let Ok(mb) = d.get(b"MediaBox") {
            if let Some(dims) = box_obj_to_dims(doc, mb) {
                return dims;
            }
        }
        cur = d.get(b"Parent").and_then(|o| o.as_reference()).ok();
    }
    (595.28, 841.89)
}

fn group_spans_into_lines(spans: &[TextSpan]) -> Vec<(String, [f32; 4])> {
    let mut sorted: Vec<&TextSpan> = spans
        .iter()
        .filter(|s| !s.text.trim().is_empty())
        .collect();
    sorted.sort_by(|a, b| b.bbox[1].total_cmp(&a.bbox[1]).then_with(|| a.bbox[0].total_cmp(&b.bbox[0])));

    let mut groups: Vec<Vec<&TextSpan>> = Vec::new();
    for sp in sorted {
        let mid_y = (sp.bbox[1] + sp.bbox[3]) * 0.5;
        if let Some(last) = groups.last_mut() {
            let ref_y = (last[0].bbox[1] + last[0].bbox[3]) * 0.5;
            if (mid_y - ref_y).abs() <= 5.0 {
                last.push(sp);
                continue;
            }
        }
        groups.push(vec![sp]);
    }

    let mut rows = Vec::with_capacity(groups.len());
    for mut g in groups {
        g.sort_by(|a, b| a.bbox[0].total_cmp(&b.bbox[0]));
        let mut text = String::new();
        let mut bbox = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        for (i, sp) in g.iter().enumerate() {
            if i > 0 {
                text.push(' ');
            }
            text.push_str(sp.text.trim());
            bbox[0] = bbox[0].min(sp.bbox[0]);
            bbox[1] = bbox[1].min(sp.bbox[1]);
            bbox[2] = bbox[2].max(sp.bbox[2]);
            bbox[3] = bbox[3].max(sp.bbox[3]);
        }
        rows.push((text, bbox));
    }
    rows
}

/// Statik PDF sayfasındaki dikdörtgen kutular, onay kutucukları, alt çizgiler (`____`),
/// ve iki noktalı etiketlerden (`Adı:`, `Tarih:` vb.) otomatik form alanı adayları algılar.
/// İmza etiketli bölgeleri kapsam gereği kesinlikle dışlar.
pub fn detect_form_fields_on_page(
    doc: &Document,
    page_number: u32,
) -> Result<Vec<DetectedFieldCandidate>, FormError> {
    let pages = doc.get_pages();
    let page_id = *pages.get(&page_number).ok_or_else(|| {
        FormError::InvalidInput(format!("Sayfa bulunamadı: {page_number}"))
    })?;

    let (page_w, page_h) = page_dimensions_pt(doc, page_id);
    let existing_widgets: Vec<[f32; 4]> = list_form_fields(doc)
        .into_iter()
        .filter(|f| f.page_number == page_number)
        .map(|f| f.rect)
        .collect();

    let model = parse_page_editable_model(doc, page_number)
        .map_err(|e| FormError::Message(e.to_string()))?;

    let extracted = extract_page_text(doc, page_number)
        .map_err(|e| FormError::Message(e.to_string()))?;

    let mut words: Vec<(String, [f32; 4])> = Vec::with_capacity(extracted.spans.len());
    for sp in &extracted.spans {
        if !sp.text.trim().is_empty() {
            words.push((sp.text.clone(), sp.bbox));
        }
    }
    let line_rows = group_spans_into_lines(&extracted.spans);

    let mut candidates: Vec<DetectedFieldCandidate> = Vec::new();

    // 1. Vektör yollarından kutu, onay kutusu ve yatay çizgi tespiti
    for path in &model.paths {
        let r = normalize_rect_f32(path.bbox);
        let w = r[2] - r[0];
        let h = r[3] - r[1];

        let label = find_nearest_left_label(&words, r);
        if is_forbidden_signature_context(&label) {
            continue;
        }

        if (8.0..=26.0).contains(&w) && (8.0..=26.0).contains(&h) {
            let aspect = (w / h).max(h / w);
            if aspect <= 1.45 {
                let idx = candidates.len() + 1;
                let sugg_label = if label.is_empty() {
                    format!("Seçenek {idx}")
                } else {
                    label.clone()
                };
                candidates.push(DetectedFieldCandidate {
                    page_number,
                    kind: FormFieldKind::Checkbox,
                    suggested_name: slugify_turkish_field_name(&sugg_label, idx),
                    suggested_label: sugg_label,
                    rect: r,
                    suggested_format: FieldFormatKind::None,
                    confidence: 0.92,
                });
            }
        } else if w >= 45.0 && (12.0..=140.0).contains(&h) {
            // İçeride metin bloğu yoksa boş giriş kutusu
            let has_text_inside = line_rows
                .iter()
                .any(|(t, tb)| !t.trim().is_empty() && rects_overlap_ratio(r, *tb) > 0.35);
            if !has_text_inside {
                let idx = candidates.len() + 1;
                let sugg_label = if label.is_empty() {
                    format!("Metin Alanı {idx}")
                } else {
                    label.clone()
                };
                candidates.push(DetectedFieldCandidate {
                    page_number,
                    kind: FormFieldKind::Text,
                    suggested_name: slugify_turkish_field_name(&sugg_label, idx),
                    suggested_label: sugg_label.clone(),
                    rect: r,
                    suggested_format: infer_format_from_label(&sugg_label),
                    confidence: 0.90,
                });
            }
        } else if w >= 45.0 && h <= 3.5 {
            // Yatay imza değil bilgi çizgisi
            let field_rect = [r[0], r[1] + 1.5, r[2], (r[1] + 20.0).min(page_h - 10.0)];
            let near_label = find_nearest_left_label(&words, field_rect);
            if is_forbidden_signature_context(&near_label) {
                continue;
            }
            let idx = candidates.len() + 1;
            let sugg_label = if near_label.is_empty() {
                format!("Alan {idx}")
            } else {
                near_label.clone()
            };
            candidates.push(DetectedFieldCandidate {
                page_number,
                kind: FormFieldKind::Text,
                suggested_name: slugify_turkish_field_name(&sugg_label, idx),
                suggested_label: sugg_label.clone(),
                rect: field_rect,
                suggested_format: infer_format_from_label(&sugg_label),
                confidence: 0.80,
            });
        }
    }

    // 2. Alt çizgi karakter dizileri (`____`) ve iki nokta etiket (`Adı Soyadı:`) tespiti
    for (line_text, lbox) in &line_rows {
        let trimmed = line_text.trim();
        if trimmed.is_empty() {
            continue;
        }
        if is_forbidden_signature_context(trimmed) {
            continue;
        }

        if let Some(us_idx) = trimmed.find("___") {
            let prefix = trimmed[..us_idx].trim_end_matches(':').trim();
            if is_forbidden_signature_context(prefix) {
                continue;
            }
            let total_chars = trimmed.chars().count().max(1) as f32;
            let frac = (trimmed[..us_idx].chars().count() as f32) / total_chars;
            let lw = (lbox[2] - lbox[0]).max(40.0);
            let x1 = lbox[0] + lw * frac;
            let x2 = lbox[2].max(x1 + 60.0).min(page_w - 24.0);
            let field_rect = [x1, lbox[1] - 2.0, x2, lbox[3] + 3.0];
            let idx = candidates.len() + 1;
            let label = if prefix.is_empty() {
                format!("Alan {idx}")
            } else {
                prefix.to_string()
            };
            candidates.push(DetectedFieldCandidate {
                page_number,
                kind: FormFieldKind::Text,
                suggested_name: slugify_turkish_field_name(&label, idx),
                suggested_label: label.clone(),
                rect: field_rect,
                suggested_format: infer_format_from_label(&label),
                confidence: 0.86,
            });
        } else if trimmed.ends_with(':') {
            let right_space = page_w - 36.0 - (lbox[2] + 6.0);
            if right_space >= 70.0 {
                let candidate_rect = [lbox[2] + 6.0, lbox[1] - 2.0, (lbox[2] + 180.0).min(page_w - 36.0), lbox[3] + 4.0];
                let occupied = line_rows
                    .iter()
                    .any(|(_, ob)| ob != lbox && rects_overlap_ratio(candidate_rect, *ob) > 0.15);
                if !occupied {
                    let clean_lbl = trimmed.trim_end_matches(':').trim().to_string();
                    let idx = candidates.len() + 1;
                    candidates.push(DetectedFieldCandidate {
                        page_number,
                        kind: FormFieldKind::Text,
                        suggested_name: slugify_turkish_field_name(&clean_lbl, idx),
                        suggested_label: clean_lbl.clone(),
                        rect: candidate_rect,
                        suggested_format: infer_format_from_label(&clean_lbl),
                        confidence: 0.74,
                    });
                }
            }
        }
    }

    // Tekrarları ve mevcut widget'larla çakışan adayları ele
    let mut final_list: Vec<DetectedFieldCandidate> = Vec::new();
    let mut used_names: HashSet<String> = list_form_fields(doc)
        .into_iter()
        .map(|f| to_lowercase_tr(&f.name))
        .collect();

    for mut cand in candidates {
        if existing_widgets
            .iter()
            .any(|ew| rects_overlap_ratio(*ew, cand.rect) > 0.35)
        {
            continue;
        }
        if final_list
            .iter()
            .any(|fc| rects_overlap_ratio(fc.rect, cand.rect) > 0.35)
        {
            continue;
        }
        let base_name = cand.suggested_name.clone();
        let mut unique = base_name.clone();
        let mut suffix = 2usize;
        while used_names.contains(&to_lowercase_tr(&unique)) {
            unique = format!("{base_name}_{suffix}");
            suffix += 1;
        }
        used_names.insert(to_lowercase_tr(&unique));
        cand.suggested_name = unique;
        final_list.push(cand);
    }

    Ok(final_list)
}

/// Seçilen aday alan listesini tek bir geri alınabilir işlemle gerçek AcroForm alanlarına dönüştürür.
pub fn apply_detected_form_fields(
    session: &mut PdfSession,
    font_registry: &FontRegistry,
    candidates: &[DetectedFieldCandidate],
) -> Result<Vec<FormFieldRecord>, FormError> {
    if candidates.is_empty() {
        return Ok(list_form_fields(&session.doc));
    }

    let pages = session.doc.get_pages();
    session.apply_mutation_with("Algılanan Form Alanlarını Ekle", |tx| {
        for cand in candidates {
            if is_forbidden_signature_context(&cand.suggested_label)
                || is_forbidden_signature_context(&cand.suggested_name)
            {
                continue;
            }
            let Some(&page_id) = pages.get(&cand.page_number) else {
                continue;
            };
            let h = (cand.rect[3] - cand.rect[1]).abs();
            let req = CreateFormFieldRequest {
                page_number: cand.page_number,
                kind: cand.kind,
                name: cand.suggested_name.clone(),
                tooltip: cand.suggested_label.clone(),
                rect: cand.rect,
                default_value: String::new(),
                export_value: "Yes".to_string(),
                options: Vec::new(),
                required: false,
                read_only: false,
                multiline: cand.kind == FormFieldKind::Text && h >= 36.0,
                align: FormTextAlign::Left,
                font_family: "Liberation Sans".to_string(),
                font_size: if cand.kind == FormFieldKind::Checkbox {
                    10.0
                } else {
                    11.0
                },
            };
            let mut rec = create_form_field_in_tx(tx, font_registry, page_id, &req)?;
            if cand.suggested_format != FieldFormatKind::None {
                rec.validation.format = cand.suggested_format;
                write_field_record_to_tx(tx, font_registry, &rec)?;
            }
        }
        Ok(list_form_fields(tx.doc()))
    })
}

/// Sayfa aralığındaki tüm sayfaları tarayıp algılanan alanları tek adımda ekler.
pub fn detect_and_create_form_fields(
    session: &mut PdfSession,
    font_registry: &FontRegistry,
    page_range: Option<&str>,
) -> Result<Vec<FormFieldRecord>, FormError> {
    let total = session.doc.get_pages().len() as u32;
    let target_pages = parse_page_list(page_range, total)?;
    let mut all_candidates = Vec::new();
    for p in target_pages {
        all_candidates.extend(detect_form_fields_on_page(&session.doc, p)?);
    }
    apply_detected_form_fields(session, font_registry, &all_candidates)
}

fn parse_page_list(spec: Option<&str>, total_pages: u32) -> Result<Vec<u32>, FormError> {
    if total_pages == 0 {
        return Ok(Vec::new());
    }
    let Some(raw) = spec.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok((1..=total_pages).collect());
    };
    let mut set = BTreeSet::new();
    for part in raw.split(',') {
        let piece = part.trim();
        if piece.is_empty() {
            continue;
        }
        if let Some((a, b)) = piece.split_once('-') {
            let s: u32 = a
                .trim()
                .parse()
                .map_err(|_| FormError::InvalidInput(format!("Geçersiz aralık: {piece}")))?;
            let e: u32 = b
                .trim()
                .parse()
                .map_err(|_| FormError::InvalidInput(format!("Geçersiz aralık: {piece}")))?;
            if s == 0 || e == 0 || s > e || e > total_pages {
                return Err(FormError::InvalidInput(format!(
                    "Sayfa aralığı sınır dışında (1..={total_pages}): {piece}"
                )));
            }
            for p in s..=e {
                set.insert(p);
            }
        } else {
            let p: u32 = piece
                .parse()
                .map_err(|_| FormError::InvalidInput(format!("Geçersiz sayfa: {piece}")))?;
            if p == 0 || p > total_pages {
                return Err(FormError::InvalidInput(format!(
                    "Sayfa numarası sınır dışında (1..={total_pages}): {p}"
                )));
            }
            set.insert(p);
        }
    }
    Ok(set.into_iter().collect())
}
