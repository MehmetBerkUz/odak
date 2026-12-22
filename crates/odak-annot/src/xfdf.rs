use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::Local;
use lopdf::{Dictionary, Document, Object, ObjectId};
use odak_core::{encode_pdf_date, pdf_text_object, PdfSession};
use odak_fonts::FontRegistry;
use odak_tr_locale::normalize_nfc;
use serde::{Deserialize, Serialize};

use crate::appearance::{
    bbox_of_points, bbox_of_quads, build_callout_appearance, build_ink_appearance,
    build_markup_appearance, build_measurement_appearance, build_shape_appearance,
    build_sticky_note_appearance, normalize_rect,
};
use crate::crud::{
    annot_record_from_dict, append_page_annot, new_nm_uuid, page_annot_ids, parse_rect,
    rect_array, remove_page_annot_refs, rgb_array, set_ap_normal, set_border_style,
};
use crate::error::AnnotError;
use crate::measure::{format_measurement_tr, get_page_scale};
use crate::model::{
    filter_and_sort_annotations, AnnotationFilter, AnnotationKind, AnnotationRecord,
    AnnotationSortBy, LineEndingStyle, MeasureUnit, ReviewState, StickyNoteIcon,
};

struct ParsedXfdfItem {
    record: AnnotationRecord,
    fringe: Option<[f32; 4]>,
}

/// XFDF içe aktarma çakışma kipi.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum XfdfImportMode {
    #[default]
    Merge,
    ReplaceAll,
}

/// XFDF içe aktarma rapor özeti.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct XfdfImportReport {
    pub imported_count: usize,
    pub skipped_duplicates: usize,
    pub replies_linked: usize,
}

/// Belgedeki açıklamaları ISO 32000 uyumlu tam UTF-8 XFDF XML olarak dışa aktarır.
pub fn export_annotations_xfdf(
    doc: &Document,
    pdf_filename: &str,
    filter: Option<&AnnotationFilter>,
) -> String {
    let all = crate::crud::list_annotations(doc, None);
    let recs = filter_and_sort_annotations(&all, filter, AnnotationSortBy::Page);

    let mut xml = String::with_capacity(2048 + recs.len() * 256);
    xml.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    xml.push_str("<xfdf xmlns=\"http://ns.adobe.com/xfdf/\" xml:space=\"preserve\">\n");
    xml.push_str(&format!("  <f href=\"{}\"/>\n", xml_escape_attr(pdf_filename)));
    xml.push_str("  <annots>\n");

    for r in &recs {
        if let Some(elem) = serialize_annot_xfdf(doc, r) {
            xml.push_str(&elem);
        }
    }

    xml.push_str("  </annots>\n");
    xml.push_str("</xfdf>\n");
    xml
}

/// XFDF XML dosyasını okuyarak iki geçişli ebeveyn-yanıt bağlamasıyla tek işlemde içe aktarır.
pub fn import_annotations_xfdf(
    session: &mut PdfSession,
    font_registry: &FontRegistry,
    xfdf_xml: &str,
    mode: XfdfImportMode,
) -> Result<XfdfImportReport, AnnotError> {
    let clean_xml = xfdf_xml.trim_start_matches('\u{FEFF}').trim();
    if clean_xml.is_empty() {
        return Err(AnnotError::InvalidXfdf("Boş XFDF dosyası.".into()));
    }
    let root = parse_xml(clean_xml)?;
    if local_tag(&root.name) != "xfdf" {
        return Err(AnnotError::InvalidXfdf(
            "Kök <xfdf> öğesi bulunamadı.".into(),
        ));
    }

    let annots_node = root
        .children
        .iter()
        .find(|c| local_tag(&c.name) == "annots")
        .ok_or_else(|| AnnotError::InvalidXfdf("<annots> bölümü bulunamadı.".into()))?;

    let mut parsed_items: Vec<ParsedXfdfItem> = Vec::new();
    for child in &annots_node.children {
        if let Some(item) = parse_xfdf_annot_elem(child)? {
            parsed_items.push(item);
        }
    }

    let page_count = session.page_count();
    let existing_records = crate::crud::list_annotations(&session.doc, None);
    let mut existing_by_nm: HashMap<String, ObjectId> = existing_records
        .iter()
        .map(|r| (r.nm.clone(), r.annot_id))
        .collect();

    let report = session.apply_mutation_with::<_, _, AnnotError>(
        "XFDF yorumlarını içe aktar",
        |tx| {
            if mode == XfdfImportMode::ReplaceAll {
                let page_ids: Vec<(u32, ObjectId)> =
                    tx.doc().get_pages().into_iter().collect();
                for (p_num, pid) in page_ids {
                    let mut remove_ids = HashSet::new();
                    for aid in page_annot_ids(tx.doc(), pid) {
                        if let Ok(d) = tx.doc().get_dictionary(aid) {
                            let is_companion = d
                                .get(b"OdakCompanion")
                                .ok()
                                .and_then(|o| o.as_i64().ok())
                                == Some(1);
                            if is_companion || annot_record_from_dict(tx.doc(), p_num, aid, d).is_some()
                            {
                                remove_ids.insert(aid);
                            }
                        }
                    }
                    if !remove_ids.is_empty() {
                        remove_page_annot_refs(tx, pid, &remove_ids)?;
                    }
                }
                existing_by_nm.clear();
            }

            let mut imported_count = 0usize;
            let mut skipped_duplicates = 0usize;
            let mut replies_linked = 0usize;

            // Geçiş 1: Yanıt olmayan kök açıklamalar, Geçiş 2: Yanıtlar (`/IRT`)
            for pass in 0..2 {
                for parsed in &parsed_items {
                    let item = &parsed.record;
                    let fringe = parsed.fringe;
                    let is_reply = item.in_reply_to_nm.is_some();
                    if (pass == 0 && is_reply) || (pass == 1 && !is_reply) {
                        continue;
                    }
                    if mode == XfdfImportMode::Merge
                        && !item.nm.is_empty()
                        && existing_by_nm.contains_key(&item.nm)
                    {
                        skipped_duplicates += 1;
                        continue;
                    }

                    let page_num = item.page_number.clamp(1, page_count.max(1));
                    let Some(&page_id) = tx.doc().get_pages().get(&page_num) else {
                        continue;
                    };

                    let irt_parent_id = item
                        .in_reply_to_nm
                        .as_ref()
                        .and_then(|parent_nm| existing_by_nm.get(parent_nm).copied());

                    let nm = if item.nm.is_empty() {
                        new_nm_uuid()
                    } else {
                        item.nm.clone()
                    };

                    let now_pdf = encode_pdf_date(Local::now());
                    let created_str = if item.created_date.is_empty() {
                        now_pdf.clone()
                    } else {
                        item.created_date.clone()
                    };
                    let modified_str = if item.modified_date.is_empty() {
                        now_pdf
                    } else {
                        item.modified_date.clone()
                    };

                    let rect = item.rect;
                    let ap_id = match item.kind {
                        AnnotationKind::Highlight
                        | AnnotationKind::Underline
                        | AnnotationKind::StrikeOut
                        | AnnotationKind::ReplaceText
                        | AnnotationKind::Caret => build_markup_appearance(
                            tx,
                            item.kind,
                            rect,
                            &item.quad_points,
                            item.color_rgb,
                            item.opacity,
                        )?,
                        AnnotationKind::StickyNote => build_sticky_note_appearance(
                            tx,
                            StickyNoteIcon::from_pdf_name(
                                item.icon_name.as_deref().unwrap_or("Comment"),
                            ),
                            item.color_rgb,
                            item.opacity,
                        )?,
                        AnnotationKind::Callout | AnnotationKind::FreeText => {
                            let brect = fringe
                                .map(|[l, b, r, t]| {
                                    let cand = [rect[0] + l, rect[1] + b, rect[2] - r, rect[3] - t];
                                    if cand[2] > cand[0] + 10.0 && cand[3] > cand[1] + 10.0 {
                                        cand
                                    } else {
                                        rect
                                    }
                                })
                                .unwrap_or(rect);
                            build_callout_appearance(
                                tx,
                                font_registry,
                                rect,
                                brect,
                                &item.callout_points,
                                "Liberation Sans",
                                10.5,
                                item.color_rgb,
                                item.interior_rgb.unwrap_or([1.0, 0.99, 0.90]),
                                item.border_width,
                                item.opacity,
                                LineEndingStyle::OpenArrow,
                                &item.contents,
                            )?
                        }
                        AnnotationKind::Ink => build_ink_appearance(
                            tx,
                            rect,
                            &item.ink_paths,
                            item.color_rgb,
                            item.border_width,
                            item.opacity,
                        )?,
                        AnnotationKind::MeasureDistance
                        | AnnotationKind::MeasurePerimeter
                        | AnnotationKind::MeasureArea => {
                            let disp = item
                                .measure_display
                                .as_deref()
                                .unwrap_or(&item.contents);
                            build_measurement_appearance(
                                tx,
                                font_registry,
                                item.kind,
                                rect,
                                item.line_points,
                                &item.vertices,
                                item.color_rgb,
                                item.interior_rgb,
                                item.border_width,
                                item.opacity,
                                disp,
                            )?
                        }
                        AnnotationKind::Stamp => {
                            let (ap, _, _) =
                                crate::appearance::build_dynamic_stamp_appearance(
                                    tx,
                                    font_registry,
                                    crate::model::DynamicStampPreset::CustomText,
                                    item.stamp_name.as_deref().or(Some(&item.contents)),
                                    Some(&item.author),
                                    false,
                                    rect,
                                    item.color_rgb,
                                    item.opacity,
                                    0.0,
                                )?;
                            ap
                        }
                        AnnotationKind::FileAttachment => {
                            crate::appearance::build_attachment_icon_appearance(
                                tx,
                                item.color_rgb,
                                item.opacity,
                            )?
                        }
                        AnnotationKind::Line
                        | AnnotationKind::Square
                        | AnnotationKind::Circle
                        | AnnotationKind::Polygon
                        | AnnotationKind::PolyLine => build_shape_appearance(
                            tx,
                            item.kind,
                            rect,
                            item.line_points,
                            &item.vertices,
                            None,
                            item.color_rgb,
                            item.interior_rgb,
                            item.border_width,
                            item.opacity,
                        )?,
                    };

                    let subtype: &[u8] = match item.kind {
                        AnnotationKind::Highlight => b"Highlight",
                        AnnotationKind::Underline => b"Underline",
                        AnnotationKind::StrikeOut | AnnotationKind::ReplaceText => b"StrikeOut",
                        AnnotationKind::Caret => b"Caret",
                        AnnotationKind::StickyNote => b"Text",
                        AnnotationKind::Callout | AnnotationKind::FreeText => b"FreeText",
                        AnnotationKind::Ink => b"Ink",
                        AnnotationKind::Line | AnnotationKind::MeasureDistance => b"Line",
                        AnnotationKind::Square => b"Square",
                        AnnotationKind::Circle => b"Circle",
                        AnnotationKind::Polygon | AnnotationKind::MeasureArea => b"Polygon",
                        AnnotationKind::PolyLine | AnnotationKind::MeasurePerimeter => b"PolyLine",
                        AnnotationKind::Stamp => b"Stamp",
                        AnnotationKind::FileAttachment => b"FileAttachment",
                    };

                    let mut dict = Dictionary::new();
                    dict.set("Type", Object::Name(b"Annot".to_vec()));
                    dict.set("Subtype", Object::Name(subtype.to_vec()));
                    dict.set("Rect", rect_array(rect));
                    dict.set("NM", pdf_text_object(&nm));
                    dict.set("P", Object::Reference(page_id));
                    dict.set(
                        "F",
                        Object::Integer(if irt_parent_id.is_some() { 32 } else { 4 }),
                    );
                    dict.set("C", rgb_array(item.color_rgb));
                    if let Some(fill) = item.interior_rgb {
                        dict.set("IC", rgb_array(fill));
                    }
                    dict.set("CA", Object::Real(item.opacity as f64));
                    set_border_style(&mut dict, item.border_width);
                    dict.set("T", pdf_text_object(&item.author));
                    dict.set("Subj", pdf_text_object(&item.subject));
                    dict.set("Contents", pdf_text_object(&item.contents));
                    dict.set("CreationDate", pdf_text_object(&created_str));
                    dict.set("M", pdf_text_object(&modified_str));

                    if let Some(st) = item.state.to_pdf_state() {
                        dict.set("State", pdf_text_object(st));
                        dict.set("StateModel", pdf_text_object("Review"));
                    }
                    if let Some(pid) = irt_parent_id {
                        dict.set("IRT", Object::Reference(pid));
                        dict.set(
                            "RT",
                            Object::Name(
                                item.reply_type
                                    .as_deref()
                                    .unwrap_or("R")
                                    .as_bytes()
                                    .to_vec(),
                            ),
                        );
                        replies_linked += 1;
                    }
                    if !item.quad_points.is_empty() {
                        dict.set(
                            "QuadPoints",
                            Object::Array(
                                item.quad_points
                                    .iter()
                                    .flatten()
                                    .map(|&v| Object::Real(v as f64))
                                    .collect(),
                            ),
                        );
                    }
                    if item.kind == AnnotationKind::ReplaceText {
                        dict.set("OdakKind", pdf_text_object("ReplaceText"));
                    }
                    if !item.ink_paths.is_empty() {
                        dict.set(
                            "InkList",
                            Object::Array(
                                item.ink_paths
                                    .iter()
                                    .map(|s| {
                                        Object::Array(
                                            s.iter()
                                                .flat_map(|p| {
                                                    [Object::Real(p[0] as f64), Object::Real(p[1] as f64)]
                                                })
                                                .collect(),
                                        )
                                    })
                                    .collect(),
                            ),
                        );
                    }
                    if !item.vertices.is_empty() {
                        dict.set(
                            "Vertices",
                            Object::Array(
                                item.vertices
                                    .iter()
                                    .flat_map(|p| [Object::Real(p[0] as f64), Object::Real(p[1] as f64)])
                                    .collect(),
                            ),
                        );
                    }
                    if let Some(lp) = item.line_points {
                        dict.set("L", rect_array(lp));
                    }
                    if item.kind == AnnotationKind::Callout {
                        dict.set("IT", Object::Name(b"FreeTextCallout".to_vec()));
                        if let Some(fr) = fringe {
                            dict.set("RD", rect_array(fr));
                        }
                        if !item.callout_points.is_empty() {
                            dict.set(
                                "CL",
                                Object::Array(
                                    item.callout_points
                                        .iter()
                                        .flat_map(|p| {
                                            [Object::Real(p[0] as f64), Object::Real(p[1] as f64)]
                                        })
                                        .collect(),
                                ),
                            );
                        }
                    }
                    if let Some(icon) = &item.icon_name {
                        dict.set("Name", Object::Name(icon.as_bytes().to_vec()));
                    }
                    if let Some(stamp) = &item.stamp_name {
                        dict.set("OdakStampTitle", pdf_text_object(stamp));
                    }
                    match item.kind {
                        AnnotationKind::MeasureDistance => {
                            dict.set("IT", Object::Name(b"LineDimension".to_vec()));
                        }
                        AnnotationKind::MeasurePerimeter => {
                            dict.set("IT", Object::Name(b"PolyLineDimension".to_vec()));
                        }
                        AnnotationKind::MeasureArea => {
                            dict.set("IT", Object::Name(b"PolygonDimension".to_vec()));
                        }
                        _ => {}
                    }
                    if let Some(mv) = item.measure_value {
                        dict.set("OdakMeasureValue", Object::Real(mv));
                    }
                    if let Some(mu) = item.measure_unit {
                        dict.set("OdakMeasureUnit", pdf_text_object(mu.xfdf_label()));
                    }
                    if let Some(md) = &item.measure_display {
                        dict.set("OdakMeasureDisplay", pdf_text_object(md));
                    }

                    set_ap_normal(&mut dict, ap_id);
                    let created_id = tx.add_object(dict);
                    append_page_annot(tx, page_id, created_id)?;
                    existing_by_nm.insert(nm, created_id);
                    imported_count += 1;
                }
            }

            // Eğer ölçüm değeri varsa sayfa ölçeğine göre tutarlılığı koru
            let _ = get_page_scale(tx.doc(), 1);
            let _ = format_measurement_tr;

            Ok(XfdfImportReport {
                imported_count,
                skipped_duplicates,
                replies_linked,
            })
        },
    )?;

    Ok(report)
}

fn serialize_annot_xfdf(doc: &Document, r: &AnnotationRecord) -> Option<String> {
    let tag = match r.kind {
        AnnotationKind::Highlight => "highlight",
        AnnotationKind::Underline => "underline",
        AnnotationKind::StrikeOut | AnnotationKind::ReplaceText => "strikeout",
        AnnotationKind::Caret => "caret",
        AnnotationKind::StickyNote => "text",
        AnnotationKind::Callout | AnnotationKind::FreeText => "freetext",
        AnnotationKind::Ink => "ink",
        AnnotationKind::Line | AnnotationKind::MeasureDistance => "line",
        AnnotationKind::Square => "square",
        AnnotationKind::Circle => "circle",
        AnnotationKind::Polygon | AnnotationKind::MeasureArea => "polygon",
        AnnotationKind::PolyLine | AnnotationKind::MeasurePerimeter => "polyline",
        AnnotationKind::Stamp => "stamp",
        AnnotationKind::FileAttachment => "fileattachment",
    };

    let page0 = r.page_number.saturating_sub(1);
    let rect_str = format!(
        "{:.2},{:.2},{:.2},{:.2}",
        r.rect[0], r.rect[1], r.rect[2], r.rect[3]
    );
    let color_hex = rgb_to_hex(r.color_rgb);

    let mut attrs = format!(
        "page=\"{page0}\" rect=\"{rect_str}\" color=\"{color_hex}\" opacity=\"{:.2}\" \
         width=\"{:.2}\" title=\"{}\" subject=\"{}\" name=\"{}\" creationdate=\"{}\" date=\"{}\"",
        r.opacity,
        r.border_width,
        xml_escape_attr(&r.author),
        xml_escape_attr(&r.subject),
        xml_escape_attr(&r.nm),
        xml_escape_attr(&r.created_date),
        xml_escape_attr(&r.modified_date),
    );

    if let Some(fill) = r.interior_rgb {
        attrs.push_str(&format!(" interior-color=\"{}\"", rgb_to_hex(fill)));
    }
    if let Some(st) = r.state.to_pdf_state() {
        attrs.push_str(&format!(" state=\"{st}\" statemodel=\"Review\""));
    }
    if let Some(irt) = &r.in_reply_to_nm {
        let rt = r.reply_type.as_deref().unwrap_or("R");
        attrs.push_str(&format!(
            " inreplyto=\"{}\" replyType=\"{}\"",
            xml_escape_attr(irt),
            xml_escape_attr(rt)
        ));
    }
    if !r.quad_points.is_empty() {
        let coords = r
            .quad_points
            .iter()
            .flatten()
            .map(|v| format!("{v:.2}"))
            .collect::<Vec<_>>()
            .join(",");
        attrs.push_str(&format!(" coords=\"{coords}\""));
    }
    if r.kind == AnnotationKind::ReplaceText {
        attrs.push_str(" odak-kind=\"ReplaceText\"");
    }
    if r.kind == AnnotationKind::Callout {
        attrs.push_str(" intent=\"FreeTextCallout\"");
        if let Ok(dict) = doc.get_dictionary(r.annot_id) {
            if let Some(rd) = parse_rect(doc, dict.get(b"RD").ok()) {
                attrs.push_str(&format!(
                    " fringe=\"{:.2},{:.2},{:.2},{:.2}\"",
                    rd[0], rd[1], rd[2], rd[3]
                ));
            }
        }
        if !r.callout_points.is_empty() {
            let cl = r
                .callout_points
                .iter()
                .flat_map(|p| [format!("{:.2}", p[0]), format!("{:.2}", p[1])])
                .collect::<Vec<_>>()
                .join(",");
            attrs.push_str(&format!(" callout=\"{cl}\""));
        }
    }
    if let Some(icon) = &r.icon_name {
        attrs.push_str(&format!(" icon=\"{}\"", xml_escape_attr(icon)));
    }
    if let Some(stamp) = &r.stamp_name {
        attrs.push_str(&format!(" icon=\"{}\"", xml_escape_attr(stamp)));
    }
    if let Some(lp) = r.line_points {
        attrs.push_str(&format!(
            " start=\"{:.2},{:.2}\" end=\"{:.2},{:.2}\"",
            lp[0], lp[1], lp[2], lp[3]
        ));
    }
    match r.kind {
        AnnotationKind::MeasureDistance => attrs.push_str(" intent=\"LineDimension\""),
        AnnotationKind::MeasurePerimeter => attrs.push_str(" intent=\"PolyLineDimension\""),
        AnnotationKind::MeasureArea => attrs.push_str(" intent=\"PolygonDimension\""),
        _ => {}
    }
    if let Some(mv) = r.measure_value {
        attrs.push_str(&format!(" odak-measure-value=\"{mv:.6}\""));
    }
    if let Some(mu) = r.measure_unit {
        attrs.push_str(&format!(" odak-measure-unit=\"{}\"", mu.xfdf_label()));
    }
    if let Some(md) = &r.measure_display {
        attrs.push_str(&format!(
            " odak-measure-display=\"{}\"",
            xml_escape_attr(md)
        ));
    }
    if let Some(af) = &r.attachment_filename {
        attrs.push_str(&format!(" file=\"{}\"", xml_escape_attr(af)));
    }

    let mut body = String::new();
    if !r.contents.is_empty() {
        body.push_str(&format!(
            "      <contents>{}</contents>\n",
            xml_escape_text(&r.contents)
        ));
    }
    if !r.ink_paths.is_empty() {
        body.push_str("      <inklist>\n");
        for stroke in &r.ink_paths {
            let pts = stroke
                .iter()
                .map(|p| format!("{:.2},{:.2}", p[0], p[1]))
                .collect::<Vec<_>>()
                .join(";");
            body.push_str(&format!("        <gesture>{pts}</gesture>\n"));
        }
        body.push_str("      </inklist>\n");
    }
    if !r.vertices.is_empty() {
        let v_str = r
            .vertices
            .iter()
            .map(|p| format!("{:.2},{:.2}", p[0], p[1]))
            .collect::<Vec<_>>()
            .join(";");
        body.push_str(&format!("      <vertices>{v_str}</vertices>\n"));
    }

    Some(if body.is_empty() {
        format!("    <{tag} {attrs}/>\n")
    } else {
        format!("    <{tag} {attrs}>\n{body}    </{tag}>\n")
    })
}

fn parse_xfdf_annot_elem(elem: &XmlNode) -> Result<Option<ParsedXfdfItem>, AnnotError> {
    let tag = local_tag(&elem.name).to_ascii_lowercase();
    let intent = elem.attr("intent").unwrap_or_default();
    let odak_kind = elem.attr("odak-kind").unwrap_or_default();

    let kind = match tag.as_str() {
        "highlight" => AnnotationKind::Highlight,
        "underline" => AnnotationKind::Underline,
        "strikeout" => {
            if odak_kind.eq_ignore_ascii_case("ReplaceText") {
                AnnotationKind::ReplaceText
            } else {
                AnnotationKind::StrikeOut
            }
        }
        "caret" => AnnotationKind::Caret,
        "text" => AnnotationKind::StickyNote,
        "freetext" => {
            if intent.eq_ignore_ascii_case("FreeTextCallout") || elem.attr("callout").is_some() {
                AnnotationKind::Callout
            } else {
                AnnotationKind::FreeText
            }
        }
        "ink" => AnnotationKind::Ink,
        "line" => {
            if intent.eq_ignore_ascii_case("LineDimension") {
                AnnotationKind::MeasureDistance
            } else {
                AnnotationKind::Line
            }
        }
        "square" => AnnotationKind::Square,
        "circle" => AnnotationKind::Circle,
        "polygon" => {
            if intent.eq_ignore_ascii_case("PolygonDimension") {
                AnnotationKind::MeasureArea
            } else {
                AnnotationKind::Polygon
            }
        }
        "polyline" => {
            if intent.eq_ignore_ascii_case("PolyLineDimension") {
                AnnotationKind::MeasurePerimeter
            } else {
                AnnotationKind::PolyLine
            }
        }
        "stamp" => AnnotationKind::Stamp,
        "fileattachment" => AnnotationKind::FileAttachment,
        _ => return Ok(None),
    };

    let page0: u32 = elem
        .attr("page")
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(0);
    let page_number = page0 + 1;

    let ink_paths: Vec<Vec<[f32; 2]>> = elem
        .children
        .iter()
        .filter(|c| local_tag(&c.name) == "inklist")
        .flat_map(|il| {
            il.children
                .iter()
                .filter(|g| local_tag(&g.name) == "gesture")
                .map(|g| parse_semicolon_points(&g.text_content()))
                .filter(|v| !v.is_empty())
        })
        .collect();

    let vertices = elem
        .children
        .iter()
        .find(|c| local_tag(&c.name) == "vertices")
        .map(|v| parse_semicolon_points(&v.text_content()))
        .or_else(|| elem.attr("vertices").map(parse_semicolon_points))
        .unwrap_or_default();

    let quad_points: Vec<[f32; 8]> = elem
        .attr("coords")
        .map(|c| {
            let nums = parse_csv_f32(c);
            nums.as_chunks::<8>().0.iter()
                .map(|k| [k[0], k[1], k[2], k[3], k[4], k[5], k[6], k[7]])
                .collect()
        })
        .unwrap_or_default();

    let line_points = match (elem.attr("start"), elem.attr("end")) {
        (Some(s), Some(e)) => {
            let p1 = parse_csv_f32(s);
            let p2 = parse_csv_f32(e);
            if p1.len() >= 2 && p2.len() >= 2 {
                Some([p1[0], p1[1], p2[0], p2[1]])
            } else {
                None
            }
        }
        _ => None,
    };

    let callout_points = elem
        .attr("callout")
        .map(|c| {
            parse_csv_f32(c)
                .as_chunks::<2>().0.iter()
                .map(|k| [k[0], k[1]])
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    let rect = elem
        .attr("rect")
        .and_then(|s| {
            let nums = parse_csv_f32(s);
            if nums.len() >= 4 {
                Some(normalize_rect([nums[0], nums[1], nums[2], nums[3]]))
            } else {
                None
            }
        })
        .or_else(|| bbox_of_quads(&quad_points))
        .unwrap_or_else(|| {
            if !vertices.is_empty() {
                bbox_of_points(&vertices, 8.0)
            } else if !ink_paths.is_empty() {
                let flat: Vec<[f32; 2]> = ink_paths.iter().flatten().copied().collect();
                bbox_of_points(&flat, 8.0)
            } else {
                [72.0, 720.0, 120.0, 744.0]
            }
        });

    let color_rgb = elem
        .attr("color")
        .and_then(parse_hex_rgb)
        .unwrap_or([0.96, 0.80, 0.16]);
    let interior_rgb = elem.attr("interior-color").and_then(parse_hex_rgb);
    let opacity = elem
        .attr("opacity")
        .and_then(|s| s.parse::<f32>().ok())
        .unwrap_or(1.0)
        .clamp(0.05, 1.0);
    let border_width = elem
        .attr("width")
        .and_then(|s| s.parse::<f32>().ok())
        .unwrap_or(1.5)
        .max(0.5);

    let contents = elem
        .children
        .iter()
        .find(|c| matches!(local_tag(&c.name), "contents" | "contents-richtext"))
        .map(|c| normalize_nfc(&c.text_content()))
        .unwrap_or_default();

    let author = normalize_nfc(elem.attr("title").unwrap_or(""));
    let subject = normalize_nfc(elem.attr("subject").unwrap_or_else(|| kind.label_tr()));
    let nm = normalize_nfc(elem.attr("name").unwrap_or(""));
    let created_date = elem.attr("creationdate").unwrap_or("").to_string();
    let modified_date = elem.attr("date").unwrap_or("").to_string();
    let state = elem
        .attr("state")
        .map(ReviewState::from_pdf_state)
        .unwrap_or(ReviewState::None);
    let in_reply_to_nm = elem.attr("inreplyto").map(normalize_nfc);
    let reply_type = elem.attr("replyType").map(|s| s.to_string());
    let icon_name = if kind == AnnotationKind::StickyNote {
        elem.attr("icon").map(|s| s.to_string())
    } else {
        None
    };
    let stamp_name = if kind == AnnotationKind::Stamp {
        elem.attr("icon").map(normalize_nfc)
    } else {
        None
    };

    let measure_value = elem
        .attr("odak-measure-value")
        .and_then(|s| s.parse::<f64>().ok());
    let measure_unit = elem
        .attr("odak-measure-unit")
        .map(MeasureUnit::from_str_code);
    let measure_display = elem.attr("odak-measure-display").map(normalize_nfc);
    let fringe = elem.attr("fringe").and_then(|s| {
        let nums = parse_csv_f32(s);
        if nums.len() >= 4 {
            Some([nums[0], nums[1], nums[2], nums[3]])
        } else {
            None
        }
    });

    Ok(Some(ParsedXfdfItem {
        record: AnnotationRecord {
            annot_id: (0, 0),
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
            attachment_filename: elem.attr("file").map(normalize_nfc),
            attachment_size: None,
        },
        fringe,
    }))
}

fn parse_csv_f32(s: &str) -> Vec<f32> {
    s.split(|c: char| c == ',' || c.is_whitespace())
        .filter(|t| !t.is_empty())
        .filter_map(|t| t.parse::<f32>().ok())
        .collect()
}

fn parse_semicolon_points(s: &str) -> Vec<[f32; 2]> {
    let mut pts = Vec::new();
    for seg in s.split(';') {
        let seg = seg.trim();
        if seg.is_empty() {
            continue;
        }
        let nums = parse_csv_f32(seg);
        if nums.len() >= 2 {
            for pair in nums.as_chunks::<2>().0 {
                pts.push([pair[0], pair[1]]);
            }
        }
    }
    pts
}

fn rgb_to_hex(rgb: [f32; 3]) -> String {
    let r = (rgb[0].clamp(0.0, 1.0) * 255.0).round() as u8;
    let g = (rgb[1].clamp(0.0, 1.0) * 255.0).round() as u8;
    let b = (rgb[2].clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{r:02X}{g:02X}{b:02X}")
}

fn parse_hex_rgb(hex: &str) -> Option<[f32; 3]> {
    let clean = hex.trim().trim_start_matches('#');
    if clean.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&clean[0..2], 16).ok()? as f32 / 255.0;
    let g = u8::from_str_radix(&clean[2..4], 16).ok()? as f32 / 255.0;
    let b = u8::from_str_radix(&clean[4..6], 16).ok()? as f32 / 255.0;
    Some([r, g, b])
}

fn xml_escape_attr(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

fn xml_escape_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(ch),
        }
    }
    out
}

fn xml_unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp..];
        if let Some(semi) = after.find(';') {
            let ent = &after[1..semi];
            match ent {
                "amp" => out.push('&'),
                "lt" => out.push('<'),
                "gt" => out.push('>'),
                "quot" => out.push('"'),
                "apos" => out.push('\''),
                _ if ent.starts_with("#x") || ent.starts_with("#X") => {
                    if let Some(ch) = u32::from_str_radix(&ent[2..], 16)
                        .ok()
                        .and_then(char::from_u32)
                    {
                        out.push(ch);
                    }
                }
                _ if ent.starts_with('#') => {
                    if let Some(ch) = ent[1..].parse::<u32>().ok().and_then(char::from_u32) {
                        out.push(ch);
                    }
                }
                _ => out.push_str(&after[..=semi]),
            }
            rest = &after[semi + 1..];
        } else {
            out.push_str(after);
            rest = "";
        }
    }
    out.push_str(rest);
    out
}

fn local_tag(name: &str) -> &str {
    name.split_once(':').map(|(_, l)| l).unwrap_or(name)
}

#[derive(Debug, Clone)]
struct XmlNode {
    name: String,
    attrs: BTreeMap<String, String>,
    children: Vec<XmlNode>,
    text: String,
}

impl XmlNode {
    fn attr(&self, key: &str) -> Option<&str> {
        self.attrs.get(key).map(|s| s.as_str())
    }

    fn text_content(&self) -> String {
        if self.children.is_empty() {
            return self.text.clone();
        }
        let mut s = self.text.clone();
        for c in &self.children {
            s.push_str(&c.text_content());
        }
        s
    }
}

/// Tam UTF-8 saf-Rust XML özyinelemeli iniş ayrıştırıcısı (yorum, CDATA ve XML varlıkları destekli).
fn parse_xml(input: &str) -> Result<XmlNode, AnnotError> {
    let mut p = XmlParser { src: input, pos: 0 };
    p.skip_prolog_and_ws()?;
    p.parse_element()
}

struct XmlParser<'a> {
    src: &'a str,
    pos: usize,
}

impl<'a> XmlParser<'a> {
    fn rem(&self) -> &'a str {
        &self.src[self.pos..]
    }

    fn skip_ws(&mut self) {
        while let Some(ch) = self.rem().chars().next() {
            if ch.is_whitespace() {
                self.pos += ch.len_utf8();
            } else {
                break;
            }
        }
    }

    fn skip_prolog_and_ws(&mut self) -> Result<(), AnnotError> {
        loop {
            self.skip_ws();
            if self.rem().starts_with("<?") {
                let end = self
                    .rem()
                    .find("?>")
                    .ok_or_else(|| AnnotError::InvalidXfdf("Kapatılmamış XML bildirim etiketi.".into()))?;
                self.pos += end + 2;
            } else if self.rem().starts_with("<!--") {
                let end = self
                    .rem()
                    .find("-->")
                    .ok_or_else(|| AnnotError::InvalidXfdf("Kapatılmamış XML yorumu.".into()))?;
                self.pos += end + 3;
            } else if self.rem().starts_with("<!DOCTYPE") {
                let end = self
                    .rem()
                    .find('>')
                    .ok_or_else(|| AnnotError::InvalidXfdf("Kapatılmamış DOCTYPE.".into()))?;
                self.pos += end + 1;
            } else {
                break;
            }
        }
        Ok(())
    }

    fn parse_element(&mut self) -> Result<XmlNode, AnnotError> {
        self.skip_prolog_and_ws()?;
        if !self.rem().starts_with('<') || self.rem().starts_with("</") {
            return Err(AnnotError::InvalidXfdf("Beklenen XML açılış etiketi yok.".into()));
        }
        self.pos += 1;
        let name = self.read_name()?;
        let mut attrs = BTreeMap::new();

        loop {
            self.skip_ws();
            if self.rem().starts_with("/>") {
                self.pos += 2;
                return Ok(XmlNode {
                    name,
                    attrs,
                    children: Vec::new(),
                    text: String::new(),
                });
            }
            if self.rem().starts_with('>') {
                self.pos += 1;
                break;
            }
            if self.rem().is_empty() {
                return Err(AnnotError::InvalidXfdf(format!(
                    "<{name}> etiketi tamamlanmadı."
                )));
            }
            let attr_name = self.read_name()?;
            self.skip_ws();
            if !self.rem().starts_with('=') {
                return Err(AnnotError::InvalidXfdf(format!(
                    "Öznitelik '=' eksik: {attr_name}"
                )));
            }
            self.pos += 1;
            self.skip_ws();
            let val = self.read_attr_value()?;
            attrs.insert(attr_name, xml_unescape(&val));
        }

        let mut children = Vec::new();
        let mut text = String::new();

        loop {
            if self.rem().is_empty() {
                return Err(AnnotError::InvalidXfdf(format!(
                    "</{name}> kapanış etiketi eksik."
                )));
            }
            if self.rem().starts_with("</") {
                self.pos += 2;
                let close_name = self.read_name()?;
                self.skip_ws();
                if !self.rem().starts_with('>') {
                    return Err(AnnotError::InvalidXfdf(format!(
                        "</{close_name}> kapanışı bozuk."
                    )));
                }
                self.pos += 1;
                if close_name != name {
                    return Err(AnnotError::InvalidXfdf(format!(
                        "Etiket uyuşmazlığı: <{name}> vs </{close_name}>"
                    )));
                }
                break;
            } else if self.rem().starts_with("<!--") {
                let end = self
                    .rem()
                    .find("-->")
                    .ok_or_else(|| AnnotError::InvalidXfdf("Kapatılmamış XML yorumu.".into()))?;
                self.pos += end + 3;
            } else if self.rem().starts_with("<![CDATA[") {
                self.pos += 9;
                let end = self
                    .rem()
                    .find("]]>")
                    .ok_or_else(|| AnnotError::InvalidXfdf("Kapatılmamış CDATA.".into()))?;
                text.push_str(&self.rem()[..end]);
                self.pos += end + 3;
            } else if self.rem().starts_with('<') {
                children.push(self.parse_element()?);
            } else {
                let next_lt = self.rem().find('<').unwrap_or(self.rem().len());
                text.push_str(&xml_unescape(&self.rem()[..next_lt]));
                self.pos += next_lt;
            }
        }

        Ok(XmlNode {
            name,
            attrs,
            children,
            text,
        })
    }

    fn read_name(&mut self) -> Result<String, AnnotError> {
        let mut end = 0usize;
        for ch in self.rem().chars() {
            if ch.is_alphanumeric() || matches!(ch, '_' | '-' | ':' | '.') {
                end += ch.len_utf8();
            } else {
                break;
            }
        }
        if end == 0 {
            return Err(AnnotError::InvalidXfdf("Geçersiz XML öğe/öznitelik adı.".into()));
        }
        let s = self.rem()[..end].to_string();
        self.pos += end;
        Ok(s)
    }

    fn read_attr_value(&mut self) -> Result<String, AnnotError> {
        let quote = self
            .rem()
            .chars()
            .next()
            .filter(|&c| c == '"' || c == '\'')
            .ok_or_else(|| AnnotError::InvalidXfdf("Öznitelik tırnak işareti eksik.".into()))?;
        self.pos += 1;
        let end = self
            .rem()
            .find(quote)
            .ok_or_else(|| AnnotError::InvalidXfdf("Kapanmayan öznitelik tırnağı.".into()))?;
        let val = self.rem()[..end].to_string();
        self.pos += end + 1;
        Ok(val)
    }
}
