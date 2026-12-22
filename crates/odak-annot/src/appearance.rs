use std::io::Write;

use chrono::Local;
use flate2::write::ZlibEncoder;
use flate2::Compression;
use image::DynamicImage;
use lopdf::content::{Content, Operation};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream};
use odak_core::DocumentTransaction;
use odak_fonts::{
    collect_used_glyphs, embed_subset_font_in_tx, encode_shaped_line_to_tj, shape_text_tr,
    wrap_paragraph_tr, FontRegistry,
};
use odak_render::extract_page_text;
use odak_tr_locale::{format_datetime_tr, normalize_nfc};

use crate::error::AnnotError;
use crate::model::{
    AnnotationKind, DynamicStampPreset, LineEndingStyle, StickyNoteIcon,
};

/// Dikdörtgeni `[min_x, min_y, max_x, max_y]` biçiminde normalleştirir.
pub fn normalize_rect(r: [f32; 4]) -> [f32; 4] {
    [
        r[0].min(r[2]),
        r[1].min(r[3]),
        r[0].max(r[2]),
        r[1].max(r[3]),
    ]
}

/// Sayfa koordinat dikdörtgeni için altındaki metin satırlarına hizalı ISO 32000 `QuadPoints`
/// üretir (`[x0, y1, x1, y1, x0, y0, x1, y0]` — sol-üst, sağ-üst, sol-alt, sağ-alt).
pub fn compute_quads_for_rect(
    doc: &Document,
    page_number: u32,
    selection_rect: [f32; 4],
) -> Vec<[f32; 8]> {
    let sel = normalize_rect(selection_rect);
    let Ok(page_text) = extract_page_text(doc, page_number) else {
        return vec![rect_to_quad(sel)];
    };

    let mut matched_boxes: Vec<[f32; 4]> = Vec::new();
    for span in &page_text.spans {
        if span.text.trim().is_empty() {
            continue;
        }
        let sb = normalize_rect(span.bbox);
        let span_h = (sb[3] - sb[1]).max(1.0);
        let ov_x0 = sel[0].max(sb[0]);
        let ov_x1 = sel[2].min(sb[2]);
        let ov_y0 = sel[1].max(sb[1]);
        let ov_y1 = sel[3].min(sb[3]);
        if ov_x1 > ov_x0 && (ov_y1 - ov_y0) >= span_h * 0.25 {
            matched_boxes.push([ov_x0, sb[1], ov_x1, sb[3]]);
        }
    }

    if matched_boxes.is_empty() {
        return vec![rect_to_quad(sel)];
    }

    // Yukarıdan aşağıya, aynı satırdaki kutucukları birleştir
    matched_boxes.sort_by(|a, b| b[3].total_cmp(&a[3]).then_with(|| a[0].total_cmp(&b[0])));

    let mut lines: Vec<[f32; 4]> = Vec::new();
    for b in matched_boxes {
        let cy = (b[1] + b[3]) * 0.5;
        let bh = (b[3] - b[1]).max(1.0);
        if let Some(last) = lines.last_mut() {
            let last_cy = (last[1] + last[3]) * 0.5;
            let last_h = (last[3] - last[1]).max(1.0);
            if (cy - last_cy).abs() <= bh.max(last_h) * 0.55 {
                last[0] = last[0].min(b[0]);
                last[1] = last[1].min(b[1]);
                last[2] = last[2].max(b[2]);
                last[3] = last[3].max(b[3]);
                continue;
            }
        }
        lines.push(b);
    }

    lines.into_iter().map(rect_to_quad).collect()
}

pub fn rect_to_quad(r: [f32; 4]) -> [f32; 8] {
    let n = normalize_rect(r);
    [n[0], n[3], n[2], n[3], n[0], n[1], n[2], n[1]]
}

pub fn bbox_of_quads(quads: &[[f32; 8]]) -> Option<[f32; 4]> {
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for q in quads {
        for i in 0..4 {
            let x = q[i * 2];
            let y = q[i * 2 + 1];
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
        }
    }
    if min_x.is_finite() {
        Some([min_x, min_y, max_x, max_y])
    } else {
        None
    }
}

pub fn bbox_of_points(pts: &[[f32; 2]], pad: f32) -> [f32; 4] {
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for &[x, y] in pts {
        min_x = min_x.min(x);
        min_y = min_y.min(y);
        max_x = max_x.max(x);
        max_y = max_y.max(y);
    }
    if !min_x.is_finite() {
        return [0.0, 0.0, pad * 2.0, pad * 2.0];
    }
    [
        min_x - pad,
        min_y - pad,
        (max_x + pad).max(min_x - pad + 4.0),
        (max_y + pad).max(min_y - pad + 4.0),
    ]
}

fn make_extgstate_resource(
    opacity: f32,
    blend_mode: Option<&str>,
) -> Dictionary {
    let op = opacity.clamp(0.05, 1.0);
    let mut gs = Dictionary::new();
    gs.set("Type", Object::Name(b"ExtGState".to_vec()));
    gs.set("ca", Object::Real(op as f64));
    gs.set("CA", Object::Real(op as f64));
    if let Some(bm) = blend_mode {
        gs.set("BM", Object::Name(bm.as_bytes().to_vec()));
    }
    let mut map = Dictionary::new();
    map.set("GS1", Object::Dictionary(gs));
    map
}

fn make_form_xobject_in_tx(
    tx: &mut DocumentTransaction<'_>,
    width: f32,
    height: f32,
    ops: Vec<Operation>,
    resources: Dictionary,
) -> Result<ObjectId, AnnotError> {
    let w = width.max(1.0);
    let h = height.max(1.0);
    let raw = Content { operations: ops }
        .encode()
        .map_err(|e| AnnotError::Message(format!("Görünüm akışı kodlanamadı: {e}")))?;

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
            Object::Real(w as f64),
            Object::Real(h as f64),
        ]),
    );
    dict.set("Resources", Object::Dictionary(resources));
    dict.set("Filter", Object::Name(b"FlateDecode".to_vec()));
    Ok(tx.add_object(Stream::new(dict, compressed)))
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

fn push_move(ops: &mut Vec<Operation>, x: f32, y: f32) {
    ops.push(Operation::new(
        "m",
        vec![Object::Real(x as f64), Object::Real(y as f64)],
    ));
}

fn push_line(ops: &mut Vec<Operation>, x: f32, y: f32) {
    ops.push(Operation::new(
        "l",
        vec![Object::Real(x as f64), Object::Real(y as f64)],
    ));
}

fn push_curve(ops: &mut Vec<Operation>, x1: f32, y1: f32, x2: f32, y2: f32, x3: f32, y3: f32) {
    ops.push(Operation::new(
        "c",
        vec![
            Object::Real(x1 as f64),
            Object::Real(y1 as f64),
            Object::Real(x2 as f64),
            Object::Real(y2 as f64),
            Object::Real(x3 as f64),
            Object::Real(y3 as f64),
        ],
    ));
}

fn push_circle_path(ops: &mut Vec<Operation>, cx: f32, cy: f32, rx: f32, ry: f32) {
    let k = 0.552_284_8_f32;
    let kx = rx * k;
    let ky = ry * k;
    push_move(ops, cx + rx, cy);
    push_curve(ops, cx + rx, cy + ky, cx + kx, cy + ry, cx, cy + ry);
    push_curve(ops, cx - kx, cy + ry, cx - rx, cy + ky, cx - rx, cy);
    push_curve(ops, cx - rx, cy - ky, cx - kx, cy - ry, cx, cy - ry);
    push_curve(ops, cx + kx, cy - ry, cx + rx, cy - ky, cx + rx, cy);
    ops.push(Operation::new("h", vec![]));
}

fn push_line_ending(
    ops: &mut Vec<Operation>,
    from: [f32; 2],
    to: [f32; 2],
    style: LineEndingStyle,
    stroke_width: f32,
) {
    if style == LineEndingStyle::None {
        return;
    }
    let dx = to[0] - from[0];
    let dy = to[1] - from[1];
    let len = (dx * dx + dy * dy).sqrt();
    if len < 0.5 {
        return;
    }
    let ux = dx / len;
    let uy = dy / len;
    let nx = -uy;
    let ny = ux;
    let hl = (stroke_width * 4.5).clamp(7.0, 15.0);
    let hw = hl * 0.45;

    match style {
        LineEndingStyle::None => {}
        LineEndingStyle::OpenArrow => {
            push_move(ops, to[0] - ux * hl + nx * hw, to[1] - uy * hl + ny * hw);
            push_line(ops, to[0], to[1]);
            push_line(ops, to[0] - ux * hl - nx * hw, to[1] - uy * hl - ny * hw);
            ops.push(Operation::new("S", vec![]));
        }
        LineEndingStyle::ClosedArrow => {
            push_move(ops, to[0] - ux * hl + nx * hw, to[1] - uy * hl + ny * hw);
            push_line(ops, to[0], to[1]);
            push_line(ops, to[0] - ux * hl - nx * hw, to[1] - uy * hl - ny * hw);
            ops.push(Operation::new("h", vec![]));
            ops.push(Operation::new("B", vec![]));
        }
        LineEndingStyle::Butt => {
            push_move(ops, to[0] + nx * hw, to[1] + ny * hw);
            push_line(ops, to[0] - nx * hw, to[1] - ny * hw);
            ops.push(Operation::new("S", vec![]));
        }
        LineEndingStyle::Circle => {
            let r = hl * 0.32;
            push_circle_path(ops, to[0], to[1], r, r);
            ops.push(Operation::new("B", vec![]));
        }
        LineEndingStyle::Square => {
            let hs = hl * 0.32;
            ops.push(Operation::new(
                "re",
                vec![
                    Object::Real((to[0] - hs) as f64),
                    Object::Real((to[1] - hs) as f64),
                    Object::Real((hs * 2.0) as f64),
                    Object::Real((hs * 2.0) as f64),
                ],
            ));
            ops.push(Operation::new("B", vec![]));
        }
    }
}

/// Metin işaretlemeleri (`/Highlight`, `/Underline`, `/StrikeOut`, `/Caret`) için `/AP /N` oluşturur.
pub fn build_markup_appearance(
    tx: &mut DocumentTransaction<'_>,
    kind: AnnotationKind,
    rect: [f32; 4],
    quad_points: &[[f32; 8]],
    color_rgb: [f32; 3],
    opacity: f32,
) -> Result<ObjectId, AnnotError> {
    let norm = normalize_rect(rect);
    let w = (norm[2] - norm[0]).max(4.0);
    let h = (norm[3] - norm[1]).max(4.0);

    let quads = if quad_points.is_empty() {
        vec![rect_to_quad(norm)]
    } else {
        quad_points.to_vec()
    };

    let mut ops = Vec::new();
    ops.push(Operation::new("q", vec![]));
    ops.push(Operation::new("gs", vec![Object::Name(b"GS1".to_vec())]));

    match kind {
        AnnotationKind::Highlight => {
            push_rgb_fill(&mut ops, color_rgb);
            for q in &quads {
                let lx0 = q[0] - norm[0];
                let ly0 = q[5] - norm[1];
                let lx1 = q[2] - norm[0];
                let ly1 = q[1] - norm[1];
                let qw = (lx1 - lx0).max(2.0);
                let qh = (ly1 - ly0).max(4.0);
                let cap = (qh * 0.14).min(4.0);
                // Hafif yuvarlatılmış dikdörtgen kenarı yerine temiz vurgulama şeridi
                push_move(&mut ops, lx0 + cap, ly0);
                push_line(&mut ops, lx0 + qw - cap, ly0);
                push_curve(&mut ops, lx0 + qw, ly0, lx0 + qw, ly0 + cap, lx0 + qw, ly0 + cap);
                push_line(&mut ops, lx0 + qw, ly0 + qh - cap);
                push_curve(&mut ops, lx0 + qw, ly0 + qh, lx0 + qw - cap, ly0 + qh, lx0 + qw - cap, ly0 + qh);
                push_line(&mut ops, lx0 + cap, ly0 + qh);
                push_curve(&mut ops, lx0, ly0 + qh, lx0, ly0 + qh - cap, lx0, ly0 + qh - cap);
                push_line(&mut ops, lx0, ly0 + cap);
                push_curve(&mut ops, lx0, ly0, lx0 + cap, ly0, lx0 + cap, ly0);
                ops.push(Operation::new("h", vec![]));
            }
            ops.push(Operation::new("f", vec![]));
        }
        AnnotationKind::Underline => {
            push_rgb_stroke(&mut ops, color_rgb);
            ops.push(Operation::new("w", vec![Object::Real(1.25)]));
            for q in &quads {
                let lx0 = q[4] - norm[0];
                let lx1 = q[6] - norm[0];
                let ly = (q[5] - norm[1]) + ((q[1] - q[5]).abs() * 0.08).max(0.8);
                push_move(&mut ops, lx0, ly);
                push_line(&mut ops, lx1, ly);
            }
            ops.push(Operation::new("S", vec![]));
        }
        AnnotationKind::StrikeOut | AnnotationKind::ReplaceText => {
            push_rgb_stroke(&mut ops, color_rgb);
            ops.push(Operation::new("w", vec![Object::Real(1.3)]));
            for q in &quads {
                let lx0 = q[4] - norm[0];
                let lx1 = q[6] - norm[0];
                let cy = ((q[5] + q[1]) * 0.5) - norm[1];
                push_move(&mut ops, lx0, cy);
                push_line(&mut ops, lx1, cy);
            }
            ops.push(Operation::new("S", vec![]));
        }
        AnnotationKind::Caret => {
            push_rgb_fill(&mut ops, color_rgb);
            push_rgb_stroke(&mut ops, color_rgb);
            ops.push(Operation::new("w", vec![Object::Real(1.1)]));
            push_move(&mut ops, 0.5, 0.5);
            push_line(&mut ops, w * 0.5, h * 0.55);
            push_line(&mut ops, w - 0.5, 0.5);
            ops.push(Operation::new("h", vec![]));
            ops.push(Operation::new("B", vec![]));
            push_move(&mut ops, w * 0.5, h * 0.55);
            push_line(&mut ops, w * 0.5, h - 0.5);
            ops.push(Operation::new("S", vec![]));
        }
        _ => {}
    }

    ops.push(Operation::new("Q", vec![]));

    let blend = if kind == AnnotationKind::Highlight {
        Some("Multiply")
    } else {
        None
    };
    let mut resources = Dictionary::new();
    resources.set(
        "ExtGState",
        Object::Dictionary(make_extgstate_resource(opacity, blend)),
    );

    make_form_xobject_in_tx(tx, w, h, ops, resources)
}

/// Yapışkan not (`/Text`) simgesi için 24×24 pt vektör `/AP /N` oluşturur.
pub fn build_sticky_note_appearance(
    tx: &mut DocumentTransaction<'_>,
    icon: StickyNoteIcon,
    color_rgb: [f32; 3],
    opacity: f32,
) -> Result<ObjectId, AnnotError> {
    let w = 24.0_f32;
    let h = 24.0_f32;
    let dark_border = [
        (color_rgb[0] * 0.55).clamp(0.0, 1.0),
        (color_rgb[1] * 0.55).clamp(0.0, 1.0),
        (color_rgb[2] * 0.55).clamp(0.0, 1.0),
    ];

    let mut ops = Vec::new();
    ops.push(Operation::new("q", vec![]));
    ops.push(Operation::new("gs", vec![Object::Name(b"GS1".to_vec())]));
    push_rgb_fill(&mut ops, color_rgb);
    push_rgb_stroke(&mut ops, dark_border);
    ops.push(Operation::new("w", vec![Object::Real(1.2)]));
    ops.push(Operation::new("J", vec![Object::Integer(1)]));
    ops.push(Operation::new("j", vec![Object::Integer(1)]));

    match icon {
        StickyNoteIcon::Help => {
            push_circle_path(&mut ops, 12.0, 12.0, 10.0, 10.0);
            ops.push(Operation::new("B", vec![]));
            push_move(&mut ops, 9.0, 14.5);
            push_curve(&mut ops, 9.0, 17.5, 15.0, 17.5, 15.0, 14.5);
            push_curve(&mut ops, 15.0, 12.5, 12.0, 12.5, 12.0, 10.0);
            ops.push(Operation::new("S", vec![]));
            push_circle_path(&mut ops, 12.0, 7.0, 0.9, 0.9);
            ops.push(Operation::new("f", vec![]));
        }
        StickyNoteIcon::Insert => {
            push_move(&mut ops, 3.0, 3.0);
            push_line(&mut ops, 12.0, 20.0);
            push_line(&mut ops, 21.0, 3.0);
            ops.push(Operation::new("h", vec![]));
            ops.push(Operation::new("B", vec![]));
        }
        StickyNoteIcon::Key => {
            push_circle_path(&mut ops, 8.0, 15.0, 5.0, 5.0);
            ops.push(Operation::new("B", vec![]));
            push_move(&mut ops, 11.5, 11.5);
            push_line(&mut ops, 20.0, 3.0);
            push_move(&mut ops, 16.5, 6.5);
            push_line(&mut ops, 19.5, 9.5);
            ops.push(Operation::new("S", vec![]));
        }
        StickyNoteIcon::Note => {
            push_move(&mut ops, 4.0, 2.0);
            push_line(&mut ops, 15.0, 2.0);
            push_line(&mut ops, 20.0, 7.0);
            push_line(&mut ops, 20.0, 22.0);
            push_line(&mut ops, 4.0, 22.0);
            ops.push(Operation::new("h", vec![]));
            ops.push(Operation::new("B", vec![]));
            push_move(&mut ops, 7.5, 16.5);
            push_line(&mut ops, 16.5, 16.5);
            push_move(&mut ops, 7.5, 12.5);
            push_line(&mut ops, 16.5, 12.5);
            push_move(&mut ops, 7.5, 8.5);
            push_line(&mut ops, 13.0, 8.5);
            ops.push(Operation::new("S", vec![]));
        }
        StickyNoteIcon::Comment | StickyNoteIcon::NewParagraph | StickyNoteIcon::Paragraph => {
            // Konuşma balonu + satır çizgileri
            push_move(&mut ops, 2.5, 7.5);
            push_line(&mut ops, 2.5, 20.5);
            push_line(&mut ops, 21.5, 20.5);
            push_line(&mut ops, 21.5, 7.5);
            push_line(&mut ops, 10.5, 7.5);
            push_line(&mut ops, 5.5, 2.5);
            push_line(&mut ops, 6.5, 7.5);
            ops.push(Operation::new("h", vec![]));
            ops.push(Operation::new("B", vec![]));
            push_move(&mut ops, 6.0, 16.0);
            push_line(&mut ops, 18.0, 16.0);
            push_move(&mut ops, 6.0, 12.5);
            push_line(&mut ops, 15.0, 12.5);
            ops.push(Operation::new("S", vec![]));
        }
    }

    ops.push(Operation::new("Q", vec![]));
    let mut resources = Dictionary::new();
    resources.set(
        "ExtGState",
        Object::Dictionary(make_extgstate_resource(opacity, None)),
    );
    make_form_xobject_in_tx(tx, w, h, ops, resources)
}

/// Çağrı kutusu (`/FreeTextCallout`) ve serbest metin için Türkçe alt-kümelenmiş yazıtipli `/AP /N` oluşturur.
#[allow(clippy::too_many_arguments)]
pub fn build_callout_appearance(
    tx: &mut DocumentTransaction<'_>,
    font_registry: &FontRegistry,
    total_rect: [f32; 4],
    box_rect: [f32; 4],
    callout_points: &[[f32; 2]],
    font_family: &str,
    font_size: f32,
    border_rgb: [f32; 3],
    interior_rgb: [f32; 3],
    border_width: f32,
    opacity: f32,
    line_ending: LineEndingStyle,
    contents: &str,
) -> Result<ObjectId, AnnotError> {
    let norm = normalize_rect(total_rect);
    let brect = normalize_rect(box_rect);
    let w = (norm[2] - norm[0]).max(24.0);
    let h = (norm[3] - norm[1]).max(18.0);

    let bx = brect[0] - norm[0];
    let by = brect[1] - norm[1];
    let bw = (brect[2] - brect[0]).max(24.0);
    let bh = (brect[3] - brect[1]).max(18.0);

    let text_nfc = normalize_nfc(if contents.trim().is_empty() {
        "Not"
    } else {
        contents
    });
    let pad = 6.0_f32;
    let fsize = font_size.clamp(7.0, 36.0);
    let resolved = font_registry.resolve_for_text(font_family, false, false, &text_nfc)?;
    let wrapped = wrap_paragraph_tr(
        &resolved.ttf_bytes,
        resolved.face_index,
        &text_nfc,
        fsize,
        (bw - pad * 2.0).max(20.0),
    )?;
    let used_glyphs = collect_used_glyphs(&wrapped);
    let font_handle = embed_subset_font_in_tx(tx, &resolved, &used_glyphs, "F1".to_string())?;

    let mut ops = vec![
        Operation::new("q", vec![]),
        Operation::new("gs", vec![Object::Name(b"GS1".to_vec())]),
        Operation::new(
            "w",
            vec![Object::Real(border_width.max(0.75) as f64)],
        ),
        Operation::new("J", vec![Object::Integer(1)]),
        Operation::new("j", vec![Object::Integer(1)]),
    ];

    // Kılavuz çizgisi ve ok ucu
    if callout_points.len() >= 2 {
        push_rgb_stroke(&mut ops, border_rgb);
        push_rgb_fill(&mut ops, border_rgb);
        push_move(
            &mut ops,
            callout_points[0][0] - norm[0],
            callout_points[0][1] - norm[1],
        );
        for pt in &callout_points[1..] {
            push_line(&mut ops, pt[0] - norm[0], pt[1] - norm[1]);
        }
        ops.push(Operation::new("S", vec![]));
        let from_pt = [
            callout_points[1][0] - norm[0],
            callout_points[1][1] - norm[1],
        ];
        let to_pt = [
            callout_points[0][0] - norm[0],
            callout_points[0][1] - norm[1],
        ];
        push_line_ending(&mut ops, from_pt, to_pt, line_ending, border_width.max(1.0));
    }

    // Metin kutusu dolgusu ve kenarlığı
    push_rgb_fill(&mut ops, interior_rgb);
    push_rgb_stroke(&mut ops, border_rgb);
    ops.push(Operation::new(
        "re",
        vec![
            Object::Real(bx as f64),
            Object::Real(by as f64),
            Object::Real(bw as f64),
            Object::Real(bh as f64),
        ],
    ));
    ops.push(Operation::new("B", vec![]));

    // Kutu içi kırpma ve satırların Türkçe Unicode çizimi
    ops.push(Operation::new("q", vec![]));
    ops.push(Operation::new(
        "re",
        vec![
            Object::Real((bx + 2.0) as f64),
            Object::Real((by + 2.0) as f64),
            Object::Real((bw - 4.0).max(4.0) as f64),
            Object::Real((bh - 4.0).max(4.0) as f64),
        ],
    ));
    ops.push(Operation::new("W", vec![]));
    ops.push(Operation::new("n", vec![]));

    let text_rgb = contrast_text_rgb(interior_rgb, border_rgb);
    push_rgb_fill(&mut ops, text_rgb);

    let line_h = fsize * 1.28;
    let mut baseline_y = by + bh - pad - fsize * 0.85;
    for line in &wrapped {
        if baseline_y < by + 2.0 {
            break;
        }
        ops.push(Operation::new("BT", vec![]));
        ops.push(Operation::new(
            "Tf",
            vec![Object::Name(b"F1".to_vec()), Object::Real(fsize as f64)],
        ));
        ops.push(Operation::new(
            "Tm",
            vec![
                Object::Real(1.0),
                Object::Real(0.0),
                Object::Real(0.0),
                Object::Real(1.0),
                Object::Real((bx + pad) as f64),
                Object::Real(baseline_y as f64),
            ],
        ));
        let tj = encode_shaped_line_to_tj(line, &font_handle);
        ops.push(Operation::new("TJ", vec![tj]));
        ops.push(Operation::new("ET", vec![]));
        baseline_y -= line_h;
    }

    ops.push(Operation::new("Q", vec![]));
    ops.push(Operation::new("Q", vec![]));

    let mut font_map = Dictionary::new();
    font_map.set("F1", Object::Reference(font_handle.font_obj_id));
    let mut resources = Dictionary::new();
    resources.set("Font", Object::Dictionary(font_map));
    resources.set(
        "ExtGState",
        Object::Dictionary(make_extgstate_resource(opacity, None)),
    );

    make_form_xobject_in_tx(tx, w, h, ops, resources)
}

/// Serbest çizim (`/Ink`) için pürüzsüz `/AP /N` oluşturur.
pub fn build_ink_appearance(
    tx: &mut DocumentTransaction<'_>,
    rect: [f32; 4],
    paths: &[Vec<[f32; 2]>],
    color_rgb: [f32; 3],
    border_width: f32,
    opacity: f32,
) -> Result<ObjectId, AnnotError> {
    let norm = normalize_rect(rect);
    let w = (norm[2] - norm[0]).max(4.0);
    let h = (norm[3] - norm[1]).max(4.0);

    let mut ops = Vec::new();
    ops.push(Operation::new("q", vec![]));
    ops.push(Operation::new("gs", vec![Object::Name(b"GS1".to_vec())]));
    push_rgb_stroke(&mut ops, color_rgb);
    ops.push(Operation::new(
        "w",
        vec![Object::Real(border_width.max(0.75) as f64)],
    ));
    ops.push(Operation::new("J", vec![Object::Integer(1)]));
    ops.push(Operation::new("j", vec![Object::Integer(1)]));

    for stroke in paths {
        if stroke.is_empty() {
            continue;
        }
        if stroke.len() == 1 {
            let lx = stroke[0][0] - norm[0];
            let ly = stroke[0][1] - norm[1];
            push_move(&mut ops, lx, ly);
            push_line(&mut ops, lx + 0.2, ly + 0.2);
        } else {
            push_move(&mut ops, stroke[0][0] - norm[0], stroke[0][1] - norm[1]);
            for pt in &stroke[1..] {
                push_line(&mut ops, pt[0] - norm[0], pt[1] - norm[1]);
            }
        }
        ops.push(Operation::new("S", vec![]));
    }

    ops.push(Operation::new("Q", vec![]));
    let mut resources = Dictionary::new();
    resources.set(
        "ExtGState",
        Object::Dictionary(make_extgstate_resource(opacity, None)),
    );
    make_form_xobject_in_tx(tx, w, h, ops, resources)
}

/// Geometrik şekiller (`/Line`, `/Square`, `/Circle`, `/Polygon`, `/PolyLine`) için `/AP /N` oluşturur.
#[allow(clippy::too_many_arguments)]
pub fn build_shape_appearance(
    tx: &mut DocumentTransaction<'_>,
    kind: AnnotationKind,
    rect: [f32; 4],
    line_points: Option<[f32; 4]>,
    vertices: &[[f32; 2]],
    line_endings: Option<[LineEndingStyle; 2]>,
    color_rgb: [f32; 3],
    interior_rgb: Option<[f32; 3]>,
    border_width: f32,
    opacity: f32,
) -> Result<ObjectId, AnnotError> {
    let norm = normalize_rect(rect);
    let w = (norm[2] - norm[0]).max(4.0);
    let h = (norm[3] - norm[1]).max(4.0);
    let bw = border_width.max(0.75);

    let mut ops = Vec::new();
    ops.push(Operation::new("q", vec![]));
    ops.push(Operation::new("gs", vec![Object::Name(b"GS1".to_vec())]));
    push_rgb_stroke(&mut ops, color_rgb);
    if let Some(fill) = interior_rgb {
        push_rgb_fill(&mut ops, fill);
    } else {
        push_rgb_fill(&mut ops, color_rgb);
    }
    ops.push(Operation::new("w", vec![Object::Real(bw as f64)]));
    ops.push(Operation::new("J", vec![Object::Integer(1)]));
    ops.push(Operation::new("j", vec![Object::Integer(1)]));

    let half = (bw * 0.5).min((w.min(h) * 0.25).max(0.25));
    match kind {
        AnnotationKind::Line => {
            let lp = line_points.unwrap_or([norm[0], norm[1], norm[2], norm[3]]);
            let p1 = [lp[0] - norm[0], lp[1] - norm[1]];
            let p2 = [lp[2] - norm[0], lp[3] - norm[1]];
            push_move(&mut ops, p1[0], p1[1]);
            push_line(&mut ops, p2[0], p2[1]);
            ops.push(Operation::new("S", vec![]));
            if let Some([le0, le1]) = line_endings {
                push_line_ending(&mut ops, p2, p1, le0, bw);
                push_line_ending(&mut ops, p1, p2, le1, bw);
            }
        }
        AnnotationKind::Square => {
            ops.push(Operation::new(
                "re",
                vec![
                    Object::Real(half as f64),
                    Object::Real(half as f64),
                    Object::Real((w - half * 2.0).max(1.0) as f64),
                    Object::Real((h - half * 2.0).max(1.0) as f64),
                ],
            ));
            ops.push(Operation::new(
                if interior_rgb.is_some() { "B" } else { "S" },
                vec![],
            ));
        }
        AnnotationKind::Circle => {
            let rx = (w * 0.5 - half).max(1.0);
            let ry = (h * 0.5 - half).max(1.0);
            push_circle_path(&mut ops, w * 0.5, h * 0.5, rx, ry);
            ops.push(Operation::new(
                if interior_rgb.is_some() { "B" } else { "S" },
                vec![],
            ));
        }
        AnnotationKind::Polygon | AnnotationKind::PolyLine
            if vertices.len() >= 2 => {
                push_move(&mut ops, vertices[0][0] - norm[0], vertices[0][1] - norm[1]);
                for pt in &vertices[1..] {
                    push_line(&mut ops, pt[0] - norm[0], pt[1] - norm[1]);
                }
                if kind == AnnotationKind::Polygon && vertices.len() >= 3 {
                    ops.push(Operation::new("h", vec![]));
                    ops.push(Operation::new(
                        if interior_rgb.is_some() { "B" } else { "S" },
                        vec![],
                    ));
                } else {
                    ops.push(Operation::new("S", vec![]));
                }
            }
        _ => {}
    }

    ops.push(Operation::new("Q", vec![]));
    let mut resources = Dictionary::new();
    resources.set(
        "ExtGState",
        Object::Dictionary(make_extgstate_resource(opacity, None)),
    );
    make_form_xobject_in_tx(tx, w, h, ops, resources)
}

/// Mesafe, çevre ve alan ölçümleri için boyut çizgileri + Türkçe ölçüm etiketli `/AP /N` üretir.
#[allow(clippy::too_many_arguments)]
pub fn build_measurement_appearance(
    tx: &mut DocumentTransaction<'_>,
    font_registry: &FontRegistry,
    kind: AnnotationKind,
    rect: [f32; 4],
    line_points: Option<[f32; 4]>,
    vertices: &[[f32; 2]],
    color_rgb: [f32; 3],
    interior_rgb: Option<[f32; 3]>,
    border_width: f32,
    opacity: f32,
    label_text: &str,
) -> Result<ObjectId, AnnotError> {
    let norm = normalize_rect(rect);
    let w = (norm[2] - norm[0]).max(12.0);
    let h = (norm[3] - norm[1]).max(12.0);
    let bw = border_width.max(1.2);

    let clean_label = normalize_nfc(label_text);
    let fsize = 9.5_f32;
    let resolved =
        font_registry.resolve_for_text("Liberation Sans", true, false, &clean_label)?;
    let shaped = shape_text_tr(&resolved.ttf_bytes, resolved.face_index, &clean_label, fsize)?;
    let used_glyphs = collect_used_glyphs(std::slice::from_ref(&shaped));
    let font_handle = embed_subset_font_in_tx(tx, &resolved, &used_glyphs, "F1".to_string())?;

    let mut ops = Vec::new();
    ops.push(Operation::new("q", vec![]));
    ops.push(Operation::new("gs", vec![Object::Name(b"GS1".to_vec())]));
    push_rgb_stroke(&mut ops, color_rgb);
    ops.push(Operation::new("w", vec![Object::Real(bw as f64)]));
    ops.push(Operation::new("J", vec![Object::Integer(1)]));
    ops.push(Operation::new("j", vec![Object::Integer(1)]));

    let mut label_anchor = [w * 0.5, h * 0.5];

    match kind {
        AnnotationKind::MeasureDistance => {
            if let Some(lp) = line_points {
                let p1 = [lp[0] - norm[0], lp[1] - norm[1]];
                let p2 = [lp[2] - norm[0], lp[3] - norm[1]];
                push_move(&mut ops, p1[0], p1[1]);
                push_line(&mut ops, p2[0], p2[1]);
                ops.push(Operation::new("S", vec![]));
                push_rgb_fill(&mut ops, color_rgb);
                push_line_ending(&mut ops, p2, p1, LineEndingStyle::OpenArrow, bw);
                push_line_ending(&mut ops, p1, p2, LineEndingStyle::OpenArrow, bw);
                push_line_ending(&mut ops, p2, p1, LineEndingStyle::Butt, bw);
                push_line_ending(&mut ops, p1, p2, LineEndingStyle::Butt, bw);
                label_anchor = [(p1[0] + p2[0]) * 0.5, (p1[1] + p2[1]) * 0.5];
            }
        }
        AnnotationKind::MeasurePerimeter | AnnotationKind::MeasureArea
            if vertices.len() >= 2 => {
                if kind == AnnotationKind::MeasureArea {
                    if let Some(fill) = interior_rgb {
                        push_rgb_fill(&mut ops, fill);
                    } else {
                        push_rgb_fill(&mut ops, color_rgb);
                    }
                }
                push_move(&mut ops, vertices[0][0] - norm[0], vertices[0][1] - norm[1]);
                let mut sum_x = vertices[0][0] - norm[0];
                let mut sum_y = vertices[0][1] - norm[1];
                for pt in &vertices[1..] {
                    let lx = pt[0] - norm[0];
                    let ly = pt[1] - norm[1];
                    push_line(&mut ops, lx, ly);
                    sum_x += lx;
                    sum_y += ly;
                }
                if kind == AnnotationKind::MeasureArea && vertices.len() >= 3 {
                    ops.push(Operation::new("h", vec![]));
                    // Alan dolgusu yarı saydam görünümle
                    ops.push(Operation::new("q", vec![]));
                    ops.push(Operation::new("gs", vec![Object::Name(b"GS2".to_vec())]));
                    ops.push(Operation::new("f", vec![]));
                    ops.push(Operation::new("Q", vec![]));

                    push_move(&mut ops, vertices[0][0] - norm[0], vertices[0][1] - norm[1]);
                    for pt in &vertices[1..] {
                        push_line(&mut ops, pt[0] - norm[0], pt[1] - norm[1]);
                    }
                    ops.push(Operation::new("h", vec![]));
                    ops.push(Operation::new("S", vec![]));
                } else {
                    ops.push(Operation::new("S", vec![]));
                }
                let n = vertices.len() as f32;
                label_anchor = [sum_x / n, sum_y / n];

                push_rgb_fill(&mut ops, color_rgb);
                for pt in vertices {
                    push_circle_path(&mut ops, pt[0] - norm[0], pt[1] - norm[1], 2.2, 2.2);
                    ops.push(Operation::new("f", vec![]));
                }
            }
        _ => {}
    }

    // Ölçüm etiketi hapı
    let pill_w = shaped.width_pt + 10.0;
    let pill_h = fsize + 6.0;
    let px = (label_anchor[0] - pill_w * 0.5).clamp(2.0, (w - pill_w - 2.0).max(2.0));
    let py = (label_anchor[1] - pill_h * 0.5).clamp(2.0, (h - pill_h - 2.0).max(2.0));
    push_rgb_fill(&mut ops, [0.98, 0.99, 1.0]);
    push_rgb_stroke(&mut ops, color_rgb);
    ops.push(Operation::new("w", vec![Object::Real(0.9)]));
    ops.push(Operation::new(
        "re",
        vec![
            Object::Real(px as f64),
            Object::Real(py as f64),
            Object::Real(pill_w as f64),
            Object::Real(pill_h as f64),
        ],
    ));
    ops.push(Operation::new("B", vec![]));

    push_rgb_fill(&mut ops, color_rgb);
    ops.push(Operation::new("BT", vec![]));
    ops.push(Operation::new(
        "Tf",
        vec![Object::Name(b"F1".to_vec()), Object::Real(fsize as f64)],
    ));
    ops.push(Operation::new(
        "Tm",
        vec![
            Object::Real(1.0),
            Object::Real(0.0),
            Object::Real(0.0),
            Object::Real(1.0),
            Object::Real((px + 5.0) as f64),
            Object::Real((py + 4.0) as f64),
        ],
    ));
    ops.push(Operation::new(
        "TJ",
        vec![encode_shaped_line_to_tj(&shaped, &font_handle)],
    ));
    ops.push(Operation::new("ET", vec![]));
    ops.push(Operation::new("Q", vec![]));

    let mut gs_map = make_extgstate_resource(opacity, None);
    let mut gs2 = Dictionary::new();
    gs2.set("Type", Object::Name(b"ExtGState".to_vec()));
    gs2.set("ca", Object::Real((opacity * 0.22).clamp(0.05, 0.45) as f64));
    gs2.set("CA", Object::Real(opacity.clamp(0.1, 1.0) as f64));
    gs_map.set("GS2", Object::Dictionary(gs2));

    let mut font_map = Dictionary::new();
    font_map.set("F1", Object::Reference(font_handle.font_obj_id));
    let mut resources = Dictionary::new();
    resources.set("Font", Object::Dictionary(font_map));
    resources.set("ExtGState", Object::Dictionary(gs_map));

    make_form_xobject_in_tx(tx, w, h, ops, resources)
}

/// Türkçe yerelleştirilmiş dinamik damga ("ONAYLANDI", "TASLAK" vb.) `/AP /N` akışı oluşturur.
/// Dönen değer `(ap_id, bbox_rect)` olup açı verilmişse çerçeveyi kesmeyecek dikdörtgeni döner.
#[allow(clippy::too_many_arguments)]
pub fn build_dynamic_stamp_appearance(
    tx: &mut DocumentTransaction<'_>,
    font_registry: &FontRegistry,
    preset: DynamicStampPreset,
    title_override: Option<&str>,
    reviewer_name: Option<&str>,
    include_datetime: bool,
    base_rect: [f32; 4],
    color_rgb: [f32; 3],
    opacity: f32,
    angle_deg: f32,
) -> Result<(ObjectId, [f32; 4], String), AnnotError> {
    let base = normalize_rect(base_rect);
    let w0 = (base[2] - base[0]).max(120.0);
    let h0 = (base[3] - base[1]).max(42.0);
    let cx = (base[0] + base[2]) * 0.5;
    let cy = (base[1] + base[3]) * 0.5;

    let title = normalize_nfc(
        title_override
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| preset.default_title_tr()),
    );
    let subtitle = {
        let mut parts = Vec::new();
        if let Some(name) = reviewer_name.filter(|s| !s.trim().is_empty()) {
            parts.push(normalize_nfc(name.trim()));
        }
        if include_datetime {
            parts.push(format_datetime_tr(Local::now().naive_local()));
        }
        parts.join(" • ")
    };

    let mut all_text = title.clone();
    if !subtitle.is_empty() {
        all_text.push(' ');
        all_text.push_str(&subtitle);
    }

    let bold_font = font_registry.resolve_for_text("Liberation Sans", true, false, &all_text)?;
    let title_size = (h0 * 0.36).clamp(11.0, 24.0);
    let sub_size = (h0 * 0.17).clamp(7.0, 11.0);

    let title_line = shape_text_tr(&bold_font.ttf_bytes, bold_font.face_index, &title, title_size)?;
    let sub_line = if subtitle.is_empty() {
        None
    } else {
        Some(shape_text_tr(
            &bold_font.ttf_bytes,
            bold_font.face_index,
            &subtitle,
            sub_size,
        )?)
    };

    let mut lines_for_glyphs = vec![title_line.clone()];
    if let Some(sl) = &sub_line {
        lines_for_glyphs.push(sl.clone());
    }
    let used_glyphs = collect_used_glyphs(&lines_for_glyphs);
    let font_handle =
        embed_subset_font_in_tx(tx, &bold_font, &used_glyphs, "F1".to_string())?;

    let theta = angle_deg.to_radians();
    let cos_t = theta.cos();
    let sin_t = theta.sin();
    let bw = (w0 * cos_t.abs() + h0 * sin_t.abs()).max(10.0);
    let bh = (w0 * sin_t.abs() + h0 * cos_t.abs()).max(10.0);
    let final_rect = [cx - bw * 0.5, cy - bh * 0.5, cx + bw * 0.5, cy + bh * 0.5];

    let e = bw * 0.5 - (w0 * 0.5) * cos_t + (h0 * 0.5) * sin_t;
    let f = bh * 0.5 - (w0 * 0.5) * sin_t - (h0 * 0.5) * cos_t;

    let bg_tint = [
        (color_rgb[0] * 0.12 + 0.88).clamp(0.0, 1.0),
        (color_rgb[1] * 0.12 + 0.88).clamp(0.0, 1.0),
        (color_rgb[2] * 0.12 + 0.88).clamp(0.0, 1.0),
    ];

    let mut ops = Vec::new();
    ops.push(Operation::new("q", vec![]));
    ops.push(Operation::new("gs", vec![Object::Name(b"GS1".to_vec())]));
    ops.push(Operation::new(
        "cm",
        vec![
            Object::Real(cos_t as f64),
            Object::Real(sin_t as f64),
            Object::Real(-sin_t as f64),
            Object::Real(cos_t as f64),
            Object::Real(e as f64),
            Object::Real(f as f64),
        ],
    ));

    // Çift kenarlıklı profesyonel damga çerçevesi
    push_rgb_fill(&mut ops, bg_tint);
    push_rgb_stroke(&mut ops, color_rgb);
    ops.push(Operation::new("w", vec![Object::Real(2.2)]));
    ops.push(Operation::new(
        "re",
        vec![
            Object::Real(2.0),
            Object::Real(2.0),
            Object::Real((w0 - 4.0) as f64),
            Object::Real((h0 - 4.0) as f64),
        ],
    ));
    ops.push(Operation::new("B", vec![]));

    ops.push(Operation::new("w", vec![Object::Real(0.9)]));
    ops.push(Operation::new(
        "re",
        vec![
            Object::Real(5.0),
            Object::Real(5.0),
            Object::Real((w0 - 10.0) as f64),
            Object::Real((h0 - 10.0) as f64),
        ],
    ));
    ops.push(Operation::new("S", vec![]));

    push_rgb_fill(&mut ops, color_rgb);
    let tx_title = ((w0 - title_line.width_pt) * 0.5).max(8.0);
    let ty_title = if sub_line.is_some() {
        h0 * 0.48
    } else {
        (h0 - title_size * 0.72) * 0.5
    };
    ops.push(Operation::new("BT", vec![]));
    ops.push(Operation::new(
        "Tf",
        vec![Object::Name(b"F1".to_vec()), Object::Real(title_size as f64)],
    ));
    ops.push(Operation::new(
        "Tm",
        vec![
            Object::Real(1.0),
            Object::Real(0.0),
            Object::Real(0.0),
            Object::Real(1.0),
            Object::Real(tx_title as f64),
            Object::Real(ty_title as f64),
        ],
    ));
    ops.push(Operation::new(
        "TJ",
        vec![encode_shaped_line_to_tj(&title_line, &font_handle)],
    ));
    ops.push(Operation::new("ET", vec![]));

    if let Some(sl) = &sub_line {
        let tx_sub = ((w0 - sl.width_pt) * 0.5).max(8.0);
        let ty_sub = h0 * 0.21;
        ops.push(Operation::new("BT", vec![]));
        ops.push(Operation::new(
            "Tf",
            vec![Object::Name(b"F1".to_vec()), Object::Real(sub_size as f64)],
        ));
        ops.push(Operation::new(
            "Tm",
            vec![
                Object::Real(1.0),
                Object::Real(0.0),
                Object::Real(0.0),
                Object::Real(1.0),
                Object::Real(tx_sub as f64),
                Object::Real(ty_sub as f64),
            ],
        ));
        ops.push(Operation::new(
            "TJ",
            vec![encode_shaped_line_to_tj(sl, &font_handle)],
        ));
        ops.push(Operation::new("ET", vec![]));
    }

    ops.push(Operation::new("Q", vec![]));

    let mut font_map = Dictionary::new();
    font_map.set("F1", Object::Reference(font_handle.font_obj_id));
    let mut resources = Dictionary::new();
    resources.set("Font", Object::Dictionary(font_map));
    resources.set(
        "ExtGState",
        Object::Dictionary(make_extgstate_resource(opacity, None)),
    );

    let ap_id = make_form_xobject_in_tx(tx, bw, bh, ops, resources)?;
    let contents_summary = if subtitle.is_empty() {
        title
    } else {
        format!("{title} — {subtitle}")
    };
    Ok((ap_id, final_rect, contents_summary))
}

/// Özel görsel damga (PNG/JPEG/BMP/WebP/TIFF + şeffaflık `/SMask`) için `/AP /N` akışı oluşturur.
pub fn build_image_stamp_appearance(
    tx: &mut DocumentTransaction<'_>,
    image_bytes: &[u8],
    base_rect: [f32; 4],
    opacity: f32,
    angle_deg: f32,
) -> Result<(ObjectId, [f32; 4]), AnnotError> {
    let dyn_img = image::load_from_memory(image_bytes)
        .map_err(|e| AnnotError::ImageDecode(format!("Damga görseli okunamadı: {e}")))?;
    let base = normalize_rect(base_rect);
    let w0 = (base[2] - base[0]).max(24.0);
    let h0 = (base[3] - base[1]).max(24.0);
    let cx = (base[0] + base[2]) * 0.5;
    let cy = (base[1] + base[3]) * 0.5;

    let img_id = embed_rgba_image_xobject_in_tx(tx, &dyn_img)?;

    let theta = angle_deg.to_radians();
    let cos_t = theta.cos();
    let sin_t = theta.sin();
    let bw = (w0 * cos_t.abs() + h0 * sin_t.abs()).max(10.0);
    let bh = (w0 * sin_t.abs() + h0 * cos_t.abs()).max(10.0);
    let final_rect = [cx - bw * 0.5, cy - bh * 0.5, cx + bw * 0.5, cy + bh * 0.5];

    let e = bw * 0.5 - (w0 * 0.5) * cos_t + (h0 * 0.5) * sin_t;
    let f = bh * 0.5 - (w0 * 0.5) * sin_t - (h0 * 0.5) * cos_t;

    let ops = vec![
        Operation::new("q", vec![]),
        Operation::new("gs", vec![Object::Name(b"GS1".to_vec())]),
        Operation::new(
            "cm",
            vec![
                Object::Real(cos_t as f64),
                Object::Real(sin_t as f64),
                Object::Real(-sin_t as f64),
                Object::Real(cos_t as f64),
                Object::Real(e as f64),
                Object::Real(f as f64),
            ],
        ),
        Operation::new(
            "cm",
            vec![
                Object::Real(w0 as f64),
                Object::Real(0.0),
                Object::Real(0.0),
                Object::Real(h0 as f64),
                Object::Real(0.0),
                Object::Real(0.0),
            ],
        ),
        Operation::new("Do", vec![Object::Name(b"Im1".to_vec())]),
        Operation::new("Q", vec![]),
    ];

    let mut xobj_map = Dictionary::new();
    xobj_map.set("Im1", Object::Reference(img_id));
    let mut resources = Dictionary::new();
    resources.set("XObject", Object::Dictionary(xobj_map));
    resources.set(
        "ExtGState",
        Object::Dictionary(make_extgstate_resource(opacity, None)),
    );

    let ap_id = make_form_xobject_in_tx(tx, bw, bh, ops, resources)?;
    Ok((ap_id, final_rect))
}

/// Sayfa üzeri dosya eki (`/FileAttachment`) ataç simgesi için `/AP /N` oluşturur.
pub fn build_attachment_icon_appearance(
    tx: &mut DocumentTransaction<'_>,
    color_rgb: [f32; 3],
    opacity: f32,
) -> Result<ObjectId, AnnotError> {
    let w = 22.0_f32;
    let h = 22.0_f32;
    let mut ops = Vec::new();
    ops.push(Operation::new("q", vec![]));
    ops.push(Operation::new("gs", vec![Object::Name(b"GS1".to_vec())]));

    push_rgb_fill(&mut ops, [0.95, 0.97, 1.0]);
    push_rgb_stroke(&mut ops, color_rgb);
    ops.push(Operation::new("w", vec![Object::Real(1.2)]));
    ops.push(Operation::new("re", vec![1.0.into(), 1.0.into(), 20.0.into(), 20.0.into()]));
    ops.push(Operation::new("B", vec![]));

    ops.push(Operation::new("w", vec![Object::Real(1.5)]));
    ops.push(Operation::new("J", vec![Object::Integer(1)]));
    ops.push(Operation::new("j", vec![Object::Integer(1)]));
    push_move(&mut ops, 8.5, 6.0);
    push_line(&mut ops, 8.5, 15.0);
    push_curve(&mut ops, 8.5, 18.0, 14.0, 18.0, 14.0, 15.0);
    push_line(&mut ops, 14.0, 7.0);
    push_curve(&mut ops, 14.0, 4.5, 10.5, 4.5, 10.5, 7.0);
    push_line(&mut ops, 10.5, 13.5);
    ops.push(Operation::new("S", vec![]));
    ops.push(Operation::new("Q", vec![]));

    let mut resources = Dictionary::new();
    resources.set(
        "ExtGState",
        Object::Dictionary(make_extgstate_resource(opacity, None)),
    );
    make_form_xobject_in_tx(tx, w, h, ops, resources)
}

fn embed_rgba_image_xobject_in_tx(
    tx: &mut DocumentTransaction<'_>,
    dyn_img: &DynamicImage,
) -> Result<ObjectId, AnnotError> {
    let rgba = dyn_img.to_rgba8();
    let (w, h) = rgba.dimensions();
    let mut rgb_raw = Vec::with_capacity((w * h * 3) as usize);
    let mut alpha_raw = Vec::with_capacity((w * h) as usize);
    let mut has_alpha = false;

    for px in rgba.pixels() {
        rgb_raw.push(px[0]);
        rgb_raw.push(px[1]);
        rgb_raw.push(px[2]);
        alpha_raw.push(px[3]);
        if px[3] < 255 {
            has_alpha = true;
        }
    }

    let mut enc_rgb = ZlibEncoder::new(Vec::new(), Compression::default());
    enc_rgb.write_all(&rgb_raw)?;
    let comp_rgb = enc_rgb.finish()?;

    let mut img_dict = Dictionary::new();
    img_dict.set("Type", Object::Name(b"XObject".to_vec()));
    img_dict.set("Subtype", Object::Name(b"Image".to_vec()));
    img_dict.set("Width", Object::Integer(w as i64));
    img_dict.set("Height", Object::Integer(h as i64));
    img_dict.set("ColorSpace", Object::Name(b"DeviceRGB".to_vec()));
    img_dict.set("BitsPerComponent", Object::Integer(8));
    img_dict.set("Filter", Object::Name(b"FlateDecode".to_vec()));

    if has_alpha {
        let mut enc_a = ZlibEncoder::new(Vec::new(), Compression::default());
        enc_a.write_all(&alpha_raw)?;
        let comp_a = enc_a.finish()?;
        let mut smask_dict = Dictionary::new();
        smask_dict.set("Type", Object::Name(b"XObject".to_vec()));
        smask_dict.set("Subtype", Object::Name(b"Image".to_vec()));
        smask_dict.set("Width", Object::Integer(w as i64));
        smask_dict.set("Height", Object::Integer(h as i64));
        smask_dict.set("ColorSpace", Object::Name(b"DeviceGray".to_vec()));
        smask_dict.set("BitsPerComponent", Object::Integer(8));
        smask_dict.set("Filter", Object::Name(b"FlateDecode".to_vec()));
        let smask_id = tx.add_object(Stream::new(smask_dict, comp_a));
        img_dict.set("SMask", Object::Reference(smask_id));
    }

    Ok(tx.add_object(Stream::new(img_dict, comp_rgb)))
}

fn contrast_text_rgb(bg: [f32; 3], fallback_border: [f32; 3]) -> [f32; 3] {
    let lum = 0.2126 * bg[0] + 0.7152 * bg[1] + 0.0722 * bg[2];
    if lum > 0.55 {
        if 0.2126 * fallback_border[0] + 0.7152 * fallback_border[1] + 0.0722 * fallback_border[2]
            < 0.4
        {
            fallback_border
        } else {
            [0.08, 0.1, 0.15]
        }
    } else {
        [0.98, 0.98, 0.99]
    }
}
