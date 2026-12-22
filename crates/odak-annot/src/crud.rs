use std::collections::{HashMap, HashSet};

use chrono::Local;
use lopdf::{Dictionary, Document, Object, ObjectId};
use odak_core::{encode_pdf_date, object_to_text, pdf_text_object, DocumentTransaction, PdfSession};
use odak_fonts::FontRegistry;
use odak_tr_locale::normalize_nfc;
use uuid::Uuid;

use crate::appearance::{
    bbox_of_points, bbox_of_quads, build_attachment_icon_appearance, build_callout_appearance,
    build_ink_appearance, build_markup_appearance, build_measurement_appearance,
    build_shape_appearance, build_sticky_note_appearance, compute_quads_for_rect, normalize_rect,
};
use crate::error::AnnotError;
use crate::model::{
    AnnotationKind, AnnotationRecord, CalloutRequest, InkRequest, LineEndingStyle, MeasureUnit,
    ReviewState, ShapeRequest, StickyNoteIcon, StickyNoteRequest, TextMarkupRequest,
    UpdateAnnotationRequest,
};

pub(crate) fn deref_obj<'a>(doc: &'a Document, mut obj: &'a Object) -> &'a Object {
    let mut guard = 0usize;
    while let Object::Reference(id) = obj {
        if guard > 32 {
            break;
        }
        guard += 1;
        if let Ok(next) = doc.get_object(*id) {
            obj = next;
        } else {
            break;
        }
    }
    obj
}

pub(crate) fn deref_dict<'a>(doc: &'a Document, obj: &'a Object) -> Option<&'a Dictionary> {
    match deref_obj(doc, obj) {
        Object::Dictionary(d) => Some(d),
        _ => None,
    }
}

pub(crate) fn obj_as_f32(obj: &Object) -> Option<f32> {
    match obj {
        Object::Real(r) => Some(*r as f32),
        Object::Integer(i) => Some(*i as f32),
        _ => None,
    }
}

pub(crate) fn rgb_array(rgb: [f32; 3]) -> Object {
    Object::Array(vec![
        Object::Real(rgb[0].clamp(0.0, 1.0) as f64),
        Object::Real(rgb[1].clamp(0.0, 1.0) as f64),
        Object::Real(rgb[2].clamp(0.0, 1.0) as f64),
    ])
}

pub(crate) fn rect_array(rect: [f32; 4]) -> Object {
    Object::Array(rect.iter().map(|&v| Object::Real(v as f64)).collect())
}

pub(crate) fn parse_rect(doc: &Document, obj: Option<&Object>) -> Option<[f32; 4]> {
    let obj = obj?;
    let arr = match deref_obj(doc, obj) {
        Object::Array(a) if a.len() >= 4 => a,
        _ => return None,
    };
    Some(normalize_rect([
        obj_as_f32(deref_obj(doc, &arr[0]))?,
        obj_as_f32(deref_obj(doc, &arr[1]))?,
        obj_as_f32(deref_obj(doc, &arr[2]))?,
        obj_as_f32(deref_obj(doc, &arr[3]))?,
    ]))
}

pub(crate) fn parse_color_rgb(doc: &Document, obj: Option<&Object>) -> Option<[f32; 3]> {
    let obj = obj?;
    let arr = match deref_obj(doc, obj) {
        Object::Array(a) => a,
        _ => return None,
    };
    if arr.len() >= 3 {
        Some([
            obj_as_f32(deref_obj(doc, &arr[0]))?.clamp(0.0, 1.0),
            obj_as_f32(deref_obj(doc, &arr[1]))?.clamp(0.0, 1.0),
            obj_as_f32(deref_obj(doc, &arr[2]))?.clamp(0.0, 1.0),
        ])
    } else if arr.len() == 1 {
        let g = obj_as_f32(deref_obj(doc, &arr[0]))?.clamp(0.0, 1.0);
        Some([g, g, g])
    } else {
        None
    }
}

pub(crate) fn parse_quad_points(doc: &Document, obj: Option<&Object>) -> Vec<[f32; 8]> {
    let Some(obj) = obj else {
        return Vec::new();
    };
    let arr = match deref_obj(doc, obj) {
        Object::Array(a) => a,
        _ => return Vec::new(),
    };
    let mut nums = Vec::with_capacity(arr.len());
    for item in arr {
        if let Some(v) = obj_as_f32(deref_obj(doc, item)) {
            nums.push(v);
        }
    }
    nums.as_chunks::<8>().0.iter()
        .map(|c| [c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7]])
        .collect()
}

pub(crate) fn parse_points_array(doc: &Document, obj: Option<&Object>) -> Vec<[f32; 2]> {
    let Some(obj) = obj else {
        return Vec::new();
    };
    let arr = match deref_obj(doc, obj) {
        Object::Array(a) => a,
        _ => return Vec::new(),
    };
    let mut nums = Vec::with_capacity(arr.len());
    for item in arr {
        if let Some(v) = obj_as_f32(deref_obj(doc, item)) {
            nums.push(v);
        }
    }
    nums.as_chunks::<2>().0.iter().map(|c| [c[0], c[1]]).collect()
}

pub(crate) fn parse_ink_list(doc: &Document, obj: Option<&Object>) -> Vec<Vec<[f32; 2]>> {
    let Some(obj) = obj else {
        return Vec::new();
    };
    let outer = match deref_obj(doc, obj) {
        Object::Array(a) => a,
        _ => return Vec::new(),
    };
    let mut strokes = Vec::with_capacity(outer.len());
    for stroke_obj in outer {
        let pts = parse_points_array(doc, Some(stroke_obj));
        if !pts.is_empty() {
            strokes.push(pts);
        }
    }
    strokes
}

pub(crate) fn page_annot_ids(doc: &Document, page_id: ObjectId) -> Vec<ObjectId> {
    let Ok(page_dict) = doc.get_dictionary(page_id) else {
        return Vec::new();
    };
    let Ok(annots_obj) = page_dict.get(b"Annots") else {
        return Vec::new();
    };
    match deref_obj(doc, annots_obj) {
        Object::Array(a) => a
            .iter()
            .filter_map(|o| o.as_reference().ok())
            .collect(),
        _ => Vec::new(),
    }
}

pub(crate) fn append_page_annot(
    tx: &mut DocumentTransaction<'_>,
    page_id: ObjectId,
    annot_id: ObjectId,
) -> Result<(), AnnotError> {
    let page_dict = tx
        .doc()
        .get_dictionary(page_id)
        .map_err(odak_core::CoreError::from)?;
    let existing_annots_obj = page_dict.get(b"Annots").ok().cloned();

    match existing_annots_obj {
        Some(Object::Reference(arr_id)) => {
            if let Ok(Object::Array(arr)) = tx.get_object_mut(arr_id) {
                arr.push(Object::Reference(annot_id));
            }
        }
        Some(Object::Array(mut arr)) => {
            arr.push(Object::Reference(annot_id));
            if let Ok(Object::Dictionary(d)) = tx.get_object_mut(page_id) {
                d.set("Annots", Object::Array(arr));
            }
        }
        _ => {
            if let Ok(Object::Dictionary(d)) = tx.get_object_mut(page_id) {
                d.set("Annots", Object::Array(vec![Object::Reference(annot_id)]));
            }
        }
    }
    Ok(())
}

pub(crate) fn remove_page_annot_refs(
    tx: &mut DocumentTransaction<'_>,
    page_id: ObjectId,
    remove_ids: &HashSet<ObjectId>,
) -> Result<(), AnnotError> {
    let page_dict = tx
        .doc()
        .get_dictionary(page_id)
        .map_err(odak_core::CoreError::from)?;
    let existing_annots_obj = page_dict.get(b"Annots").ok().cloned();

    match existing_annots_obj {
        Some(Object::Reference(arr_id)) => {
            if let Ok(Object::Array(arr)) = tx.get_object_mut(arr_id) {
                arr.retain(|o| {
                    o.as_reference()
                        .map(|id| !remove_ids.contains(&id))
                        .unwrap_or(true)
                });
            }
        }
        Some(Object::Array(mut arr)) => {
            arr.retain(|o| {
                o.as_reference()
                    .map(|id| !remove_ids.contains(&id))
                    .unwrap_or(true)
            });
            if let Ok(Object::Dictionary(d)) = tx.get_object_mut(page_id) {
                if arr.is_empty() {
                    d.remove(b"Annots");
                } else {
                    d.set("Annots", Object::Array(arr));
                }
            }
        }
        _ => {}
    }
    for id in remove_ids {
        tx.remove_object(*id);
    }
    Ok(())
}

pub(crate) fn set_ap_normal(dict: &mut Dictionary, ap_id: ObjectId) {
    let mut ap = Dictionary::new();
    ap.set("N", Object::Reference(ap_id));
    dict.set("AP", Object::Dictionary(ap));
}

pub(crate) fn set_border_style(dict: &mut Dictionary, border_width: f32) {
    let mut bs = Dictionary::new();
    bs.set("Type", Object::Name(b"Border".to_vec()));
    bs.set("W", Object::Real(border_width.max(0.0) as f64));
    bs.set("S", Object::Name(b"S".to_vec()));
    dict.set("BS", Object::Dictionary(bs));
}

pub(crate) fn new_nm_uuid() -> String {
    format!("odak-{}", Uuid::new_v4())
}

pub(crate) fn annot_record_from_dict(
    doc: &Document,
    page_number: u32,
    annot_id: ObjectId,
    dict: &Dictionary,
) -> Option<AnnotationRecord> {
    let subtype = dict.get(b"Subtype").ok().and_then(|o| o.as_name().ok())?;

    // Kapsam gereği form alanları (`Widget`), köprüler (`Link`), multimedya ve eşlikçi Caret ayrılır.
    if matches!(subtype, b"Link" | b"Widget" | b"RichMedia" | b"3D") {
        return None;
    }
    if dict
        .get(b"OdakCompanion")
        .ok()
        .and_then(|o| o.as_i64().ok())
        == Some(1)
    {
        return None;
    }

    let intent = dict
        .get(b"IT")
        .ok()
        .and_then(|o| deref_obj(doc, o).as_name().ok())
        .map(|n| String::from_utf8_lossy(n).into_owned());
    let odak_kind = dict
        .get(b"OdakKind")
        .ok()
        .and_then(|o| object_to_text(deref_obj(doc, o)));

    let kind = match subtype {
        b"Highlight" => AnnotationKind::Highlight,
        b"Underline" => AnnotationKind::Underline,
        b"StrikeOut" => {
            if odak_kind.as_deref() == Some("ReplaceText") {
                AnnotationKind::ReplaceText
            } else {
                AnnotationKind::StrikeOut
            }
        }
        b"Caret" => AnnotationKind::Caret,
        b"Text" => AnnotationKind::StickyNote,
        b"FreeText" => {
            if intent.as_deref() == Some("FreeTextCallout") || dict.has(b"CL") {
                AnnotationKind::Callout
            } else {
                AnnotationKind::FreeText
            }
        }
        b"Ink" => AnnotationKind::Ink,
        b"Line" => {
            if intent.as_deref() == Some("LineDimension") {
                AnnotationKind::MeasureDistance
            } else {
                AnnotationKind::Line
            }
        }
        b"Square" => AnnotationKind::Square,
        b"Circle" => AnnotationKind::Circle,
        b"Polygon" => {
            if intent.as_deref() == Some("PolygonDimension") {
                AnnotationKind::MeasureArea
            } else {
                AnnotationKind::Polygon
            }
        }
        b"PolyLine" => {
            if intent.as_deref() == Some("PolyLineDimension") {
                AnnotationKind::MeasurePerimeter
            } else {
                AnnotationKind::PolyLine
            }
        }
        b"Stamp" => AnnotationKind::Stamp,
        b"FileAttachment" => AnnotationKind::FileAttachment,
        _ => return None,
    };

    let nm = dict
        .get(b"NM")
        .ok()
        .and_then(|o| object_to_text(deref_obj(doc, o)))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("annot-{}-{}", annot_id.0, annot_id.1));

    let rect = parse_rect(doc, dict.get(b"Rect").ok()).unwrap_or([0.0, 0.0, 24.0, 24.0]);
    let quad_points = parse_quad_points(doc, dict.get(b"QuadPoints").ok());
    let ink_paths = parse_ink_list(doc, dict.get(b"InkList").ok());
    let vertices = parse_points_array(doc, dict.get(b"Vertices").ok());
    let line_points = {
        let lp = parse_points_array(doc, dict.get(b"L").ok());
        if lp.len() >= 2 {
            Some([lp[0][0], lp[0][1], lp[1][0], lp[1][1]])
        } else {
            None
        }
    };
    let callout_points = parse_points_array(doc, dict.get(b"CL").ok());
    let color_rgb = parse_color_rgb(doc, dict.get(b"C").ok()).unwrap_or([0.96, 0.80, 0.16]);
    let interior_rgb = parse_color_rgb(doc, dict.get(b"IC").ok());
    let opacity = dict
        .get(b"CA")
        .ok()
        .and_then(|o| obj_as_f32(deref_obj(doc, o)))
        .unwrap_or(1.0)
        .clamp(0.05, 1.0);
    let border_width = dict
        .get(b"BS")
        .ok()
        .and_then(|o| deref_dict(doc, o))
        .and_then(|bs| bs.get(b"W").ok())
        .and_then(|o| obj_as_f32(deref_obj(doc, o)))
        .unwrap_or(1.5);

    let author = dict
        .get(b"T")
        .ok()
        .and_then(|o| object_to_text(deref_obj(doc, o)))
        .unwrap_or_default();
    let subject = dict
        .get(b"Subj")
        .ok()
        .and_then(|o| object_to_text(deref_obj(doc, o)))
        .unwrap_or_else(|| kind.label_tr().to_string());
    let contents = dict
        .get(b"Contents")
        .ok()
        .and_then(|o| object_to_text(deref_obj(doc, o)))
        .unwrap_or_default();
    let created_date = dict
        .get(b"CreationDate")
        .ok()
        .and_then(|o| object_to_text(deref_obj(doc, o)))
        .unwrap_or_default();
    let modified_date = dict
        .get(b"M")
        .ok()
        .and_then(|o| object_to_text(deref_obj(doc, o)))
        .unwrap_or_else(|| created_date.clone());

    let state = dict
        .get(b"State")
        .ok()
        .and_then(|o| object_to_text(deref_obj(doc, o)))
        .map(|s| ReviewState::from_pdf_state(&s))
        .unwrap_or(ReviewState::None);

    let in_reply_to_nm = dict.get(b"IRT").ok().and_then(|irt| match irt {
        Object::Reference(pid) => doc
            .get_dictionary(*pid)
            .ok()
            .and_then(|pdict| {
                pdict
                    .get(b"NM")
                    .ok()
                    .and_then(|o| object_to_text(deref_obj(doc, o)))
                    .or_else(|| Some(format!("annot-{}-{}", pid.0, pid.1)))
            }),
        other => object_to_text(other),
    });
    let reply_type = dict
        .get(b"RT")
        .ok()
        .and_then(|o| object_to_text(deref_obj(doc, o)));

    let icon_name = if kind == AnnotationKind::StickyNote {
        dict.get(b"Name")
            .ok()
            .and_then(|o| object_to_text(deref_obj(doc, o)))
    } else {
        None
    };
    let stamp_name = if kind == AnnotationKind::Stamp {
        dict.get(b"OdakStampTitle")
            .or_else(|_| dict.get(b"Name"))
            .ok()
            .and_then(|o| object_to_text(deref_obj(doc, o)))
    } else {
        None
    };

    let measure_value = dict
        .get(b"OdakMeasureValue")
        .ok()
        .and_then(|o| match deref_obj(doc, o) {
            Object::Real(r) => Some(*r),
            Object::Integer(i) => Some(*i as f64),
            _ => None,
        });
    let measure_unit = dict
        .get(b"OdakMeasureUnit")
        .ok()
        .and_then(|o| object_to_text(deref_obj(doc, o)))
        .map(|s| MeasureUnit::from_str_code(&s));
    let measure_display = dict
        .get(b"OdakMeasureDisplay")
        .ok()
        .and_then(|o| object_to_text(deref_obj(doc, o)));

    let (attachment_filename, attachment_size) = if kind == AnnotationKind::FileAttachment {
        let mut fname = None;
        let mut fsize = None;
        if let Ok(fs_obj) = dict.get(b"FS") {
            if let Some(fs_dict) = deref_dict(doc, fs_obj) {
                fname = fs_dict
                    .get(b"UF")
                    .or_else(|_| fs_dict.get(b"F"))
                    .ok()
                    .and_then(|o| object_to_text(deref_obj(doc, o)));
                if let Some(stream_obj) = fs_dict
                    .get(b"EF")
                    .ok()
                    .and_then(|o| deref_dict(doc, o))
                    .and_then(|ef| ef.get(b"F").ok())
                {
                    if let Object::Stream(st) = deref_obj(doc, stream_obj) {
                        let size_param = st
                            .dict
                            .get(b"Params")
                            .ok()
                            .and_then(|p| deref_dict(doc, p))
                            .and_then(|pd| pd.get(b"Size").ok())
                            .and_then(|o| o.as_i64().ok())
                            .map(|v| v.max(0) as usize);
                        fsize = size_param.or_else(|| {
                            st.decompressed_content()
                                .ok()
                                .map(|d| d.len())
                                .or(Some(st.content.len()))
                        });
                    }
                }
            }
        }
        (fname, fsize)
    } else {
        (None, None)
    };

    Some(AnnotationRecord {
        annot_id,
        nm,
        page_number,
        kind,
        rect,
        quad_points,
        ink_paths,
        vertices,
        line_points,
        callout_points,
        color_rgb,
        interior_rgb,
        opacity,
        border_width,
        author,
        subject,
        contents,
        created_date,
        modified_date,
        state,
        in_reply_to_nm,
        reply_type,
        icon_name,
        stamp_name,
        measure_value,
        measure_unit,
        measure_display,
        attachment_filename,
        attachment_size,
    })
}

/// Belgedeki veya belirli bir sayfadaki tüm açıklamaları listeler.
pub fn list_annotations(doc: &Document, page_number: Option<u32>) -> Vec<AnnotationRecord> {
    let pages = doc.get_pages();
    let mut out = Vec::new();
    match page_number {
        Some(p) => {
            if let Some(&page_id) = pages.get(&p) {
                for aid in page_annot_ids(doc, page_id) {
                    if let Ok(dict) = doc.get_dictionary(aid) {
                        if let Some(rec) = annot_record_from_dict(doc, p, aid, dict) {
                            out.push(rec);
                        }
                    }
                }
            }
        }
        None => {
            for (&p, &page_id) in &pages {
                for aid in page_annot_ids(doc, page_id) {
                    if let Ok(dict) = doc.get_dictionary(aid) {
                        if let Some(rec) = annot_record_from_dict(doc, p, aid, dict) {
                            out.push(rec);
                        }
                    }
                }
            }
        }
    }
    out
}

/// Metin işaretlemesi (`/Highlight`, `/Underline`, `/StrikeOut`, `/Caret`, `ReplaceText`) ekler.
pub fn add_text_markup(
    session: &mut PdfSession,
    req: &TextMarkupRequest,
) -> Result<AnnotationRecord, AnnotError> {
    if !matches!(
        req.kind,
        AnnotationKind::Highlight
            | AnnotationKind::Underline
            | AnnotationKind::StrikeOut
            | AnnotationKind::Caret
            | AnnotationKind::ReplaceText
    ) {
        return Err(AnnotError::InvalidGeometry(
            "Geçersiz metin işaretleme türü.".into(),
        ));
    }

    let page_id = session.page_object_id(req.page_number)?;
    let mut norm = normalize_rect(req.rect);
    if req.kind == AnnotationKind::Caret {
        if (norm[2] - norm[0]).abs() < 6.0 {
            let cx = (norm[0] + norm[2]) * 0.5;
            norm[0] = cx - 5.0;
            norm[2] = cx + 5.0;
        }
        if (norm[3] - norm[1]).abs() < 10.0 {
            norm[3] = norm[1] + 12.0;
        }
    }

    let quads = match &req.quad_points {
        Some(q) if !q.is_empty() => q.clone(),
        _ if req.kind == AnnotationKind::Caret => vec![],
        _ => compute_quads_for_rect(&session.doc, req.page_number, norm),
    };
    let mut final_rect = bbox_of_quads(&quads).unwrap_or(norm);
    if (final_rect[2] - final_rect[0]).abs() < 4.0 {
        final_rect[2] = final_rect[0] + 4.0;
    }
    if (final_rect[3] - final_rect[1]).abs() < 4.0 {
        final_rect[3] = final_rect[1] + 4.0;
    }

    let now_pdf = encode_pdf_date(Local::now());
    let author_nfc = normalize_nfc(&req.author);
    let contents_nfc = normalize_nfc(&req.contents);
    let subject_nfc = normalize_nfc(
        req.subject
            .as_deref()
            .unwrap_or_else(|| req.kind.label_tr()),
    );
    let nm = new_nm_uuid();

    let created_id = session.apply_mutation_with::<_, _, AnnotError>(
        format!("{} ekle", req.kind.label_tr()),
        |tx| {
            let ap_id = build_markup_appearance(
                tx,
                req.kind,
                final_rect,
                &quads,
                req.color_rgb,
                req.opacity,
            )?;

            let subtype_bytes: &[u8] = match req.kind {
                AnnotationKind::Highlight => b"Highlight",
                AnnotationKind::Underline => b"Underline",
                AnnotationKind::StrikeOut | AnnotationKind::ReplaceText => b"StrikeOut",
                AnnotationKind::Caret => b"Caret",
                _ => b"Highlight",
            };

            let mut dict = Dictionary::new();
            dict.set("Type", Object::Name(b"Annot".to_vec()));
            dict.set("Subtype", Object::Name(subtype_bytes.to_vec()));
            dict.set("Rect", rect_array(final_rect));
            dict.set("NM", pdf_text_object(&nm));
            dict.set("P", Object::Reference(page_id));
            dict.set("F", Object::Integer(4));
            dict.set("C", rgb_array(req.color_rgb));
            dict.set("CA", Object::Real(req.opacity.clamp(0.05, 1.0) as f64));
            dict.set("T", pdf_text_object(&author_nfc));
            dict.set("Subj", pdf_text_object(&subject_nfc));
            dict.set("Contents", pdf_text_object(&contents_nfc));
            dict.set("CreationDate", pdf_text_object(&now_pdf));
            dict.set("M", pdf_text_object(&now_pdf));
            if !quads.is_empty() {
                let mut flat = Vec::with_capacity(quads.len() * 8);
                for q in &quads {
                    for &v in q {
                        flat.push(Object::Real(v as f64));
                    }
                }
                dict.set("QuadPoints", Object::Array(flat));
            }
            if req.kind == AnnotationKind::ReplaceText {
                dict.set("OdakKind", pdf_text_object("ReplaceText"));
            }
            set_ap_normal(&mut dict, ap_id);

            let primary_id = tx.add_object(dict);
            append_page_annot(tx, page_id, primary_id)?;

            // Metin Değiştirme İşareti: ISO 32000 uyumlu eşlikçi Caret (/IRT + /RT /Group)
            if req.kind == AnnotationKind::ReplaceText {
                let caret_rect = [
                    final_rect[2] - 4.0,
                    final_rect[1],
                    final_rect[2] + 6.0,
                    (final_rect[1] + 12.0).max(final_rect[3]),
                ];
                let caret_ap_id = build_markup_appearance(
                    tx,
                    AnnotationKind::Caret,
                    caret_rect,
                    &[],
                    req.color_rgb,
                    req.opacity,
                )?;
                let mut caret = Dictionary::new();
                caret.set("Type", Object::Name(b"Annot".to_vec()));
                caret.set("Subtype", Object::Name(b"Caret".to_vec()));
                caret.set("Rect", rect_array(caret_rect));
                caret.set("NM", pdf_text_object(&new_nm_uuid()));
                caret.set("P", Object::Reference(page_id));
                caret.set("F", Object::Integer(4));
                caret.set("C", rgb_array(req.color_rgb));
                caret.set("CA", Object::Real(req.opacity.clamp(0.05, 1.0) as f64));
                caret.set("T", pdf_text_object(&author_nfc));
                caret.set("Subj", pdf_text_object("Metin Değiştirme Eki"));
                caret.set("Contents", pdf_text_object(&contents_nfc));
                caret.set("CreationDate", pdf_text_object(&now_pdf));
                caret.set("M", pdf_text_object(&now_pdf));
                caret.set("IRT", Object::Reference(primary_id));
                caret.set("RT", Object::Name(b"Group".to_vec()));
                caret.set("OdakCompanion", Object::Integer(1));
                set_ap_normal(&mut caret, caret_ap_id);
                let caret_id = tx.add_object(caret);
                append_page_annot(tx, page_id, caret_id)?;
            }

            Ok(primary_id)
        },
    )?;

    read_single_record(&session.doc, req.page_number, created_id)
}

/// Yapışkan not (`/Text`) ekler.
pub fn add_sticky_note(
    session: &mut PdfSession,
    req: &StickyNoteRequest,
) -> Result<AnnotationRecord, AnnotError> {
    let page_id = session.page_object_id(req.page_number)?;
    let rect = [
        req.point[0] - 12.0,
        req.point[1] - 12.0,
        req.point[0] + 12.0,
        req.point[1] + 12.0,
    ];
    let now_pdf = encode_pdf_date(Local::now());
    let author_nfc = normalize_nfc(&req.author);
    let contents_nfc = normalize_nfc(&req.contents);
    let subject_nfc = normalize_nfc(req.subject.as_deref().unwrap_or("Yapışkan Not"));
    let nm = new_nm_uuid();

    let created_id =
        session.apply_mutation_with::<_, _, AnnotError>("Yapışkan not ekle", |tx| {
            let ap_id = build_sticky_note_appearance(tx, req.icon, req.color_rgb, req.opacity)?;
            let mut dict = Dictionary::new();
            dict.set("Type", Object::Name(b"Annot".to_vec()));
            dict.set("Subtype", Object::Name(b"Text".to_vec()));
            dict.set("Rect", rect_array(rect));
            dict.set("Name", Object::Name(req.icon.to_pdf_name().as_bytes().to_vec()));
            dict.set("Open", Object::Boolean(false));
            dict.set("NM", pdf_text_object(&nm));
            dict.set("P", Object::Reference(page_id));
            dict.set("F", Object::Integer(4));
            dict.set("C", rgb_array(req.color_rgb));
            dict.set("CA", Object::Real(req.opacity.clamp(0.05, 1.0) as f64));
            dict.set("T", pdf_text_object(&author_nfc));
            dict.set("Subj", pdf_text_object(&subject_nfc));
            dict.set("Contents", pdf_text_object(&contents_nfc));
            dict.set("CreationDate", pdf_text_object(&now_pdf));
            dict.set("M", pdf_text_object(&now_pdf));
            set_ap_normal(&mut dict, ap_id);
            let id = tx.add_object(dict);
            append_page_annot(tx, page_id, id)?;
            Ok(id)
        })?;

    read_single_record(&session.doc, req.page_number, created_id)
}

/// Mevcut bir açıklamaya yerel inceleme yanıtı (`/IRT` + `/RT /R`) ekler.
pub fn reply_to_annotation(
    session: &mut PdfSession,
    page_number: u32,
    parent_annot_id: (u32, u16),
    author: &str,
    contents: &str,
) -> Result<AnnotationRecord, AnnotError> {
    let page_id = session.page_object_id(page_number)?;
    let parent_dict = session
        .doc
        .get_dictionary(parent_annot_id)
        .map_err(|_| AnnotError::AnnotationNotFound(format!("{:?}", parent_annot_id)))?;
    let parent_rect =
        parse_rect(&session.doc, parent_dict.get(b"Rect").ok()).unwrap_or([72.0, 720.0, 96.0, 744.0]);
    let parent_color =
        parse_color_rgb(&session.doc, parent_dict.get(b"C").ok()).unwrap_or([0.96, 0.80, 0.16]);
    let existing_nm = parent_dict
        .get(b"NM")
        .ok()
        .and_then(|o| object_to_text(deref_obj(&session.doc, o)))
        .filter(|s| !s.is_empty());

    let now_pdf = encode_pdf_date(Local::now());
    let author_nfc = normalize_nfc(author);
    let contents_nfc = normalize_nfc(contents);
    let reply_nm = new_nm_uuid();

    let created_id =
        session.apply_mutation_with::<_, _, AnnotError>("Yoruma yanıt ekle", |tx| {
            if existing_nm.is_none() {
                if let Ok(Object::Dictionary(pd)) = tx.get_object_mut(parent_annot_id) {
                    pd.set("NM", pdf_text_object(&new_nm_uuid()));
                }
            }
            let ap_id =
                build_sticky_note_appearance(tx, StickyNoteIcon::Comment, parent_color, 1.0)?;

            let mut dict = Dictionary::new();
            dict.set("Type", Object::Name(b"Annot".to_vec()));
            dict.set("Subtype", Object::Name(b"Text".to_vec()));
            dict.set("Rect", rect_array(parent_rect));
            dict.set("Name", Object::Name(b"Comment".to_vec()));
            dict.set("Open", Object::Boolean(false));
            dict.set("NM", pdf_text_object(&reply_nm));
            dict.set("P", Object::Reference(page_id));
            // Bit 6 (32): NoView — tuvalde ebeveyn üstünü örtmez; yorumlar panelinde görünür
            dict.set("F", Object::Integer(32));
            dict.set("C", rgb_array(parent_color));
            dict.set("T", pdf_text_object(&author_nfc));
            dict.set("Subj", pdf_text_object("Yanıt"));
            dict.set("Contents", pdf_text_object(&contents_nfc));
            dict.set("CreationDate", pdf_text_object(&now_pdf));
            dict.set("M", pdf_text_object(&now_pdf));
            dict.set("IRT", Object::Reference(parent_annot_id));
            dict.set("RT", Object::Name(b"R".to_vec()));
            set_ap_normal(&mut dict, ap_id);

            let id = tx.add_object(dict);
            append_page_annot(tx, page_id, id)?;
            Ok(id)
        })?;

    read_single_record(&session.doc, page_number, created_id)
}

/// Oklu çağrı kutusu (`/FreeTextCallout`) ekler.
pub fn add_callout(
    session: &mut PdfSession,
    font_registry: &FontRegistry,
    req: &CalloutRequest,
) -> Result<AnnotationRecord, AnnotError> {
    if req.callout_points.len() < 2 {
        return Err(AnnotError::InvalidGeometry(
            "Çağrı kutusu için en az 2 kılavuz noktası gerekir.".into(),
        ));
    }
    let page_id = session.page_object_id(req.page_number)?;
    let brect = normalize_rect(req.box_rect);
    let mut all_pts = req.callout_points.clone();
    all_pts.push([brect[0], brect[1]]);
    all_pts.push([brect[2], brect[3]]);
    let total_rect = bbox_of_points(&all_pts, 4.0);

    // /RD: dış Rect ile metin kutusu arasındaki kenar boşlukları
    let rd = [
        (brect[0] - total_rect[0]).max(0.0),
        (brect[1] - total_rect[1]).max(0.0),
        (total_rect[2] - brect[2]).max(0.0),
        (total_rect[3] - brect[3]).max(0.0),
    ];

    let now_pdf = encode_pdf_date(Local::now());
    let author_nfc = normalize_nfc(&req.author);
    let contents_nfc = normalize_nfc(&req.contents);
    let subject_nfc = normalize_nfc(req.subject.as_deref().unwrap_or("Çağrı Kutusu"));
    let nm = new_nm_uuid();

    let created_id =
        session.apply_mutation_with::<_, _, AnnotError>("Çağrı kutusu ekle", |tx| {
            let ap_id = build_callout_appearance(
                tx,
                font_registry,
                total_rect,
                brect,
                &req.callout_points,
                &req.font_family,
                req.font_size,
                req.color_rgb,
                req.interior_rgb,
                req.border_width,
                req.opacity,
                req.line_ending,
                &contents_nfc,
            )?;

            let mut dict = Dictionary::new();
            dict.set("Type", Object::Name(b"Annot".to_vec()));
            dict.set("Subtype", Object::Name(b"FreeText".to_vec()));
            dict.set("IT", Object::Name(b"FreeTextCallout".to_vec()));
            dict.set("Rect", rect_array(total_rect));
            dict.set("RD", rect_array(rd));
            dict.set(
                "CL",
                Object::Array(
                    req.callout_points
                        .iter()
                        .flat_map(|p| [Object::Real(p[0] as f64), Object::Real(p[1] as f64)])
                        .collect(),
                ),
            );
            dict.set(
                "LE",
                Object::Name(req.line_ending.to_pdf_name().as_bytes().to_vec()),
            );
            dict.set("NM", pdf_text_object(&nm));
            dict.set("P", Object::Reference(page_id));
            dict.set("F", Object::Integer(4));
            dict.set("C", rgb_array(req.color_rgb));
            dict.set("IC", rgb_array(req.interior_rgb));
            dict.set("CA", Object::Real(req.opacity.clamp(0.05, 1.0) as f64));
            dict.set(
                "DA",
                pdf_text_object(&format!("/F1 {:.1} Tf 0 0 0 rg", req.font_size)),
            );
            set_border_style(&mut dict, req.border_width);
            dict.set("OdakFontFamily", pdf_text_object(&req.font_family));
            dict.set("OdakFontSize", Object::Real(req.font_size as f64));
            dict.set("T", pdf_text_object(&author_nfc));
            dict.set("Subj", pdf_text_object(&subject_nfc));
            dict.set("Contents", pdf_text_object(&contents_nfc));
            dict.set("CreationDate", pdf_text_object(&now_pdf));
            dict.set("M", pdf_text_object(&now_pdf));
            set_ap_normal(&mut dict, ap_id);

            let id = tx.add_object(dict);
            append_page_annot(tx, page_id, id)?;
            Ok(id)
        })?;

    read_single_record(&session.doc, req.page_number, created_id)
}

/// Serbest çizim (`/Ink`) ekler.
pub fn add_ink_drawing(
    session: &mut PdfSession,
    req: &InkRequest,
) -> Result<AnnotationRecord, AnnotError> {
    let flat_pts: Vec<[f32; 2]> = req.paths.iter().flatten().copied().collect();
    if flat_pts.is_empty() {
        return Err(AnnotError::InvalidGeometry(
            "Serbest çizim için en az bir çizgi noktası gerekir.".into(),
        ));
    }
    let page_id = session.page_object_id(req.page_number)?;
    let pad = (req.border_width * 1.5).max(4.0);
    let rect = bbox_of_points(&flat_pts, pad);

    let now_pdf = encode_pdf_date(Local::now());
    let author_nfc = normalize_nfc(&req.author);
    let contents_nfc = normalize_nfc(&req.contents);
    let subject_nfc = normalize_nfc(req.subject.as_deref().unwrap_or("Serbest Çizim"));
    let nm = new_nm_uuid();

    let created_id =
        session.apply_mutation_with::<_, _, AnnotError>("Serbest çizim ekle", |tx| {
            let ap_id = build_ink_appearance(
                tx,
                rect,
                &req.paths,
                req.color_rgb,
                req.border_width,
                req.opacity,
            )?;

            let ink_list: Vec<Object> = req
                .paths
                .iter()
                .filter(|s| !s.is_empty())
                .map(|stroke| {
                    Object::Array(
                        stroke
                            .iter()
                            .flat_map(|p| [Object::Real(p[0] as f64), Object::Real(p[1] as f64)])
                            .collect(),
                    )
                })
                .collect();

            let mut dict = Dictionary::new();
            dict.set("Type", Object::Name(b"Annot".to_vec()));
            dict.set("Subtype", Object::Name(b"Ink".to_vec()));
            dict.set("Rect", rect_array(rect));
            dict.set("InkList", Object::Array(ink_list));
            dict.set("NM", pdf_text_object(&nm));
            dict.set("P", Object::Reference(page_id));
            dict.set("F", Object::Integer(4));
            dict.set("C", rgb_array(req.color_rgb));
            dict.set("CA", Object::Real(req.opacity.clamp(0.05, 1.0) as f64));
            set_border_style(&mut dict, req.border_width);
            dict.set("T", pdf_text_object(&author_nfc));
            dict.set("Subj", pdf_text_object(&subject_nfc));
            dict.set("Contents", pdf_text_object(&contents_nfc));
            dict.set("CreationDate", pdf_text_object(&now_pdf));
            dict.set("M", pdf_text_object(&now_pdf));
            set_ap_normal(&mut dict, ap_id);

            let id = tx.add_object(dict);
            append_page_annot(tx, page_id, id)?;
            Ok(id)
        })?;

    read_single_record(&session.doc, req.page_number, created_id)
}

/// Geometrik şekil (`/Line`, `/Square`, `/Circle`, `/Polygon`, `/PolyLine`) ekler.
pub fn add_shape_annotation(
    session: &mut PdfSession,
    req: &ShapeRequest,
) -> Result<AnnotationRecord, AnnotError> {
    if !matches!(
        req.kind,
        AnnotationKind::Line
            | AnnotationKind::Square
            | AnnotationKind::Circle
            | AnnotationKind::Polygon
            | AnnotationKind::PolyLine
    ) {
        return Err(AnnotError::InvalidGeometry(
            "Geçersiz geometrik şekil türü.".into(),
        ));
    }
    let page_id = session.page_object_id(req.page_number)?;
    let pad = (req.border_width * 2.0 + 6.0).max(8.0);
    let rect = match req.kind {
        AnnotationKind::Line => {
            let lp = req
                .line_points
                .or(req.rect)
                .ok_or_else(|| AnnotError::InvalidGeometry("Çizgi koordinatları eksik.".into()))?;
            bbox_of_points(&[[lp[0], lp[1]], [lp[2], lp[3]]], pad)
        }
        AnnotationKind::Polygon | AnnotationKind::PolyLine => {
            if req.vertices.len() < 2 {
                return Err(AnnotError::InvalidGeometry(
                    "Çokgen/çoklu çizgi için en az 2 köşe noktası gerekir.".into(),
                ));
            }
            bbox_of_points(&req.vertices, pad)
        }
        _ => {
            let mut r = normalize_rect(
                req.rect.ok_or_else(|| {
                    AnnotError::InvalidGeometry("Şekil dikdörtgeni eksik.".into())
                })?,
            );
            if (r[2] - r[0]).abs() < 4.0 {
                r[2] = r[0] + 4.0;
            }
            if (r[3] - r[1]).abs() < 4.0 {
                r[3] = r[1] + 4.0;
            }
            r
        }
    };

    let now_pdf = encode_pdf_date(Local::now());
    let author_nfc = normalize_nfc(&req.author);
    let contents_nfc = normalize_nfc(&req.contents);
    let subject_nfc = normalize_nfc(
        req.subject
            .as_deref()
            .unwrap_or_else(|| req.kind.label_tr()),
    );
    let nm = new_nm_uuid();

    let created_id = session.apply_mutation_with::<_, _, AnnotError>(
        format!("{} ekle", req.kind.label_tr()),
        |tx| {
            let ap_id = build_shape_appearance(
                tx,
                req.kind,
                rect,
                req.line_points,
                &req.vertices,
                req.line_endings,
                req.color_rgb,
                req.interior_rgb,
                req.border_width,
                req.opacity,
            )?;

            let subtype: &[u8] = match req.kind {
                AnnotationKind::Line => b"Line",
                AnnotationKind::Square => b"Square",
                AnnotationKind::Circle => b"Circle",
                AnnotationKind::Polygon => b"Polygon",
                AnnotationKind::PolyLine => b"PolyLine",
                _ => b"Square",
            };

            let mut dict = Dictionary::new();
            dict.set("Type", Object::Name(b"Annot".to_vec()));
            dict.set("Subtype", Object::Name(subtype.to_vec()));
            dict.set("Rect", rect_array(rect));
            dict.set("NM", pdf_text_object(&nm));
            dict.set("P", Object::Reference(page_id));
            dict.set("F", Object::Integer(4));
            dict.set("C", rgb_array(req.color_rgb));
            if let Some(fill) = req.interior_rgb {
                dict.set("IC", rgb_array(fill));
            }
            dict.set("CA", Object::Real(req.opacity.clamp(0.05, 1.0) as f64));
            set_border_style(&mut dict, req.border_width);

            if req.kind == AnnotationKind::Line {
                let lp = req.line_points.or(req.rect).unwrap_or(rect);
                dict.set("L", rect_array(lp));
                if let Some([le0, le1]) = req.line_endings {
                    dict.set(
                        "LE",
                        Object::Array(vec![
                            Object::Name(le0.to_pdf_name().as_bytes().to_vec()),
                            Object::Name(le1.to_pdf_name().as_bytes().to_vec()),
                        ]),
                    );
                }
            }
            if matches!(
                req.kind,
                AnnotationKind::Polygon | AnnotationKind::PolyLine
            ) {
                dict.set(
                    "Vertices",
                    Object::Array(
                        req.vertices
                            .iter()
                            .flat_map(|p| [Object::Real(p[0] as f64), Object::Real(p[1] as f64)])
                            .collect(),
                    ),
                );
            }

            dict.set("T", pdf_text_object(&author_nfc));
            dict.set("Subj", pdf_text_object(&subject_nfc));
            dict.set("Contents", pdf_text_object(&contents_nfc));
            dict.set("CreationDate", pdf_text_object(&now_pdf));
            dict.set("M", pdf_text_object(&now_pdf));
            set_ap_normal(&mut dict, ap_id);

            let id = tx.add_object(dict);
            append_page_annot(tx, page_id, id)?;
            Ok(id)
        },
    )?;

    read_single_record(&session.doc, req.page_number, created_id)
}

/// Mevcut bir açıklamayı günceller ve `/AP` görünüm akışını yeniden oluşturur.
pub fn update_annotation(
    session: &mut PdfSession,
    font_registry: &FontRegistry,
    req: &UpdateAnnotationRequest,
) -> Result<AnnotationRecord, AnnotError> {
    let page_id = session.page_object_id(req.page_number)?;
    let orig_record = {
        let dict = session
            .doc
            .get_dictionary(req.annot_id)
            .map_err(|_| AnnotError::AnnotationNotFound(format!("{:?}", req.annot_id)))?;
        annot_record_from_dict(&session.doc, req.page_number, req.annot_id, dict)
            .ok_or_else(|| AnnotError::AnnotationNotFound(format!("{:?}", req.annot_id)))?
    };

    let existing_font_family = session
        .doc
        .get_dictionary(req.annot_id)
        .ok()
        .and_then(|d| d.get(b"OdakFontFamily").ok())
        .and_then(|o| object_to_text(deref_obj(&session.doc, o)))
        .unwrap_or_else(|| "Liberation Sans".to_string());
    let existing_font_size = session
        .doc
        .get_dictionary(req.annot_id)
        .ok()
        .and_then(|d| d.get(b"OdakFontSize").ok())
        .and_then(|o| obj_as_f32(deref_obj(&session.doc, o)))
        .unwrap_or(10.5);
    let existing_rd = session
        .doc
        .get_dictionary(req.annot_id)
        .ok()
        .and_then(|d| parse_rect(&session.doc, d.get(b"RD").ok()));
    let existing_le = session
        .doc
        .get_dictionary(req.annot_id)
        .ok()
        .and_then(|d| d.get(b"LE").ok())
        .and_then(|o| match deref_obj(&session.doc, o) {
            Object::Name(n) => Some([
                LineEndingStyle::from_pdf_name(&String::from_utf8_lossy(n)),
                LineEndingStyle::None,
            ]),
            Object::Array(a) if a.len() >= 2 => Some([
                a[0].as_name()
                    .ok()
                    .map(|n| LineEndingStyle::from_pdf_name(&String::from_utf8_lossy(n)))
                    .unwrap_or(LineEndingStyle::None),
                a[1].as_name()
                    .ok()
                    .map(|n| LineEndingStyle::from_pdf_name(&String::from_utf8_lossy(n)))
                    .unwrap_or(LineEndingStyle::None),
            ]),
            _ => None,
        });

    let new_contents = req
        .contents
        .as_deref()
        .map(normalize_nfc)
        .unwrap_or_else(|| orig_record.contents.clone());
    let new_author = req
        .author
        .as_deref()
        .map(normalize_nfc)
        .unwrap_or_else(|| orig_record.author.clone());
    let new_subject = req
        .subject
        .as_deref()
        .map(normalize_nfc)
        .unwrap_or_else(|| orig_record.subject.clone());
    let new_color = req.color_rgb.unwrap_or(orig_record.color_rgb);
    let new_interior = req.interior_rgb.unwrap_or(orig_record.interior_rgb);
    let new_opacity = req
        .opacity
        .unwrap_or(orig_record.opacity)
        .clamp(0.05, 1.0);
    let new_border = req.border_width.unwrap_or(orig_record.border_width);
    let new_state = req.state.unwrap_or(orig_record.state);
    let new_rect = req
        .rect
        .map(normalize_rect)
        .unwrap_or(orig_record.rect);
    let now_pdf = encode_pdf_date(Local::now());

    // Metin Değiştirme İşareti için eşlikçi Caret varsa bul
    let companion_caret_id: Option<ObjectId> = if orig_record.kind == AnnotationKind::ReplaceText {
        page_annot_ids(&session.doc, page_id)
            .into_iter()
            .find(|&id| {
                session
                    .doc
                    .get_dictionary(id)
                    .ok()
                    .map(|d| {
                        let irt_ok = d.get(b"IRT").ok().and_then(|o| o.as_reference().ok())
                            == Some(req.annot_id);
                        let comp_ok = d
                            .get(b"OdakCompanion")
                            .ok()
                            .and_then(|o| o.as_i64().ok())
                            == Some(1);
                        irt_ok && comp_ok
                    })
                    .unwrap_or(false)
            })
    } else {
        None
    };

    session.apply_mutation_with::<_, _, AnnotError>("Açıklamayı güncelle", |tx| {
        let new_ap_id: Option<ObjectId> = match orig_record.kind {
            AnnotationKind::Highlight
            | AnnotationKind::Underline
            | AnnotationKind::StrikeOut
            | AnnotationKind::Caret
            | AnnotationKind::ReplaceText => Some(build_markup_appearance(
                tx,
                orig_record.kind,
                new_rect,
                &orig_record.quad_points,
                new_color,
                new_opacity,
            )?),
            AnnotationKind::StickyNote => {
                let icon = StickyNoteIcon::from_pdf_name(
                    orig_record.icon_name.as_deref().unwrap_or("Comment"),
                );
                Some(build_sticky_note_appearance(
                    tx, icon, new_color, new_opacity,
                )?)
            }
            AnnotationKind::Callout | AnnotationKind::FreeText => {
                let brect = if let Some(rd) = existing_rd {
                    [
                        new_rect[0] + rd[0],
                        new_rect[1] + rd[1],
                        new_rect[2] - rd[2],
                        new_rect[3] - rd[3],
                    ]
                } else {
                    new_rect
                };
                let le = existing_le
                    .map(|arr| arr[0])
                    .unwrap_or(LineEndingStyle::OpenArrow);
                Some(build_callout_appearance(
                    tx,
                    font_registry,
                    new_rect,
                    brect,
                    &orig_record.callout_points,
                    &existing_font_family,
                    existing_font_size,
                    new_color,
                    new_interior.unwrap_or([1.0, 0.99, 0.90]),
                    new_border,
                    new_opacity,
                    le,
                    &new_contents,
                )?)
            }
            AnnotationKind::Ink => Some(build_ink_appearance(
                tx,
                new_rect,
                &orig_record.ink_paths,
                new_color,
                new_border,
                new_opacity,
            )?),
            AnnotationKind::Line
            | AnnotationKind::Square
            | AnnotationKind::Circle
            | AnnotationKind::Polygon
            | AnnotationKind::PolyLine => Some(build_shape_appearance(
                tx,
                orig_record.kind,
                new_rect,
                orig_record.line_points,
                &orig_record.vertices,
                existing_le,
                new_color,
                new_interior,
                new_border,
                new_opacity,
            )?),
            AnnotationKind::MeasureDistance
            | AnnotationKind::MeasurePerimeter
            | AnnotationKind::MeasureArea => {
                let disp = orig_record
                    .measure_display
                    .as_deref()
                    .unwrap_or(&new_contents);
                Some(build_measurement_appearance(
                    tx,
                    font_registry,
                    orig_record.kind,
                    new_rect,
                    orig_record.line_points,
                    &orig_record.vertices,
                    new_color,
                    new_interior,
                    new_border,
                    new_opacity,
                    disp,
                )?)
            }
            AnnotationKind::FileAttachment => Some(build_attachment_icon_appearance(
                tx,
                new_color,
                new_opacity,
            )?),
            AnnotationKind::Stamp => None,
        };

        let dict = tx
            .get_object_mut(req.annot_id)?
            .as_dict_mut()
            .map_err(odak_core::CoreError::from)?;
        dict.set("Rect", rect_array(new_rect));
        dict.set("Contents", pdf_text_object(&new_contents));
        dict.set("T", pdf_text_object(&new_author));
        dict.set("Subj", pdf_text_object(&new_subject));
        dict.set("C", rgb_array(new_color));
        if let Some(fill) = new_interior {
            dict.set("IC", rgb_array(fill));
        } else {
            dict.remove(b"IC");
        }
        dict.set("CA", Object::Real(new_opacity as f64));
        set_border_style(dict, new_border);
        dict.set("M", pdf_text_object(&now_pdf));
        match new_state.to_pdf_state() {
            Some(st_name) => {
                dict.set("State", pdf_text_object(st_name));
                dict.set("StateModel", pdf_text_object("Review"));
            }
            None => {
                dict.remove(b"State");
                dict.remove(b"StateModel");
            }
        }
        if let Some(ap_id) = new_ap_id {
            set_ap_normal(dict, ap_id);
        }

        if let Some(cid) = companion_caret_id {
            if let Ok(Object::Dictionary(cdict)) = tx.get_object_mut(cid) {
                cdict.set("Contents", pdf_text_object(&new_contents));
                cdict.set("T", pdf_text_object(&new_author));
                cdict.set("C", rgb_array(new_color));
                cdict.set("M", pdf_text_object(&now_pdf));
            }
        }
        Ok(())
    })?;

    read_single_record(&session.doc, req.page_number, req.annot_id)
}

/// Açıklamayı ve ona bağlı tüm yanıtları/grup eşlikçilerini tek bir geri alınabilir işlemde siler.
pub fn delete_annotation(
    session: &mut PdfSession,
    page_number: u32,
    annot_id: (u32, u16),
) -> Result<Vec<(u32, u16)>, AnnotError> {
    let page_id = session.page_object_id(page_number)?;
    let page_annots = page_annot_ids(&session.doc, page_id);
    if !page_annots.contains(&annot_id) {
        return Err(AnnotError::AnnotationNotFound(format!("{:?}", annot_id)));
    }

    // /IRT bağımlı yanıtları ve eşlikçi Caret nesnelerini özyinelemeli topla
    let mut children_by_parent: HashMap<ObjectId, Vec<ObjectId>> = HashMap::new();
    for &aid in &page_annots {
        if let Ok(dict) = session.doc.get_dictionary(aid) {
            if let Ok(Object::Reference(pid)) = dict.get(b"IRT") {
                children_by_parent.entry(*pid).or_default().push(aid);
            }
        }
    }

    let mut to_remove = HashSet::new();
    let mut stack = vec![annot_id];
    while let Some(curr) = stack.pop() {
        if to_remove.insert(curr) {
            if let Some(kids) = children_by_parent.get(&curr) {
                for &k in kids {
                    stack.push(k);
                }
            }
        }
    }

    let mut removed_list: Vec<(u32, u16)> = to_remove.iter().copied().collect();
    removed_list.sort();

    session.apply_mutation_with::<_, _, AnnotError>("Açıklamayı sil", |tx| {
        remove_page_annot_refs(tx, page_id, &to_remove)
    })?;

    Ok(removed_list)
}

pub(crate) fn read_single_record(
    doc: &Document,
    page_number: u32,
    annot_id: ObjectId,
) -> Result<AnnotationRecord, AnnotError> {
    let dict = doc
        .get_dictionary(annot_id)
        .map_err(|_| AnnotError::AnnotationNotFound(format!("{:?}", annot_id)))?;
    annot_record_from_dict(doc, page_number, annot_id, dict)
        .ok_or_else(|| AnnotError::AnnotationNotFound(format!("{:?}", annot_id)))
}
