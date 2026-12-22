use std::collections::{HashMap, HashSet};

use lopdf::content::{Content, Operation};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream};
use odak_core::{
    object_to_text, read_ocg_layers, DocumentTransaction, OcgLayer, PdfSession,
};
use odak_fonts::{
    collect_used_glyphs, embed_subset_font_in_tx, encode_shaped_line_to_tj, shape_text_tr,
    FontRegistry,
};
use odak_tr_locale::normalize_nfc;
use serde::{Deserialize, Serialize};

use crate::error::OptimizePreflightError;
use crate::pdf_util::{
    catalog_id, decode_stream_bytes, flate_compress, normalize_rect, parse_page_range,
    resolve_dict, resolve_matrix, resolve_obj, resolve_page_resources, resolve_rect,
    transform_point,
};

/// Düzleştirme (Flattening) seçenekleri.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlattenOptions {
    pub flatten_annotations: bool,
    pub flatten_stamps: bool,
    pub flatten_form_fields: bool,
    pub flatten_ocg_layers: bool,
    pub preserve_links: bool,
    pub page_range: Option<String>,
}

impl Default for FlattenOptions {
    fn default() -> Self {
        Self {
            flatten_annotations: true,
            flatten_stamps: true,
            flatten_form_fields: true,
            flatten_ocg_layers: true,
            preserve_links: true,
            page_range: None,
        }
    }
}

/// Düzleştirme sonrası ayrıntılı istatistik raporu.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlattenReport {
    pub pages_modified: u32,
    pub annotations_flattened: u32,
    pub stamps_flattened: u32,
    pub form_fields_flattened: u32,
    pub links_preserved: u32,
    pub ocg_layers_flattened: u32,
    pub acroform_removed: bool,
    pub ocproperties_removed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AnnotCategory {
    Link,
    Popup,
    Stamp,
    Widget,
    Markup,
}

/// Seçilen sayfalardaki açıklamaları, damgaları, form alanlarını ve/veya OCG katmanlarını
/// kalıcı olarak sayfa içeriğine dönüştürür (tek bir Undo adımı olarak geri alınabilir).
pub fn flatten_document(
    session: &mut PdfSession,
    font_registry: &FontRegistry,
    options: &FlattenOptions,
) -> Result<FlattenReport, OptimizePreflightError> {
    session.apply_mutation_with("Belgeyi Düzleştir (Kalıcı İçerik)", |tx| {
        flatten_in_tx(tx, font_registry, options)
    })
}

pub(crate) fn flatten_in_tx(
    tx: &mut DocumentTransaction<'_>,
    font_registry: &FontRegistry,
    options: &FlattenOptions,
) -> Result<FlattenReport, OptimizePreflightError> {
    let pages_map = tx.doc().get_pages();
    let total_pages = pages_map.len() as u32;
    let target_pages = parse_page_range(options.page_range.as_deref(), total_pages)?;
    let full_document = options.page_range.is_none() || target_pages.len() == total_pages as usize;

    let layers: Vec<OcgLayer> = if options.flatten_ocg_layers {
        read_ocg_layers(tx.doc())
    } else {
        Vec::new()
    };
    let mut all_ocg_ids: HashSet<ObjectId> = HashSet::new();
    let mut hidden_ocg_ids: HashSet<ObjectId> = HashSet::new();
    fn collect_layer_ids(
        list: &[OcgLayer],
        all_ids: &mut HashSet<ObjectId>,
        hidden_ids: &mut HashSet<ObjectId>,
    ) {
        for layer in list {
            all_ids.insert(layer.object_id);
            if !layer.visible {
                hidden_ids.insert(layer.object_id);
            }
            collect_layer_ids(&layer.children, all_ids, hidden_ids);
        }
    }
    collect_layer_ids(&layers, &mut all_ocg_ids, &mut hidden_ocg_ids);

    let mut report = FlattenReport {
        pages_modified: 0,
        annotations_flattened: 0,
        stamps_flattened: 0,
        form_fields_flattened: 0,
        links_preserved: 0,
        ocg_layers_flattened: 0,
        acroform_removed: false,
        ocproperties_removed: false,
    };

    let mut modified_pages: HashSet<u32> = HashSet::new();

    // 1. OCG Katman Düzleştirme
    if options.flatten_ocg_layers && !all_ocg_ids.is_empty() {
        let mut visited_forms = HashSet::new();
        for &page_num in &target_pages {
            let Some(&page_id) = pages_map.get(&page_num) else {
                continue;
            };
            if flatten_page_ocg_in_tx(
                tx,
                page_id,
                &all_ocg_ids,
                &hidden_ocg_ids,
                &mut visited_forms,
            )? {
                modified_pages.insert(page_num);
            }
        }
        report.ocg_layers_flattened = layers.len() as u32;
        if full_document {
            let root_id = catalog_id(tx.doc())?;
            if let Ok(obj) = tx.get_object_mut(root_id) {
                if let Ok(catalog) = obj.as_dict_mut() {
                    if catalog.remove(b"OCProperties").is_some() {
                        report.ocproperties_removed = true;
                    }
                }
            }
        }
    }

    // 2. Açıklama, Damga ve Form Alanı Düzleştirme
    if options.flatten_annotations || options.flatten_stamps || options.flatten_form_fields {
        for &page_num in &target_pages {
            let Some(&page_id) = pages_map.get(&page_num) else {
                continue;
            };
            let page_changed = flatten_page_annotations_in_tx(
                tx,
                font_registry,
                page_id,
                options,
                &mut report,
            )?;
            if page_changed {
                modified_pages.insert(page_num);
            }
        }
    }

    // 3. Hiç etkileşimli form pencere öğesi kalmadıysa /Catalog /AcroForm kaldırılır
    if options.flatten_form_fields {
        let widgets_remaining = count_remaining_widgets(tx.doc());
        if widgets_remaining == 0 {
            let root_id = catalog_id(tx.doc())?;
            let has_acro = tx
                .doc()
                .get_dictionary(root_id)
                .map(|d| d.has(b"AcroForm"))
                .unwrap_or(false);
            if has_acro {
                if let Ok(obj) = tx.get_object_mut(root_id) {
                    if let Ok(catalog) = obj.as_dict_mut() {
                        catalog.remove(b"AcroForm");
                        report.acroform_removed = true;
                    }
                }
            }
        }
    }

    report.pages_modified = modified_pages.len() as u32;
    Ok(report)
}

fn count_remaining_widgets(doc: &Document) -> usize {
    let mut count = 0usize;
    for page_id in doc.get_pages().values().copied() {
        let Ok(page) = doc.get_dictionary(page_id) else {
            continue;
        };
        let Ok(annots_obj) = page.get(b"Annots") else {
            continue;
        };
        let Ok(annots) = resolve_obj(doc, annots_obj).and_then(|o| Ok(o.as_array()?)) else {
            continue;
        };
        for item in annots {
            if let Ok(dict) = resolve_dict(doc, item) {
                if dict.get(b"Subtype").and_then(|o| o.as_name()).ok() == Some(b"Widget") {
                    count += 1;
                }
            }
        }
    }
    count
}

fn classify_annot(dict: &Dictionary) -> AnnotCategory {
    match dict.get(b"Subtype").and_then(|o| o.as_name()).ok() {
        Some(b"Link") => AnnotCategory::Link,
        Some(b"Popup") => AnnotCategory::Popup,
        Some(b"Stamp") => AnnotCategory::Stamp,
        Some(b"Widget") => AnnotCategory::Widget,
        _ => AnnotCategory::Markup,
    }
}

fn should_flatten_category(cat: AnnotCategory, options: &FlattenOptions) -> bool {
    match cat {
        AnnotCategory::Link => !options.preserve_links,
        AnnotCategory::Popup => options.flatten_annotations,
        AnnotCategory::Stamp => options.flatten_stamps,
        AnnotCategory::Widget => options.flatten_form_fields,
        AnnotCategory::Markup => options.flatten_annotations,
    }
}

fn read_inherited_field_attr<'a>(
    doc: &'a Document,
    dict: &'a Dictionary,
    key: &[u8],
) -> Option<&'a Object> {
    if let Ok(val) = dict.get(key) {
        return Some(val);
    }
    let mut cur_parent = dict.get(b"Parent").and_then(|o| o.as_reference()).ok();
    for _ in 0..4 {
        let pid = cur_parent?;
        let pdict = doc.get_dictionary(pid).ok()?;
        if let Ok(val) = pdict.get(key) {
            return Some(val);
        }
        cur_parent = pdict.get(b"Parent").and_then(|o| o.as_reference()).ok();
    }
    None
}

fn ensure_ap_form_id_in_tx(
    tx: &mut DocumentTransaction<'_>,
    font_registry: &FontRegistry,
    annot_dict: &Dictionary,
    category: AnnotCategory,
    rect: [f64; 4],
) -> Result<Option<ObjectId>, OptimizePreflightError> {
    let w = (rect[2] - rect[0]).max(1.0);
    let h = (rect[3] - rect[1]).max(1.0);

    if let Ok(ap_obj) = annot_dict.get(b"AP") {
        if let Ok(ap_dict) = resolve_dict(tx.doc(), ap_obj).cloned() {
            if let Ok(n_obj) = ap_dict.get(b"N") {
                match n_obj {
                    Object::Reference(ap_id) => {
                        match tx.doc().get_object(*ap_id) {
                            Ok(Object::Stream(_)) => return Ok(Some(*ap_id)),
                            Ok(Object::Dictionary(states)) => {
                                let state_key = annot_dict
                                    .get(b"AS")
                                    .or_else(|_| annot_dict.get(b"V"))
                                    .and_then(|o| o.as_name())
                                    .unwrap_or(b"Off");
                                if let Ok(Object::Reference(sid)) = states.get(state_key) {
                                    return Ok(Some(*sid));
                                }
                                // İlk geçerli durumu veya Off olmayan durumu kontrol et
                                if state_key != b"Off" {
                                    for (k, v) in states.iter() {
                                        if k != b"Off" {
                                            if let Ok(sid) = v.as_reference() {
                                                return Ok(Some(sid));
                                            }
                                        }
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                    Object::Dictionary(states) => {
                        let state_key = annot_dict
                            .get(b"AS")
                            .or_else(|_| annot_dict.get(b"V"))
                            .and_then(|o| o.as_name())
                            .unwrap_or(b"Off");
                        if let Ok(Object::Reference(sid)) = states.get(state_key) {
                            return Ok(Some(*sid));
                        }
                    }
                    Object::Stream(inline_stream) => {
                        let id = tx.add_object(inline_stream.clone());
                        return Ok(Some(id));
                    }
                    _ => {}
                }
            }
        }
    }

    // /AP /N eksikse (örneğin temel PDF form widget'ları veya harici damgalar) Türkçe Unicode destekli sentetik Form XObject üret
    match category {
        AnnotCategory::Widget => {
            synthesize_widget_ap_in_tx(tx, font_registry, annot_dict, w as f32, h as f32)
        }
        AnnotCategory::Stamp => {
            let label = annot_dict
                .get(b"Contents")
                .or_else(|_| annot_dict.get(b"Name"))
                .ok()
                .and_then(object_to_text)
                .unwrap_or_else(|| "Damga".to_string());
            synthesize_label_box_ap_in_tx(
                tx,
                font_registry,
                &label,
                w as f32,
                h as f32,
                [0.14, 0.36, 0.72],
                [0.95, 0.97, 1.0],
            )
        }
        AnnotCategory::Markup => {
            let subtype = annot_dict.get(b"Subtype").and_then(|o| o.as_name()).ok();
            if subtype == Some(b"FreeText") {
                let text = annot_dict
                    .get(b"Contents")
                    .ok()
                    .and_then(object_to_text)
                    .unwrap_or_default();
                synthesize_label_box_ap_in_tx(
                    tx,
                    font_registry,
                    &text,
                    w as f32,
                    h as f32,
                    [0.2, 0.2, 0.2],
                    [1.0, 0.99, 0.88],
                )
            } else {
                Ok(None)
            }
        }
        AnnotCategory::Link | AnnotCategory::Popup => Ok(None),
    }
}

fn synthesize_widget_ap_in_tx(
    tx: &mut DocumentTransaction<'_>,
    font_registry: &FontRegistry,
    annot_dict: &Dictionary,
    w: f32,
    h: f32,
) -> Result<Option<ObjectId>, OptimizePreflightError> {
    let ft = read_inherited_field_attr(tx.doc(), annot_dict, b"FT")
        .and_then(|o| o.as_name().ok())
        .unwrap_or(b"Tx");

    if ft == b"Btn" {
        let state_name = annot_dict
            .get(b"AS")
            .ok()
            .or_else(|| read_inherited_field_attr(tx.doc(), annot_dict, b"V"))
            .and_then(|o| o.as_name().ok())
            .unwrap_or(b"Off");
        let checked = state_name != b"Off";

        let mut ops = vec![
            Operation::new("q", vec![]),
            Operation::new("rg", vec![Object::Real(1.0), Object::Real(1.0), Object::Real(1.0)]),
            Operation::new("RG", vec![Object::Real(0.22), Object::Real(0.26), Object::Real(0.32)]),
            Operation::new("w", vec![Object::Real(1.0)]),
            Operation::new(
                "re",
                vec![
                    Object::Real(0.5),
                    Object::Real(0.5),
                    Object::Real((w - 1.0).max(2.0) as f64),
                    Object::Real((h - 1.0).max(2.0) as f64),
                ],
            ),
            Operation::new("B", vec![]),
        ];

        if checked {
            ops.push(Operation::new("RG", vec![Object::Real(0.1), Object::Real(0.35), Object::Real(0.75)]));
            ops.push(Operation::new("w", vec![Object::Real((w.min(h) * 0.14).clamp(1.2, 3.0) as f64)]));
            ops.push(Operation::new("m", vec![Object::Real((w * 0.22) as f64), Object::Real((h * 0.48) as f64)]));
            ops.push(Operation::new("l", vec![Object::Real((w * 0.42) as f64), Object::Real((h * 0.24) as f64)]));
            ops.push(Operation::new("l", vec![Object::Real((w * 0.78) as f64), Object::Real((h * 0.76) as f64)]));
            ops.push(Operation::new("S", vec![]));
        }
        ops.push(Operation::new("Q", vec![]));

        let ap_id = build_simple_form_xobject_in_tx(tx, w, h, &ops, Dictionary::new())?;
        return Ok(Some(ap_id));
    }

    let text = read_inherited_field_attr(tx.doc(), annot_dict, b"V")
        .and_then(object_to_text)
        .unwrap_or_default();

    synthesize_label_box_ap_in_tx(
        tx,
        font_registry,
        &text,
        w,
        h,
        [0.12, 0.14, 0.18],
        [0.97, 0.98, 0.99],
    )
}

fn synthesize_label_box_ap_in_tx(
    tx: &mut DocumentTransaction<'_>,
    font_registry: &FontRegistry,
    raw_text: &str,
    w: f32,
    h: f32,
    stroke_and_text_rgb: [f32; 3],
    fill_rgb: [f32; 3],
) -> Result<Option<ObjectId>, OptimizePreflightError> {
    let clean = normalize_nfc(raw_text);
    let mut ops = Vec::new();
    let mut resources = Dictionary::new();

    ops.push(Operation::new("q", vec![]));
    ops.push(Operation::new(
        "rg",
        vec![
            Object::Real(fill_rgb[0] as f64),
            Object::Real(fill_rgb[1] as f64),
            Object::Real(fill_rgb[2] as f64),
        ],
    ));
    ops.push(Operation::new(
        "RG",
        vec![
            Object::Real(stroke_and_text_rgb[0] as f64),
            Object::Real(stroke_and_text_rgb[1] as f64),
            Object::Real(stroke_and_text_rgb[2] as f64),
        ],
    ));
    ops.push(Operation::new("w", vec![Object::Real(0.9)]));
    ops.push(Operation::new(
        "re",
        vec![
            Object::Real(0.45),
            Object::Real(0.45),
            Object::Real((w - 0.9).max(2.0) as f64),
            Object::Real((h - 0.9).max(2.0) as f64),
        ],
    ));
    ops.push(Operation::new("B", vec![]));

    if !clean.is_empty() {
        let font_size = (h * 0.56).clamp(7.5, 13.0);
        let resolved = font_registry
            .resolve_for_text("Liberation Sans", false, false, &clean)
            .map_err(|e| OptimizePreflightError::Font(e.to_string()))?;
        let shaped = shape_text_tr(&resolved.ttf_bytes, resolved.face_index, &clean, font_size)
            .map_err(|e| OptimizePreflightError::Font(e.to_string()))?;
        let glyphs = collect_used_glyphs(std::slice::from_ref(&shaped));
        let font_handle = embed_subset_font_in_tx(tx, &resolved, &glyphs, "F1".to_string())
            .map_err(|e| OptimizePreflightError::Font(e.to_string()))?;

        ops.push(Operation::new(
            "rg",
            vec![
                Object::Real(stroke_and_text_rgb[0] as f64),
                Object::Real(stroke_and_text_rgb[1] as f64),
                Object::Real(stroke_and_text_rgb[2] as f64),
            ],
        ));
        ops.push(Operation::new("BT", vec![]));
        ops.push(Operation::new(
            "Tf",
            vec![Object::Name(b"F1".to_vec()), Object::Real(font_size as f64)],
        ));
        ops.push(Operation::new(
            "Tm",
            vec![
                Object::Real(1.0),
                Object::Real(0.0),
                Object::Real(0.0),
                Object::Real(1.0),
                Object::Real(4.0),
                Object::Real(((h - font_size) * 0.45).max(2.0) as f64),
            ],
        ));
        ops.push(Operation::new(
            "TJ",
            vec![encode_shaped_line_to_tj(&shaped, &font_handle)],
        ));
        ops.push(Operation::new("ET", vec![]));

        let mut font_map = Dictionary::new();
        font_map.set("F1", Object::Reference(font_handle.font_obj_id));
        resources.set("Font", Object::Dictionary(font_map));
    }

    ops.push(Operation::new("Q", vec![]));
    let id = build_simple_form_xobject_in_tx(tx, w, h, &ops, resources)?;
    Ok(Some(id))
}

fn build_simple_form_xobject_in_tx(
    tx: &mut DocumentTransaction<'_>,
    w: f32,
    h: f32,
    ops: &[Operation],
    resources: Dictionary,
) -> Result<ObjectId, OptimizePreflightError> {
    let raw = Content {
        operations: ops.to_vec(),
    }
    .encode()
    .map_err(|e| OptimizePreflightError::StandardConversion(format!("Form akışı hatası: {e}")))?;
    let compressed = flate_compress(&raw)?;
    let mut dict = Dictionary::new();
    dict.set("Type", Object::Name(b"XObject".to_vec()));
    dict.set("Subtype", Object::Name(b"Form".to_vec()));
    dict.set("FormType", Object::Integer(1));
    dict.set(
        "BBox",
        Object::Array(vec![
            Object::Real(0.0),
            Object::Real(0.0),
            Object::Real(w.max(1.0) as f64),
            Object::Real(h.max(1.0) as f64),
        ]),
    );
    dict.set("Resources", Object::Dictionary(resources));
    dict.set("Filter", Object::Name(b"FlateDecode".to_vec()));
    Ok(tx.add_object(Stream::new(dict, compressed)))
}

fn flatten_page_annotations_in_tx(
    tx: &mut DocumentTransaction<'_>,
    font_registry: &FontRegistry,
    page_id: ObjectId,
    options: &FlattenOptions,
    report: &mut FlattenReport,
) -> Result<bool, OptimizePreflightError> {
    let (annots_raw, annots_indirect_id) = {
        let page = tx.doc().get_dictionary(page_id)?;
        let Ok(annots_obj) = page.get(b"Annots") else {
            return Ok(false);
        };
        let indirect = annots_obj.as_reference().ok();
        let arr = resolve_obj(tx.doc(), annots_obj)
            .and_then(|o| Ok(o.as_array()?.clone()))
            .unwrap_or_default();
        (arr, indirect)
    };

    if annots_raw.is_empty() {
        return Ok(false);
    }

    // Birinci geçiş: düzleştirilecek üst açıklama kimliklerini bul (Popup eşleştirmesi için)
    let mut flattened_parent_ids: HashSet<ObjectId> = HashSet::new();
    for item in &annots_raw {
        let Ok(annot_id) = item.as_reference() else {
            continue;
        };
        let Ok(dict) = tx.doc().get_dictionary(annot_id) else {
            continue;
        };
        let cat = classify_annot(dict);
        if cat != AnnotCategory::Popup && should_flatten_category(cat, options) {
            flattened_parent_ids.insert(annot_id);
        }
    }

    let mut kept_annots: Vec<Object> = Vec::new();
    let mut draw_xobjects: Vec<(ObjectId, [f64; 4])> = Vec::new();
    let mut removed_annot_ids: Vec<ObjectId> = Vec::new();
    let mut any_flattened = false;

    for item in &annots_raw {
        let Ok(dict) = resolve_dict(tx.doc(), item).cloned() else {
            kept_annots.push(item.clone());
            continue;
        };
        let cat = classify_annot(&dict);

        if cat == AnnotCategory::Popup {
            let parent_flattened = dict
                .get(b"Parent")
                .and_then(|o| o.as_reference())
                .map(|pid| flattened_parent_ids.contains(&pid))
                .unwrap_or(false);
            if parent_flattened || options.flatten_annotations {
                any_flattened = true;
                if let Ok(aid) = item.as_reference() {
                    removed_annot_ids.push(aid);
                }
            } else {
                kept_annots.push(item.clone());
            }
            continue;
        }

        if !should_flatten_category(cat, options) {
            if cat == AnnotCategory::Link {
                report.links_preserved += 1;
            }
            kept_annots.push(item.clone());
            continue;
        }

        any_flattened = true;
        match cat {
            AnnotCategory::Stamp => report.stamps_flattened += 1,
            AnnotCategory::Widget => report.form_fields_flattened += 1,
            AnnotCategory::Link | AnnotCategory::Markup => report.annotations_flattened += 1,
            AnnotCategory::Popup => {}
        }

        let hidden = (dict
            .get(b"F")
            .and_then(|o| o.as_i64())
            .unwrap_or(0)
            & 2)
            != 0;
        if !hidden {
            if let Some(raw_rect) = dict.get(b"Rect").ok().and_then(|o| resolve_rect(tx.doc(), o))
            {
                let rect = normalize_rect(raw_rect);
                if let Some(ap_id) = ensure_ap_form_id_in_tx(tx, font_registry, &dict, cat, rect)?
                {
                    draw_xobjects.push((ap_id, rect));
                }
            }
        }

        if let Ok(aid) = item.as_reference() {
            removed_annot_ids.push(aid);
        }
    }

    if !any_flattened {
        return Ok(false);
    }

    // Düzleştirilmiş XObject çizim komutlarını sayfa akışına ekle
    if !draw_xobjects.is_empty() {
        let mut xobj_bindings: Vec<(String, ObjectId, [f64; 4])> = Vec::new();
        let existing_xobj_names = existing_page_xobject_names(tx.doc(), page_id);
        let mut counter = 1u32;
        for (ap_id, rect) in draw_xobjects {
            loop {
                let candidate = format!("FlatAp_{counter}");
                counter += 1;
                if !existing_xobj_names.contains(candidate.as_bytes()) {
                    xobj_bindings.push((candidate, ap_id, rect));
                    break;
                }
            }
        }

        // Page /Resources /XObject güncelle
        bind_xobjects_to_page_in_tx(tx, page_id, &xobj_bindings)?;

        // Çizim operatörlerini oluştur
        let mut ops: Vec<Operation> = Vec::new();
        for (name, ap_id, rect) in &xobj_bindings {
            let (bbox, matrix) = match tx.doc().get_object(*ap_id) {
                Ok(Object::Stream(s)) => {
                    let bbox = s
                        .dict
                        .get(b"BBox")
                        .ok()
                        .and_then(|o| resolve_rect(tx.doc(), o))
                        .unwrap_or([0.0, 0.0, rect[2] - rect[0], rect[3] - rect[1]]);
                    let m = s
                        .dict
                        .get(b"Matrix")
                        .map(|o| resolve_matrix(tx.doc(), o))
                        .unwrap_or([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
                    (bbox, m)
                }
                _ => ([0.0, 0.0, rect[2] - rect[0], rect[3] - rect[1]], [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]),
            };

            let corners = [
                transform_point(matrix, bbox[0], bbox[1]),
                transform_point(matrix, bbox[2], bbox[1]),
                transform_point(matrix, bbox[0], bbox[3]),
                transform_point(matrix, bbox[2], bbox[3]),
            ];
            let ap_min_x = corners.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min);
            let ap_max_x = corners.iter().map(|p| p[0]).fold(f64::NEG_INFINITY, f64::max);
            let ap_min_y = corners.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min);
            let ap_max_y = corners.iter().map(|p| p[1]).fold(f64::NEG_INFINITY, f64::max);

            let ap_w = (ap_max_x - ap_min_x).max(0.01);
            let ap_h = (ap_max_y - ap_min_y).max(0.01);
            let rw = (rect[2] - rect[0]).max(0.5);
            let rh = (rect[3] - rect[1]).max(0.5);
            let sx = rw / ap_w;
            let sy = rh / ap_h;
            let trans_x = rect[0] - ap_min_x * sx;
            let trans_y = rect[1] - ap_min_y * sy;

            ops.push(Operation::new("q", vec![]));
            ops.push(Operation::new(
                "cm",
                vec![
                    Object::Real(sx),
                    Object::Real(0.0),
                    Object::Real(0.0),
                    Object::Real(sy),
                    Object::Real(trans_x),
                    Object::Real(trans_y),
                ],
            ));
            ops.push(Operation::new(
                "Do",
                vec![Object::Name(name.as_bytes().to_vec())],
            ));
            ops.push(Operation::new("Q", vec![]));
        }

        append_wrapped_ops_to_page_in_tx(tx, page_id, &ops)?;
    }

    // /Annots listesini güncelle veya boşsa kaldır
    if kept_annots.is_empty() {
        if let Ok(page_obj) = tx.get_object_mut(page_id) {
            if let Ok(page_dict) = page_obj.as_dict_mut() {
                page_dict.remove(b"Annots");
            }
        }
        if let Some(arr_id) = annots_indirect_id {
            tx.remove_object(arr_id);
        }
    } else if let Some(arr_id) = annots_indirect_id {
        tx.set_object(arr_id, Object::Array(kept_annots));
    } else if let Ok(page_obj) = tx.get_object_mut(page_id) {
        if let Ok(page_dict) = page_obj.as_dict_mut() {
            page_dict.set("Annots", Object::Array(kept_annots));
        }
    }

    // Eski açıklama sözlüklerini kaldır (oluşturulan /AP /N Form XObject nesneleri korunur)
    for rid in removed_annot_ids {
        tx.remove_object(rid);
    }

    Ok(true)
}

fn existing_page_xobject_names(doc: &Document, page_id: ObjectId) -> HashSet<Vec<u8>> {
    let mut set = HashSet::new();
    let Some(res) = resolve_page_resources(doc, page_id) else {
        return set;
    };
    if let Ok(xobj) = res.get(b"XObject") {
        if let Ok(dict) = resolve_dict(doc, xobj) {
            for (k, _) in dict.iter() {
                set.insert(k.clone());
            }
        }
    }
    set
}

fn bind_xobjects_to_page_in_tx(
    tx: &mut DocumentTransaction<'_>,
    page_id: ObjectId,
    bindings: &[(String, ObjectId, [f64; 4])],
) -> Result<(), OptimizePreflightError> {
    let mut res_dict = resolve_page_resources(tx.doc(), page_id).unwrap_or_default();
    let mut xobj_dict = match res_dict.get(b"XObject") {
        Ok(obj) => resolve_dict(tx.doc(), obj).cloned().unwrap_or_default(),
        Err(_) => Dictionary::new(),
    };
    for (name, id, _) in bindings {
        xobj_dict.set(name.as_bytes().to_vec(), Object::Reference(*id));
    }
    res_dict.set("XObject", Object::Dictionary(xobj_dict));

    let new_res_id = tx.add_object(Object::Dictionary(res_dict));
    if let Ok(obj) = tx.get_object_mut(page_id) {
        if let Ok(page_dict) = obj.as_dict_mut() {
            page_dict.set("Resources", Object::Reference(new_res_id));
        }
    }
    Ok(())
}

fn append_wrapped_ops_to_page_in_tx(
    tx: &mut DocumentTransaction<'_>,
    page_id: ObjectId,
    ops: &[Operation],
) -> Result<(), OptimizePreflightError> {
    let prefix_id = tx.add_object(Stream::new(Dictionary::new(), b"q\n".to_vec()));
    let suffix_body = Content {
        operations: ops.to_vec(),
    }
    .encode()
    .map_err(|e| OptimizePreflightError::StandardConversion(format!("Sayfa akışı hatası: {e}")))?;

    let mut full_suffix = Vec::with_capacity(2 + suffix_body.len());
    full_suffix.extend_from_slice(b"Q\n");
    full_suffix.extend_from_slice(&suffix_body);

    let compressed = flate_compress(&full_suffix)?;
    let mut suffix_dict = Dictionary::new();
    suffix_dict.set("Filter", Object::Name(b"FlateDecode".to_vec()));
    let suffix_id = tx.add_object(Stream::new(suffix_dict, compressed));

    let existing_contents: Vec<Object> = {
        let page = tx.doc().get_dictionary(page_id)?;
        match page.get(b"Contents") {
            Ok(Object::Reference(id)) => vec![Object::Reference(*id)],
            Ok(Object::Array(arr)) => arr.clone(),
            _ => Vec::new(),
        }
    };

    let mut new_contents = Vec::with_capacity(existing_contents.len() + 2);
    if !existing_contents.is_empty() {
        new_contents.push(Object::Reference(prefix_id));
        new_contents.extend(existing_contents);
        new_contents.push(Object::Reference(suffix_id));
    } else {
        new_contents.push(Object::Reference(suffix_id));
    }

    if let Ok(obj) = tx.get_object_mut(page_id) {
        if let Ok(page_dict) = obj.as_dict_mut() {
            page_dict.set("Contents", Object::Array(new_contents));
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Copy)]
struct OcMarkEntry {
    is_oc: bool,
    hidden: bool,
}

fn flatten_page_ocg_in_tx(
    tx: &mut DocumentTransaction<'_>,
    page_id: ObjectId,
    all_ocg_ids: &HashSet<ObjectId>,
    hidden_ocg_ids: &HashSet<ObjectId>,
    visited_forms: &mut HashSet<ObjectId>,
) -> Result<bool, OptimizePreflightError> {
    let mut changed = false;
    let res_dict = resolve_page_resources(tx.doc(), page_id).unwrap_or_default();
    let oc_map = build_properties_oc_map(tx.doc(), &res_dict, all_ocg_ids);

    // Önce sayfa içeriğindeki Form XObject nesnelerini de kontrol et
    if let Ok(xobj_obj) = res_dict.get(b"XObject") {
        if let Ok(xobj_map) = resolve_dict(tx.doc(), xobj_obj).cloned() {
            for (_, v) in xobj_map.iter() {
                if let Ok(fid) = v.as_reference() {
                    if visited_forms.insert(fid) {
                        if let Ok(Object::Stream(form)) = tx.doc().get_object(fid) {
                            if form.dict.get(b"Subtype").and_then(|o| o.as_name()).ok()
                                == Some(b"Form")
                            {
                                let f_res = form
                                    .dict
                                    .get(b"Resources")
                                    .ok()
                                    .and_then(|o| resolve_dict(tx.doc(), o).ok())
                                    .cloned()
                                    .unwrap_or_else(|| res_dict.clone());
                                let f_oc_map =
                                    build_properties_oc_map(tx.doc(), &f_res, all_ocg_ids);
                                let raw = decode_stream_bytes(form)?;
                                if let Ok(content) = Content::decode(&raw) {
                                    let (new_ops, ops_changed) = strip_oc_marked_content(
                                        &content.operations,
                                        &f_oc_map,
                                        hidden_ocg_ids,
                                    );
                                    if ops_changed {
                                        let encoded = Content {
                                            operations: new_ops,
                                        }
                                        .encode()
                                        .map_err(|e| {
                                            OptimizePreflightError::StandardConversion(format!(
                                                "Form akışı kodlanamadı: {e}"
                                            ))
                                        })?;
                                        let compressed = flate_compress(&encoded)?;
                                        let mut new_dict = form.dict.clone();
                                        new_dict
                                            .set("Filter", Object::Name(b"FlateDecode".to_vec()));
                                        new_dict.remove(b"DecodeParms");
                                        tx.set_object(fid, Stream::new(new_dict, compressed));
                                        changed = true;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // Sayfanın kendi içerik akışlarını düzleştir
    let raw = tx.doc().get_page_content(page_id);
    if !raw.is_empty() {
        if let Ok(content) = Content::decode(&raw) {
            let (new_ops, ops_changed) =
                strip_oc_marked_content(&content.operations, &oc_map, hidden_ocg_ids);
            if ops_changed || !oc_map.is_empty() {
                let encoded = Content {
                    operations: new_ops,
                }
                .encode()
                .map_err(|e| {
                    OptimizePreflightError::StandardConversion(format!(
                        "Sayfa OCG akışı kodlanamadı: {e}"
                    ))
                })?;
                let compressed = flate_compress(&encoded)?;
                let mut stream_dict = Dictionary::new();
                stream_dict.set("Filter", Object::Name(b"FlateDecode".to_vec()));
                let new_stream_id = tx.add_object(Stream::new(stream_dict, compressed));
                if let Ok(page_obj) = tx.get_object_mut(page_id) {
                    if let Ok(page_dict) = page_obj.as_dict_mut() {
                        page_dict.set("Contents", Object::Reference(new_stream_id));
                    }
                }
                changed = true;
            }
        }
    }

    // Sayfa /Resources /Properties içerisinden OCG referanslarını temizle
    if !oc_map.is_empty() {
        remove_oc_properties_from_page_in_tx(tx, page_id, &oc_map)?;
        changed = true;
    }

    Ok(changed)
}

fn build_properties_oc_map(
    doc: &Document,
    res_dict: &Dictionary,
    all_ocg_ids: &HashSet<ObjectId>,
) -> HashMap<Vec<u8>, ObjectId> {
    let mut map = HashMap::new();
    let Ok(props_obj) = res_dict.get(b"Properties") else {
        return map;
    };
    let Ok(props) = resolve_dict(doc, props_obj) else {
        return map;
    };
    for (k, v) in props.iter() {
        if let Ok(oid) = v.as_reference() {
            if all_ocg_ids.contains(&oid) {
                map.insert(k.clone(), oid);
            } else if let Ok(dict) = doc.get_dictionary(oid) {
                if dict.get(b"Type").and_then(|o| o.as_name()).ok() == Some(b"OCG") {
                    map.insert(k.clone(), oid);
                } else if let Some(ocg_ref) = resolve_ocmd_single_ocg(dict) {
                    map.insert(k.clone(), ocg_ref);
                }
            }
        }
    }
    map
}

fn resolve_ocmd_single_ocg(dict: &Dictionary) -> Option<ObjectId> {
    if dict.get(b"Type").and_then(|o| o.as_name()).ok() != Some(b"OCMD") {
        return None;
    }
    if let Ok(oid) = dict.get(b"OCGs").and_then(|o| o.as_reference()) {
        return Some(oid);
    }
    if let Ok(arr) = dict.get(b"OCGs").and_then(|o| o.as_array()) {
        return arr.first().and_then(|o| o.as_reference().ok());
    }
    None
}

fn strip_oc_marked_content(
    ops: &[Operation],
    oc_map: &HashMap<Vec<u8>, ObjectId>,
    hidden_ocg_ids: &HashSet<ObjectId>,
) -> (Vec<Operation>, bool) {
    let mut out = Vec::with_capacity(ops.len());
    let mut stack: Vec<OcMarkEntry> = Vec::new();
    let mut hidden_depth = 0usize;
    let mut changed = false;

    for op in ops {
        match op.operator.as_str() {
            "BDC" if op.operands.len() >= 2 => {
                let tag = op.operands[0].as_name().ok();
                if tag == Some(b"OC") {
                    changed = true;
                    let is_hidden = op.operands[1]
                        .as_name()
                        .ok()
                        .and_then(|prop_name| oc_map.get(prop_name))
                        .map(|oid| hidden_ocg_ids.contains(oid))
                        .unwrap_or(false);
                    let entry_hidden = is_hidden || hidden_depth > 0;
                    if entry_hidden {
                        hidden_depth += 1;
                    }
                    stack.push(OcMarkEntry {
                        is_oc: true,
                        hidden: entry_hidden,
                    });
                } else {
                    let parent_hidden = hidden_depth > 0;
                    if parent_hidden {
                        hidden_depth += 1;
                    }
                    stack.push(OcMarkEntry {
                        is_oc: false,
                        hidden: parent_hidden,
                    });
                    if hidden_depth == 0 {
                        out.push(op.clone());
                    }
                }
            }
            "BMC" => {
                let parent_hidden = hidden_depth > 0;
                if parent_hidden {
                    hidden_depth += 1;
                }
                stack.push(OcMarkEntry {
                    is_oc: false,
                    hidden: parent_hidden,
                });
                if hidden_depth == 0 {
                    out.push(op.clone());
                }
            }
            "EMC" => {
                if let Some(top) = stack.pop() {
                    let was_hidden = top.hidden;
                    if was_hidden && hidden_depth > 0 {
                        hidden_depth -= 1;
                    }
                    if !top.is_oc && !was_hidden {
                        out.push(op.clone());
                    }
                } else if hidden_depth == 0 {
                    out.push(op.clone());
                }
            }
            _ => {
                if hidden_depth == 0 {
                    out.push(op.clone());
                } else {
                    changed = true;
                }
            }
        }
    }

    (out, changed)
}

fn remove_oc_properties_from_page_in_tx(
    tx: &mut DocumentTransaction<'_>,
    page_id: ObjectId,
    oc_map: &HashMap<Vec<u8>, ObjectId>,
) -> Result<(), OptimizePreflightError> {
    let Some(mut res_dict) = resolve_page_resources(tx.doc(), page_id) else {
        return Ok(());
    };
    let Ok(props_obj) = res_dict.get(b"Properties") else {
        return Ok(());
    };
    let mut props = resolve_dict(tx.doc(), props_obj).cloned().unwrap_or_default();
    for key in oc_map.keys() {
        props.remove(key);
    }
    if props.is_empty() {
        res_dict.remove(b"Properties");
    } else {
        res_dict.set("Properties", Object::Dictionary(props));
    }

    let new_res_id = tx.add_object(Object::Dictionary(res_dict));
    if let Ok(obj) = tx.get_object_mut(page_id) {
        if let Ok(page_dict) = obj.as_dict_mut() {
            page_dict.set("Resources", Object::Reference(new_res_id));
        }
    }
    Ok(())
}
