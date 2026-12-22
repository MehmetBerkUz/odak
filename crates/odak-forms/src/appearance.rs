use std::io::Write;

use flate2::write::ZlibEncoder;
use flate2::Compression;
use lopdf::content::{Content, Operation};
use lopdf::{Dictionary, Object, ObjectId, Stream};
use odak_core::DocumentTransaction;
use odak_fonts::{
    collect_used_glyphs, embed_subset_font_in_tx, encode_shaped_line_to_tj, shape_text_tr,
    wrap_paragraph_tr, FontRegistry, ShapedLine,
};
use odak_tr_locale::normalize_nfc;

use crate::error::FormError;
use crate::model::{normalize_rect_f32, FormFieldKind, FormFieldRecord, FormTextAlign};

fn make_form_xobject_in_tx(
    tx: &mut DocumentTransaction<'_>,
    w: f32,
    h: f32,
    ops: Vec<Operation>,
    resources: Dictionary,
) -> Result<ObjectId, FormError> {
    let raw = Content { operations: ops }
        .encode()
        .map_err(|e| FormError::Message(format!("Form görünüm akışı kodlanamadı: {e}")))?;

    let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
    enc.write_all(&raw)?;
    let compressed = enc.finish()?;

    let mut dict = Dictionary::new();
    dict.set("Type", Object::Name(b"XObject".to_vec()));
    dict.set("Subtype", Object::Name(b"Form".to_vec()));
    dict.set("FormType", Object::Integer(1));
    dict.set(
        "BBox",
        Object::Array(vec![
            Object::Real(0.0),
            Object::Real(0.0),
            Object::Real(w.max(2.0) as f64),
            Object::Real(h.max(2.0) as f64),
        ]),
    );
    dict.set("Resources", Object::Dictionary(resources));
    dict.set("Filter", Object::Name(b"FlateDecode".to_vec()));
    Ok(tx.add_object(Stream::new(dict, compressed)))
}

fn push_rgb_fill(ops: &mut Vec<Operation>, rgb: [f32; 3]) {
    ops.push(Operation::new(
        "rg",
        vec![
            Object::Real(rgb[0].clamp(0.0, 1.0) as f64),
            Object::Real(rgb[1].clamp(0.0, 1.0) as f64),
            Object::Real(rgb[2].clamp(0.0, 1.0) as f64),
        ],
    ));
}

fn push_rgb_stroke(ops: &mut Vec<Operation>, rgb: [f32; 3]) {
    ops.push(Operation::new(
        "RG",
        vec![
            Object::Real(rgb[0].clamp(0.0, 1.0) as f64),
            Object::Real(rgb[1].clamp(0.0, 1.0) as f64),
            Object::Real(rgb[2].clamp(0.0, 1.0) as f64),
        ],
    ));
}

fn push_rect_border_fill(
    ops: &mut Vec<Operation>,
    w: f32,
    h: f32,
    fill_rgb: Option<[f32; 3]>,
    border_rgb: Option<[f32; 3]>,
) {
    if fill_rgb.is_none() && border_rgb.is_none() {
        return;
    }
    if let Some(fill) = fill_rgb {
        push_rgb_fill(ops, fill);
    }
    if let Some(stroke) = border_rgb {
        push_rgb_stroke(ops, stroke);
        ops.push(Operation::new("w", vec![Object::Real(0.9)]));
    }
    let pad = if border_rgb.is_some() { 0.45 } else { 0.0 };
    ops.push(Operation::new(
        "re",
        vec![
            Object::Real(pad),
            Object::Real(pad),
            Object::Real((w as f64 - pad * 2.0).max(1.0)),
            Object::Real((h as f64 - pad * 2.0).max(1.0)),
        ],
    ));
    let op = match (fill_rgb.is_some(), border_rgb.is_some()) {
        (true, true) => "B",
        (true, false) => "f",
        (false, true) => "S",
        (false, false) => return,
    };
    ops.push(Operation::new(op, vec![]));
}

fn push_circle(ops: &mut Vec<Operation>, cx: f32, cy: f32, r: f32) {
    let k = 0.552_284_8_f32 * r;
    ops.push(Operation::new(
        "m",
        vec![Object::Real((cx + r) as f64), Object::Real(cy as f64)],
    ));
    ops.push(Operation::new(
        "c",
        vec![
            Object::Real((cx + r) as f64),
            Object::Real((cy + k) as f64),
            Object::Real((cx + k) as f64),
            Object::Real((cy + r) as f64),
            Object::Real(cx as f64),
            Object::Real((cy + r) as f64),
        ],
    ));
    ops.push(Operation::new(
        "c",
        vec![
            Object::Real((cx - k) as f64),
            Object::Real((cy + r) as f64),
            Object::Real((cx - r) as f64),
            Object::Real((cy + k) as f64),
            Object::Real((cx - r) as f64),
            Object::Real(cy as f64),
        ],
    ));
    ops.push(Operation::new(
        "c",
        vec![
            Object::Real((cx - r) as f64),
            Object::Real((cy - k) as f64),
            Object::Real((cx - k) as f64),
            Object::Real((cy - r) as f64),
            Object::Real(cx as f64),
            Object::Real((cy - r) as f64),
        ],
    ));
    ops.push(Operation::new(
        "c",
        vec![
            Object::Real((cx + k) as f64),
            Object::Real((cy - r) as f64),
            Object::Real((cx + r) as f64),
            Object::Real((cy - k) as f64),
            Object::Real((cx + r) as f64),
            Object::Real(cy as f64),
        ],
    ));
    ops.push(Operation::new("h", vec![]));
}

pub(crate) fn sanitize_pdf_state_name(raw: &str) -> String {
    let clean: String = raw
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    if clean.is_empty() || clean.eq_ignore_ascii_case("Off") {
        "Yes".to_string()
    } else {
        clean
    }
}

/// Form pencere öğesi için ISO 32000 uyumlu (`/AP /N`) Türkçe Unicode alt-kümeli görünüm sözlüğü üretir.
pub fn build_field_appearance_in_tx(
    tx: &mut DocumentTransaction<'_>,
    font_registry: &FontRegistry,
    field: &FormFieldRecord,
) -> Result<Dictionary, FormError> {
    let norm = normalize_rect_f32(field.rect);
    let w = (norm[2] - norm[0]).max(8.0);
    let h = (norm[3] - norm[1]).max(8.0);

    let mut ap_dict = Dictionary::new();

    match field.kind {
        FormFieldKind::Checkbox => {
            let on_state = sanitize_pdf_state_name(&field.export_value);
            let fill = field.fill_rgb.unwrap_or([0.99, 0.995, 1.0]);
            let border = field.border_rgb.unwrap_or([0.25, 0.32, 0.42]);

            // Açık (Seçili) durum görünümü
            let mut on_ops = Vec::new();
            on_ops.push(Operation::new("q", vec![]));
            push_rect_border_fill(&mut on_ops, w, h, Some([0.93, 0.96, 1.0]), Some(border));
            push_rgb_stroke(&mut on_ops, [0.09, 0.35, 0.78]);
            on_ops.push(Operation::new(
                "w",
                vec![Object::Real((w.min(h) * 0.14).clamp(1.3, 3.0) as f64)],
            ));
            on_ops.push(Operation::new("J", vec![Object::Integer(1)]));
            on_ops.push(Operation::new("j", vec![Object::Integer(1)]));
            on_ops.push(Operation::new(
                "m",
                vec![Object::Real((w * 0.22) as f64), Object::Real((h * 0.50) as f64)],
            ));
            on_ops.push(Operation::new(
                "l",
                vec![Object::Real((w * 0.42) as f64), Object::Real((h * 0.26) as f64)],
            ));
            on_ops.push(Operation::new(
                "l",
                vec![Object::Real((w * 0.78) as f64), Object::Real((h * 0.76) as f64)],
            ));
            on_ops.push(Operation::new("S", vec![]));
            on_ops.push(Operation::new("Q", vec![]));
            let on_id = make_form_xobject_in_tx(tx, w, h, on_ops, Dictionary::new())?;

            // Kapalı (Off) durum görünümü
            let mut off_ops = Vec::new();
            off_ops.push(Operation::new("q", vec![]));
            push_rect_border_fill(&mut off_ops, w, h, Some(fill), Some(border));
            off_ops.push(Operation::new("Q", vec![]));
            let off_id = make_form_xobject_in_tx(tx, w, h, off_ops, Dictionary::new())?;

            let mut states = Dictionary::new();
            states.set(on_state.as_bytes().to_vec(), Object::Reference(on_id));
            states.set("Off", Object::Reference(off_id));
            ap_dict.set("N", Object::Dictionary(states));
        }
        FormFieldKind::Radio => {
            let on_state = sanitize_pdf_state_name(&field.export_value);
            let fill = field.fill_rgb.unwrap_or([0.99, 0.995, 1.0]);
            let border = field.border_rgb.unwrap_or([0.25, 0.32, 0.42]);
            let cx = w * 0.5;
            let cy = h * 0.5;
            let r_outer = (w.min(h) * 0.5 - 1.0).max(3.0);
            let r_inner = (r_outer * 0.52).max(1.8);

            let mut on_ops = Vec::new();
            on_ops.push(Operation::new("q", vec![]));
            push_rgb_fill(&mut on_ops, fill);
            push_rgb_stroke(&mut on_ops, border);
            on_ops.push(Operation::new("w", vec![Object::Real(1.0)]));
            push_circle(&mut on_ops, cx, cy, r_outer);
            on_ops.push(Operation::new("B", vec![]));
            push_rgb_fill(&mut on_ops, [0.09, 0.35, 0.78]);
            push_circle(&mut on_ops, cx, cy, r_inner);
            on_ops.push(Operation::new("f", vec![]));
            on_ops.push(Operation::new("Q", vec![]));
            let on_id = make_form_xobject_in_tx(tx, w, h, on_ops, Dictionary::new())?;

            let mut off_ops = Vec::new();
            off_ops.push(Operation::new("q", vec![]));
            push_rgb_fill(&mut off_ops, fill);
            push_rgb_stroke(&mut off_ops, border);
            off_ops.push(Operation::new("w", vec![Object::Real(1.0)]));
            push_circle(&mut off_ops, cx, cy, r_outer);
            off_ops.push(Operation::new("B", vec![]));
            off_ops.push(Operation::new("Q", vec![]));
            let off_id = make_form_xobject_in_tx(tx, w, h, off_ops, Dictionary::new())?;

            let mut states = Dictionary::new();
            states.set(on_state.as_bytes().to_vec(), Object::Reference(on_id));
            states.set("Off", Object::Reference(off_id));
            ap_dict.set("N", Object::Dictionary(states));
        }
        FormFieldKind::Text | FormFieldKind::Dropdown => {
            let n_id = build_text_or_dropdown_stream_in_tx(tx, font_registry, field, w, h)?;
            ap_dict.set("N", Object::Reference(n_id));
        }
        FormFieldKind::ListBox => {
            let n_id = build_listbox_stream_in_tx(tx, font_registry, field, w, h)?;
            ap_dict.set("N", Object::Reference(n_id));
        }
    }

    Ok(ap_dict)
}

fn build_text_or_dropdown_stream_in_tx(
    tx: &mut DocumentTransaction<'_>,
    font_registry: &FontRegistry,
    field: &FormFieldRecord,
    w: f32,
    h: f32,
) -> Result<ObjectId, FormError> {
    let fill = field.fill_rgb.or(Some([0.985, 0.99, 1.0]));
    let border = field.border_rgb.or(Some([0.55, 0.62, 0.72]));
    let is_dropdown = field.kind == FormFieldKind::Dropdown;

    let mut ops = Vec::new();
    let mut resources = Dictionary::new();

    ops.push(Operation::new("q", vec![]));
    push_rect_border_fill(&mut ops, w, h, fill, border);

    let right_reserve = if is_dropdown { 15.0_f32.min(w * 0.25) } else { 0.0 };
    if is_dropdown && right_reserve >= 8.0 {
        let bx = w - right_reserve;
        push_rgb_fill(&mut ops, [0.91, 0.93, 0.96]);
        push_rgb_stroke(&mut ops, [0.68, 0.73, 0.80]);
        ops.push(Operation::new("w", vec![Object::Real(0.6)]));
        ops.push(Operation::new(
            "re",
            vec![
                Object::Real(bx as f64),
                Object::Real(0.6),
                Object::Real((right_reserve - 0.6) as f64),
                Object::Real((h - 1.2).max(1.0) as f64),
            ],
        ));
        ops.push(Operation::new("B", vec![]));

        // Aşağı açılır ok üçgeni
        let mx = bx + right_reserve * 0.5;
        let my = h * 0.5;
        push_rgb_fill(&mut ops, [0.22, 0.26, 0.34]);
        ops.push(Operation::new(
            "m",
            vec![Object::Real((mx - 3.0) as f64), Object::Real((my + 1.5) as f64)],
        ));
        ops.push(Operation::new(
            "l",
            vec![Object::Real((mx + 3.0) as f64), Object::Real((my + 1.5) as f64)],
        ));
        ops.push(Operation::new(
            "l",
            vec![Object::Real(mx as f64), Object::Real((my - 2.0) as f64)],
        ));
        ops.push(Operation::new("h", vec![]));
        ops.push(Operation::new("f", vec![]));
    }

    let text = normalize_nfc(&field.value);
    if !text.is_empty() {
        let font_size = field.font_size.clamp(6.0, 28.0);
        let fam = if field.font_family.trim().is_empty() {
            "Liberation Sans"
        } else {
            field.font_family.trim()
        };
        let resolved = font_registry
            .resolve_for_text(fam, false, false, &text)
            .map_err(|e| FormError::Font(e.to_string()))?;

        let avail_w = (w - right_reserve - 8.0).max(8.0);
        let lines: Vec<ShapedLine> = if field.multiline && !is_dropdown {
            wrap_paragraph_tr(&resolved.ttf_bytes, resolved.face_index, &text, font_size, avail_w)
                .map_err(|e| FormError::Font(e.to_string()))?
        } else {
            vec![
                shape_text_tr(&resolved.ttf_bytes, resolved.face_index, &text, font_size)
                    .map_err(|e| FormError::Font(e.to_string()))?,
            ]
        };

        let glyphs = collect_used_glyphs(&lines);
        let font_handle = embed_subset_font_in_tx(tx, &resolved, &glyphs, "F1".to_string())
            .map_err(|e| FormError::Font(e.to_string()))?;

        // Kırpma dikdörtgeni içinde metni çiz
        ops.push(Operation::new("q", vec![]));
        ops.push(Operation::new(
            "re",
            vec![
                Object::Real(2.0),
                Object::Real(2.0),
                Object::Real((w - right_reserve - 4.0).max(2.0) as f64),
                Object::Real((h - 4.0).max(2.0) as f64),
            ],
        ));
        ops.push(Operation::new("W", vec![]));
        ops.push(Operation::new("n", vec![]));

        push_rgb_fill(&mut ops, field.text_rgb);
        ops.push(Operation::new("BT", vec![]));
        ops.push(Operation::new(
            "Tf",
            vec![Object::Name(b"F1".to_vec()), Object::Real(font_size as f64)],
        ));

        let line_step = font_size * 1.24;
        for (idx, line) in lines.iter().enumerate() {
            let x = match field.align {
                FormTextAlign::Left => 4.0,
                FormTextAlign::Center => ((w - right_reserve - line.width_pt) * 0.5).max(4.0),
                FormTextAlign::Right => (w - right_reserve - line.width_pt - 4.0).max(4.0),
            };
            let y = if field.multiline && !is_dropdown {
                h - 4.0 - font_size * 0.92 - (idx as f32) * line_step
            } else {
                ((h - font_size) * 0.38 + 1.0).max(2.5)
            };
            if y < -font_size {
                break;
            }
            ops.push(Operation::new(
                "Tm",
                vec![
                    Object::Real(1.0),
                    Object::Real(0.0),
                    Object::Real(0.0),
                    Object::Real(1.0),
                    Object::Real(x as f64),
                    Object::Real(y as f64),
                ],
            ));
            ops.push(Operation::new(
                "TJ",
                vec![encode_shaped_line_to_tj(line, &font_handle)],
            ));
        }

        ops.push(Operation::new("ET", vec![]));
        ops.push(Operation::new("Q", vec![]));

        let mut font_map = Dictionary::new();
        font_map.set("F1", Object::Reference(font_handle.font_obj_id));
        resources.set("Font", Object::Dictionary(font_map));
    }

    ops.push(Operation::new("Q", vec![]));
    make_form_xobject_in_tx(tx, w, h, ops, resources)
}

fn build_listbox_stream_in_tx(
    tx: &mut DocumentTransaction<'_>,
    font_registry: &FontRegistry,
    field: &FormFieldRecord,
    w: f32,
    h: f32,
) -> Result<ObjectId, FormError> {
    let fill = field.fill_rgb.or(Some([0.99, 0.995, 1.0]));
    let border = field.border_rgb.or(Some([0.55, 0.62, 0.72]));

    let mut ops = Vec::new();
    let mut resources = Dictionary::new();

    ops.push(Operation::new("q", vec![]));
    push_rect_border_fill(&mut ops, w, h, fill, border);

    let items: Vec<String> = if field.options.is_empty() {
        if field.value.is_empty() {
            Vec::new()
        } else {
            vec![normalize_nfc(&field.value)]
        }
    } else {
        field.options.iter().map(|s| normalize_nfc(s)).collect()
    };

    if !items.is_empty() {
        let font_size = field.font_size.clamp(7.0, 18.0);
        let row_h = (font_size * 1.45).max(12.0);
        let fam = if field.font_family.trim().is_empty() {
            "Liberation Sans"
        } else {
            field.font_family.trim()
        };
        let joined = items.join(" ");
        let resolved = font_registry
            .resolve_for_text(fam, false, false, &joined)
            .map_err(|e| FormError::Font(e.to_string()))?;

        let mut shaped_rows = Vec::with_capacity(items.len());
        for item in &items {
            shaped_rows.push(
                shape_text_tr(&resolved.ttf_bytes, resolved.face_index, item, font_size)
                    .map_err(|e| FormError::Font(e.to_string()))?,
            );
        }
        let glyphs = collect_used_glyphs(&shaped_rows);
        let font_handle = embed_subset_font_in_tx(tx, &resolved, &glyphs, "F1".to_string())
            .map_err(|e| FormError::Font(e.to_string()))?;

        let active_val = normalize_nfc(&field.value);

        // Seçili satır vurgusu
        for (idx, item) in items.iter().enumerate() {
            let row_top = h - 2.0 - (idx as f32) * row_h;
            let row_bottom = row_top - row_h;
            if row_top <= 2.0 {
                break;
            }
            if !active_val.is_empty() && item == &active_val {
                push_rgb_fill(&mut ops, [0.85, 0.91, 0.99]);
                ops.push(Operation::new(
                    "re",
                    vec![
                        Object::Real(1.5),
                        Object::Real(row_bottom.max(1.5) as f64),
                        Object::Real((w - 3.0).max(2.0) as f64),
                        Object::Real((row_top - row_bottom.max(1.5)).max(1.0) as f64),
                    ],
                ));
                ops.push(Operation::new("f", vec![]));
            }
        }

        ops.push(Operation::new("q", vec![]));
        ops.push(Operation::new(
            "re",
            vec![
                Object::Real(2.0),
                Object::Real(2.0),
                Object::Real((w - 4.0).max(2.0) as f64),
                Object::Real((h - 4.0).max(2.0) as f64),
            ],
        ));
        ops.push(Operation::new("W", vec![]));
        ops.push(Operation::new("n", vec![]));

        push_rgb_fill(&mut ops, field.text_rgb);
        ops.push(Operation::new("BT", vec![]));
        ops.push(Operation::new(
            "Tf",
            vec![Object::Name(b"F1".to_vec()), Object::Real(font_size as f64)],
        ));

        for (idx, shaped) in shaped_rows.iter().enumerate() {
            let row_top = h - 2.0 - (idx as f32) * row_h;
            if row_top <= 2.0 {
                break;
            }
            let y = row_top - row_h * 0.72;
            ops.push(Operation::new(
                "Tm",
                vec![
                    Object::Real(1.0),
                    Object::Real(0.0),
                    Object::Real(0.0),
                    Object::Real(1.0),
                    Object::Real(5.0),
                    Object::Real(y as f64),
                ],
            ));
            ops.push(Operation::new(
                "TJ",
                vec![encode_shaped_line_to_tj(shaped, &font_handle)],
            ));
        }
        ops.push(Operation::new("ET", vec![]));
        ops.push(Operation::new("Q", vec![]));

        let mut font_map = Dictionary::new();
        font_map.set("F1", Object::Reference(font_handle.font_obj_id));
        resources.set("Font", Object::Dictionary(font_map));
    }

    ops.push(Operation::new("Q", vec![]));
    make_form_xobject_in_tx(tx, w, h, ops, resources)
}
