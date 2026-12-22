use std::collections::HashSet;
use std::io::Write;

use flate2::write::ZlibEncoder;
use flate2::Compression;
use image::{DynamicImage, GenericImageView, ImageFormat};
use lopdf::content::Operation;
use lopdf::{Dictionary, Document, Object, ObjectId, Stream};
use odak_core::{DocumentTransaction, PdfSession};
use serde::{Deserialize, Serialize};

use crate::ast::{
    invert_mat, is_identity_mat, mat_mul, parse_page_editable_model, PageEditableModel,
};
use crate::error::EditError;
use crate::links_media::normalize_rect;
use crate::text_edit::{add_resource_to_page_tx, decode_page_ops_in_tx, write_page_ops_in_tx};

/// Çoklu nesne hizalama ve dağıtma kipleri.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AlignmentKind {
    Left,
    CenterH,
    Right,
    Top,
    CenterV,
    Bottom,
    DistributeH,
    DistributeV,
}

/// Sayfaya eklenecek vektör şekil türü.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum VectorShapeKind {
    Rectangle,
    Ellipse,
    Line,
    Arrow,
}

/// Yeni vektör çizim şekli özellikleri.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VectorShapeSpec {
    pub kind: VectorShapeKind,
    pub rect: [f32; 4],
    pub fill_rgb: Option<[f32; 3]>,
    pub stroke_rgb: [f32; 3],
    pub line_width: f32,
    pub opacity: f32,
}

/// Sayfaya yerel görsel (PNG/JPEG/WebP/BMP/TIFF) gömer (şeffaflık varsa `/SMask` üretir).
pub fn insert_image(
    session: &mut PdfSession,
    page_number: u32,
    image_bytes: &[u8],
    rect: [f32; 4],
) -> Result<PageEditableModel, EditError> {
    let page_id = session.page_object_id(page_number)?;
    let norm = normalize_rect(rect);
    let dyn_img = image::load_from_memory(image_bytes)
        .map_err(|e| EditError::ImageError(format!("Görsel okunamadı: {e}")))?;

    session.apply_mutation_with::<_, _, EditError>("Görsel ekle", |tx| {
        let img_id = embed_image_xobject_in_tx(tx, &dyn_img)?;
        let res_name = add_resource_to_page_tx(
            tx,
            page_id,
            b"XObject",
            "Im",
            Object::Reference(img_id),
        )?;

        let w = (norm[2] - norm[0]).max(4.0);
        let h = (norm[3] - norm[1]).max(4.0);
        let mut ops = decode_page_ops_in_tx(tx, page_id)?;
        ops.push(Operation::new("q", vec![]));
        ops.push(Operation::new(
            "cm",
            vec![
                Object::Real(w as f64),
                0.into(),
                0.into(),
                Object::Real(h as f64),
                Object::Real(norm[0] as f64),
                Object::Real(norm[1] as f64),
            ],
        ));
        ops.push(Operation::new(
            "Do",
            vec![Object::Name(res_name.into_bytes())],
        ));
        ops.push(Operation::new("Q", vec![]));
        write_page_ops_in_tx(tx, page_id, &ops)?;
        Ok(())
    })?;

    parse_page_editable_model(&session.doc, page_number)
}

/// Sayfadaki bir görseli taşır, yeniden boyutlandırır ve/veya döndürür.
pub fn transform_image(
    session: &mut PdfSession,
    page_number: u32,
    node_id: &str,
    new_rect: [f32; 4],
    rotation_deg: f32,
) -> Result<PageEditableModel, EditError> {
    let model = parse_page_editable_model(&session.doc, page_number)?;
    let img = model
        .images
        .iter()
        .find(|i| i.node_id == node_id)
        .ok_or_else(|| EditError::NodeNotFound(node_id.to_string()))?
        .clone();

    let page_id = session.page_object_id(page_number)?;
    let norm = normalize_rect(new_rect);
    let w = (norm[2] - norm[0]).max(4.0);
    let h = (norm[3] - norm[1]).max(4.0);
    let cx = (norm[0] + norm[2]) * 0.5;
    let cy = (norm[1] + norm[3]) * 0.5;

    let rad = rotation_deg.to_radians();
    let cos_a = rad.cos();
    let sin_a = rad.sin();
    // [0..1] birim kareyi (-0.5,-0.5)..(0.5,0.5) merkezleyip ölçekle, döndür ve (cx, cy)'ye taşı
    let scale_m = [w, 0.0, 0.0, h, -w * 0.5, -h * 0.5];
    let rot_m = [cos_a, sin_a, -sin_a, cos_a, cx, cy];
    let world_m = mat_mul(scale_m, rot_m);

    let local_m = if is_identity_mat(img.enclosing_ctm) {
        world_m
    } else if let Some(inv) = invert_mat(img.enclosing_ctm) {
        mat_mul(world_m, inv)
    } else {
        world_m
    };

    session.apply_mutation_with::<_, _, EditError>("Görseli dönüştür", |tx| {
        let mut ops = decode_page_ops_in_tx(tx, page_id)?;
        if img.op_end > ops.len() || img.op_start >= img.op_end {
            return Err(EditError::StreamParse("Görsel işlem aralığı geçersiz.".into()));
        }
        let replacement = vec![
            Operation::new("q", vec![]),
            Operation::new(
                "cm",
                local_m.iter().map(|&v| Object::Real(v as f64)).collect(),
            ),
            Operation::new(
                "Do",
                vec![Object::Name(img.xobject_name.as_bytes().to_vec())],
            ),
            Operation::new("Q", vec![]),
        ];
        ops.splice(img.op_start..img.op_end, replacement);
        write_page_ops_in_tx(tx, page_id, &ops)?;
        Ok(())
    })?;

    parse_page_editable_model(&session.doc, page_number)
}

/// Görsel akışını normalize edilmiş `[u0, v0, u1, v1]` (sol-üst kökenli `0..1`) çerçevesine göre
/// gerçekten kırpar ve sayfa yerleşimini günceller.
pub fn crop_image(
    session: &mut PdfSession,
    page_number: u32,
    node_id: &str,
    crop_uv: [f32; 4],
) -> Result<PageEditableModel, EditError> {
    let model = parse_page_editable_model(&session.doc, page_number)?;
    let img = model
        .images
        .iter()
        .find(|i| i.node_id == node_id)
        .ok_or_else(|| EditError::NodeNotFound(node_id.to_string()))?
        .clone();

    let u0 = crop_uv[0].clamp(0.0, 0.98);
    let v0 = crop_uv[1].clamp(0.0, 0.98);
    let u1 = crop_uv[2].clamp(u0 + 0.01, 1.0);
    let v1 = crop_uv[3].clamp(v0 + 0.01, 1.0);

    let decoded = decode_pdf_image_xobject(&session.doc, img.xobject_id)?;
    let (iw, ih) = decoded.dimensions();
    let px_x = ((u0 * iw as f32).floor() as u32).min(iw.saturating_sub(1));
    let px_y = ((v0 * ih as f32).floor() as u32).min(ih.saturating_sub(1));
    let px_w = (((u1 - u0) * iw as f32).round() as u32)
        .max(1)
        .min(iw - px_x);
    let px_h = (((v1 - v0) * ih as f32).round() as u32)
        .max(1)
        .min(ih - px_y);
    let cropped = decoded.crop_imm(px_x, px_y, px_w, px_h);

    let old_w = img.bbox[2] - img.bbox[0];
    let old_h = img.bbox[3] - img.bbox[1];
    let new_rect = [
        img.bbox[0] + u0 * old_w,
        img.bbox[1] + (1.0 - v1) * old_h,
        img.bbox[0] + u1 * old_w,
        img.bbox[1] + (1.0 - v0) * old_h,
    ];

    let page_id = session.page_object_id(page_number)?;
    session.apply_mutation_with::<_, _, EditError>("Görseli kırp", |tx| {
        let new_img_id = embed_image_xobject_in_tx(tx, &cropped)?;
        let res_name = add_resource_to_page_tx(
            tx,
            page_id,
            b"XObject",
            "Im",
            Object::Reference(new_img_id),
        )?;

        let mut ops = decode_page_ops_in_tx(tx, page_id)?;
        let w = (new_rect[2] - new_rect[0]).max(2.0);
        let h = (new_rect[3] - new_rect[1]).max(2.0);
        let world_m = [w, 0.0, 0.0, h, new_rect[0], new_rect[1]];
        let local_m = if is_identity_mat(img.enclosing_ctm) {
            world_m
        } else if let Some(inv) = invert_mat(img.enclosing_ctm) {
            mat_mul(world_m, inv)
        } else {
            world_m
        };

        let replacement = vec![
            Operation::new("q", vec![]),
            Operation::new(
                "cm",
                local_m.iter().map(|&v| Object::Real(v as f64)).collect(),
            ),
            Operation::new("Do", vec![Object::Name(res_name.into_bytes())]),
            Operation::new("Q", vec![]),
        ];
        ops.splice(img.op_start..img.op_end, replacement);
        write_page_ops_in_tx(tx, page_id, &ops)?;
        Ok(())
    })?;

    parse_page_editable_model(&session.doc, page_number)
}

/// Mevcut bir sayfa görselini konumunu koruyarak yeni görsel baytlarıyla değiştirir.
pub fn replace_image(
    session: &mut PdfSession,
    page_number: u32,
    node_id: &str,
    new_image_bytes: &[u8],
) -> Result<PageEditableModel, EditError> {
    let model = parse_page_editable_model(&session.doc, page_number)?;
    let img = model
        .images
        .iter()
        .find(|i| i.node_id == node_id)
        .ok_or_else(|| EditError::NodeNotFound(node_id.to_string()))?
        .clone();

    let dyn_img = image::load_from_memory(new_image_bytes)
        .map_err(|e| EditError::ImageError(format!("Yeni görsel okunamadı: {e}")))?;
    let page_id = session.page_object_id(page_number)?;

    session.apply_mutation_with::<_, _, EditError>("Görseli değiştir", |tx| {
        let new_img_id = embed_image_xobject_in_tx(tx, &dyn_img)?;
        let res_name = add_resource_to_page_tx(
            tx,
            page_id,
            b"XObject",
            "Im",
            Object::Reference(new_img_id),
        )?;

        let mut ops = decode_page_ops_in_tx(tx, page_id)?;
        for op in &mut ops[img.op_start..img.op_end] {
            if op.operator == "Do" {
                op.operands = vec![Object::Name(res_name.clone().into_bytes())];
            }
        }
        write_page_ops_in_tx(tx, page_id, &ops)?;
        Ok(())
    })?;

    parse_page_editable_model(&session.doc, page_number)
}

/// Sayfaya vektör çizim şekli (dikdörtgen, elips, çizgi veya ok) ekler.
pub fn insert_vector_shape(
    session: &mut PdfSession,
    page_number: u32,
    spec: &VectorShapeSpec,
) -> Result<PageEditableModel, EditError> {
    let page_id = session.page_object_id(page_number)?;
    let r = normalize_rect(spec.rect);
    let x = r[0];
    let y = r[1];
    let w = (r[2] - r[0]).max(2.0);
    let h = (r[3] - r[1]).max(2.0);

    session.apply_mutation_with::<_, _, EditError>("Vektör şekil ekle", |tx| {
        let mut ops = decode_page_ops_in_tx(tx, page_id)?;
        ops.push(Operation::new("q", vec![]));

        if spec.opacity < 0.999 {
            let mut gs = Dictionary::new();
            gs.set("Type", Object::Name(b"ExtGState".to_vec()));
            gs.set("ca", Object::Real(spec.opacity.clamp(0.05, 1.0) as f64));
            gs.set("CA", Object::Real(spec.opacity.clamp(0.05, 1.0) as f64));
            let gs_id = tx.add_object(gs);
            let gs_name = add_resource_to_page_tx(
                tx,
                page_id,
                b"ExtGState",
                "GS",
                Object::Reference(gs_id),
            )?;
            ops.push(Operation::new(
                "gs",
                vec![Object::Name(gs_name.into_bytes())],
            ));
        }

        ops.push(Operation::new(
            "RG",
            vec![
                Object::Real(spec.stroke_rgb[0] as f64),
                Object::Real(spec.stroke_rgb[1] as f64),
                Object::Real(spec.stroke_rgb[2] as f64),
            ],
        ));
        ops.push(Operation::new(
            "w",
            vec![Object::Real(spec.line_width.max(0.5) as f64)],
        ));
        if let Some(fill) = spec.fill_rgb {
            ops.push(Operation::new(
                "rg",
                vec![
                    Object::Real(fill[0] as f64),
                    Object::Real(fill[1] as f64),
                    Object::Real(fill[2] as f64),
                ],
            ));
        }

        match spec.kind {
            VectorShapeKind::Rectangle => {
                ops.push(Operation::new(
                    "re",
                    vec![
                        Object::Real(x as f64),
                        Object::Real(y as f64),
                        Object::Real(w as f64),
                        Object::Real(h as f64),
                    ],
                ));
                ops.push(Operation::new(
                    if spec.fill_rgb.is_some() { "B" } else { "S" },
                    vec![],
                ));
            }
            VectorShapeKind::Ellipse => {
                let cx = x + w * 0.5;
                let cy = y + h * 0.5;
                let rx = w * 0.5;
                let ry = h * 0.5;
                let k = 0.552_284_8;
                let kx = rx * k;
                let ky = ry * k;
                ops.push(Operation::new(
                    "m",
                    vec![Object::Real((cx + rx) as f64), Object::Real(cy as f64)],
                ));
                ops.push(Operation::new(
                    "c",
                    vec![
                        Object::Real((cx + rx) as f64),
                        Object::Real((cy + ky) as f64),
                        Object::Real((cx + kx) as f64),
                        Object::Real((cy + ry) as f64),
                        Object::Real(cx as f64),
                        Object::Real((cy + ry) as f64),
                    ],
                ));
                ops.push(Operation::new(
                    "c",
                    vec![
                        Object::Real((cx - kx) as f64),
                        Object::Real((cy + ry) as f64),
                        Object::Real((cx - rx) as f64),
                        Object::Real((cy + ky) as f64),
                        Object::Real((cx - rx) as f64),
                        Object::Real(cy as f64),
                    ],
                ));
                ops.push(Operation::new(
                    "c",
                    vec![
                        Object::Real((cx - rx) as f64),
                        Object::Real((cy - ky) as f64),
                        Object::Real((cx - kx) as f64),
                        Object::Real((cy - ry) as f64),
                        Object::Real(cx as f64),
                        Object::Real((cy - ry) as f64),
                    ],
                ));
                ops.push(Operation::new(
                    "c",
                    vec![
                        Object::Real((cx + kx) as f64),
                        Object::Real((cy - ry) as f64),
                        Object::Real((cx + rx) as f64),
                        Object::Real((cy - ky) as f64),
                        Object::Real((cx + rx) as f64),
                        Object::Real(cy as f64),
                    ],
                ));
                ops.push(Operation::new("h", vec![]));
                ops.push(Operation::new(
                    if spec.fill_rgb.is_some() { "B" } else { "S" },
                    vec![],
                ));
            }
            VectorShapeKind::Line => {
                ops.push(Operation::new(
                    "m",
                    vec![Object::Real(spec.rect[0] as f64), Object::Real(spec.rect[1] as f64)],
                ));
                ops.push(Operation::new(
                    "l",
                    vec![Object::Real(spec.rect[2] as f64), Object::Real(spec.rect[3] as f64)],
                ));
                ops.push(Operation::new("S", vec![]));
            }
            VectorShapeKind::Arrow => {
                let x0 = spec.rect[0];
                let y0 = spec.rect[1];
                let x1 = spec.rect[2];
                let y1 = spec.rect[3];
                let dx = x1 - x0;
                let dy = y1 - y0;
                let angle = dy.atan2(dx);
                let head_len = (spec.line_width * 4.5).clamp(8.0, 22.0);
                let spread = 0.45f32;
                let ax1 = x1 - head_len * (angle - spread).cos();
                let ay1 = y1 - head_len * (angle - spread).sin();
                let ax2 = x1 - head_len * (angle + spread).cos();
                let ay2 = y1 - head_len * (angle + spread).sin();

                ops.push(Operation::new(
                    "m",
                    vec![Object::Real(x0 as f64), Object::Real(y0 as f64)],
                ));
                ops.push(Operation::new(
                    "l",
                    vec![Object::Real(x1 as f64), Object::Real(y1 as f64)],
                ));
                ops.push(Operation::new(
                    "m",
                    vec![Object::Real(ax1 as f64), Object::Real(ay1 as f64)],
                ));
                ops.push(Operation::new(
                    "l",
                    vec![Object::Real(x1 as f64), Object::Real(y1 as f64)],
                ));
                ops.push(Operation::new(
                    "l",
                    vec![Object::Real(ax2 as f64), Object::Real(ay2 as f64)],
                ));
                ops.push(Operation::new("S", vec![]));
            }
        }

        ops.push(Operation::new("Q", vec![]));
        write_page_ops_in_tx(tx, page_id, &ops)?;
        Ok(())
    })?;

    parse_page_editable_model(&session.doc, page_number)
}

/// Sayfadaki bir vektör yol nesnesini kendi merkezi etrafında ölçekler, döndürür ve öteler.
#[allow(clippy::too_many_arguments)]
pub fn transform_path(
    session: &mut PdfSession,
    page_number: u32,
    node_id: &str,
    dx: f32,
    dy: f32,
    scale_x: f32,
    scale_y: f32,
    rotation_deg: f32,
) -> Result<PageEditableModel, EditError> {
    let model = parse_page_editable_model(&session.doc, page_number)?;
    let path = model
        .paths
        .iter()
        .find(|p| p.node_id == node_id)
        .ok_or_else(|| EditError::NodeNotFound(node_id.to_string()))?
        .clone();

    let cx = (path.bbox[0] + path.bbox[2]) * 0.5;
    let cy = (path.bbox[1] + path.bbox[3]) * 0.5;
    let rad = rotation_deg.to_radians();
    let cos_a = rad.cos();
    let sin_a = rad.sin();

    let m_to_origin = [1.0, 0.0, 0.0, 1.0, -cx, -cy];
    let m_scale = [scale_x.max(0.05), 0.0, 0.0, scale_y.max(0.05), 0.0, 0.0];
    let m_rot = [cos_a, sin_a, -sin_a, cos_a, cx + dx, cy + dy];
    let world_transform = mat_mul(m_to_origin, mat_mul(m_scale, m_rot));

    let local_m = if is_identity_mat(path.enclosing_ctm) {
        world_transform
    } else if let Some(inv) = invert_mat(path.enclosing_ctm) {
        mat_mul(
            path.enclosing_ctm,
            mat_mul(world_transform, inv),
        )
    } else {
        world_transform
    };

    let page_id = session.page_object_id(page_number)?;
    session.apply_mutation_with::<_, _, EditError>("Vektör nesnesini dönüştür", |tx| {
        let mut ops = decode_page_ops_in_tx(tx, page_id)?;
        if path.op_end > ops.len() || path.op_start >= path.op_end {
            return Err(EditError::StreamParse("Vektör yol aralığı geçersiz.".into()));
        }
        let inner: Vec<Operation> = ops[path.op_start..path.op_end].to_vec();
        let mut wrapped = Vec::with_capacity(inner.len() + 3);
        wrapped.push(Operation::new("q", vec![]));
        wrapped.push(Operation::new(
            "cm",
            local_m.iter().map(|&v| Object::Real(v as f64)).collect(),
        ));
        wrapped.extend(inner);
        wrapped.push(Operation::new("Q", vec![]));
        ops.splice(path.op_start..path.op_end, wrapped);
        write_page_ops_in_tx(tx, page_id, &ops)?;
        Ok(())
    })?;

    parse_page_editable_model(&session.doc, page_number)
}

/// Sayfadaki bir paragraf, görsel veya vektör şekli içerik akışından kaldırır.
pub fn delete_object(
    session: &mut PdfSession,
    page_number: u32,
    node_id: &str,
) -> Result<PageEditableModel, EditError> {
    let model = parse_page_editable_model(&session.doc, page_number)?;
    let span = find_node_span(&model, node_id)
        .ok_or_else(|| EditError::NodeNotFound(node_id.to_string()))?;

    let page_id = session.page_object_id(page_number)?;
    session.apply_mutation_with::<_, _, EditError>("Sayfa nesnesini sil", |tx| {
        let mut ops = decode_page_ops_in_tx(tx, page_id)?;
        if span.op_end <= ops.len() && span.op_start < span.op_end {
            ops.drain(span.op_start..span.op_end);
        }
        write_page_ops_in_tx(tx, page_id, &ops)?;
        Ok(())
    })?;

    parse_page_editable_model(&session.doc, page_number)
}

/// Seçilen birden çok nesneyi (paragraf, görsel, vektör şekil) yatay/dikey hizalar veya dağıtır.
pub fn align_objects(
    session: &mut PdfSession,
    page_number: u32,
    node_ids: &[String],
    alignment: AlignmentKind,
) -> Result<PageEditableModel, EditError> {
    if node_ids.len() < 2 {
        return Err(EditError::NodeNotFound(
            "Hizalama için en az iki nesne seçin.".into(),
        ));
    }

    let model = parse_page_editable_model(&session.doc, page_number)?;
    let id_set: HashSet<&str> = node_ids.iter().map(|s| s.as_str()).collect();
    let mut nodes: Vec<NodeSpan> = collect_all_spans(&model)
        .into_iter()
        .filter(|n| id_set.contains(n.id.as_str()))
        .collect();

    if nodes.len() < 2 {
        return Err(EditError::NodeNotFound(
            "Seçilen nesnelerden bazıları bulunamadı.".into(),
        ));
    }

    let min_x = nodes.iter().map(|n| n.bbox[0]).fold(f32::INFINITY, f32::min);
    let max_x = nodes.iter().map(|n| n.bbox[2]).fold(f32::NEG_INFINITY, f32::max);
    let min_y = nodes.iter().map(|n| n.bbox[1]).fold(f32::INFINITY, f32::min);
    let max_y = nodes.iter().map(|n| n.bbox[3]).fold(f32::NEG_INFINITY, f32::max);
    let mid_x = (min_x + max_x) * 0.5;
    let mid_y = (min_y + max_y) * 0.5;

    let mut shifts: Vec<(usize, usize, [f32; 6], f32, f32)> = Vec::with_capacity(nodes.len());
    match alignment {
        AlignmentKind::DistributeH if nodes.len() >= 3 => {
            nodes.sort_by(|a, b| a.bbox[0].total_cmp(&b.bbox[0]));
            let total_w: f32 = nodes.iter().map(|n| n.bbox[2] - n.bbox[0]).sum();
            let gap = ((max_x - min_x) - total_w) / (nodes.len() - 1) as f32;
            let mut cursor = min_x;
            for n in &nodes {
                let dx = cursor - n.bbox[0];
                shifts.push((n.op_start, n.op_end, n.enclosing_ctm, dx, 0.0));
                cursor += (n.bbox[2] - n.bbox[0]) + gap;
            }
        }
        AlignmentKind::DistributeV if nodes.len() >= 3 => {
            nodes.sort_by(|a, b| a.bbox[1].total_cmp(&b.bbox[1]));
            let total_h: f32 = nodes.iter().map(|n| n.bbox[3] - n.bbox[1]).sum();
            let gap = ((max_y - min_y) - total_h) / (nodes.len() - 1) as f32;
            let mut cursor = min_y;
            for n in &nodes {
                let dy = cursor - n.bbox[1];
                shifts.push((n.op_start, n.op_end, n.enclosing_ctm, 0.0, dy));
                cursor += (n.bbox[3] - n.bbox[1]) + gap;
            }
        }
        _ => {
            for n in &nodes {
                let w = n.bbox[2] - n.bbox[0];
                let h = n.bbox[3] - n.bbox[1];
                let (dx, dy) = match alignment {
                    AlignmentKind::Left => (min_x - n.bbox[0], 0.0),
                    AlignmentKind::CenterH => (mid_x - (n.bbox[0] + w * 0.5), 0.0),
                    AlignmentKind::Right => (max_x - n.bbox[2], 0.0),
                    AlignmentKind::Bottom => (0.0, min_y - n.bbox[1]),
                    AlignmentKind::CenterV => (0.0, mid_y - (n.bbox[1] + h * 0.5)),
                    AlignmentKind::Top => (0.0, max_y - n.bbox[3]),
                    AlignmentKind::DistributeH | AlignmentKind::DistributeV => (0.0, 0.0),
                };
                shifts.push((n.op_start, n.op_end, n.enclosing_ctm, dx, dy));
            }
        }
    }

    // İşlem indekslerini bozmamak için en yüksek op_start'tan geriye doğru uygula
    shifts.sort_by_key(|item| std::cmp::Reverse(item.0));

    let page_id = session.page_object_id(page_number)?;
    session.apply_mutation_with::<_, _, EditError>("Nesneleri hizala", |tx| {
        let mut ops = decode_page_ops_in_tx(tx, page_id)?;
        for (op_start, op_end, enc_ctm, dx, dy) in shifts {
            if dx.abs() < 1e-3 && dy.abs() < 1e-3 {
                continue;
            }
            if op_end > ops.len() || op_start >= op_end {
                continue;
            }
            let trans = [1.0, 0.0, 0.0, 1.0, dx, dy];
            let local_m = if is_identity_mat(enc_ctm) {
                trans
            } else if let Some(inv) = invert_mat(enc_ctm) {
                mat_mul(enc_ctm, mat_mul(trans, inv))
            } else {
                trans
            };
            let inner = ops[op_start..op_end].to_vec();
            let mut wrapped = Vec::with_capacity(inner.len() + 3);
            wrapped.push(Operation::new("q", vec![]));
            wrapped.push(Operation::new(
                "cm",
                local_m.iter().map(|&v| Object::Real(v as f64)).collect(),
            ));
            wrapped.extend(inner);
            wrapped.push(Operation::new("Q", vec![]));
            ops.splice(op_start..op_end, wrapped);
        }
        write_page_ops_in_tx(tx, page_id, &ops)?;
        Ok(())
    })?;

    parse_page_editable_model(&session.doc, page_number)
}

#[derive(Clone)]
struct NodeSpan {
    id: String,
    op_start: usize,
    op_end: usize,
    enclosing_ctm: [f32; 6],
    bbox: [f32; 4],
}

fn collect_all_spans(model: &PageEditableModel) -> Vec<NodeSpan> {
    let mut out = Vec::new();
    for p in &model.paragraphs {
        out.push(NodeSpan {
            id: p.block_id.clone(),
            op_start: p.op_start,
            op_end: p.op_end,
            enclosing_ctm: p.enclosing_ctm,
            bbox: p.bbox,
        });
    }
    for i in &model.images {
        out.push(NodeSpan {
            id: i.node_id.clone(),
            op_start: i.op_start,
            op_end: i.op_end,
            enclosing_ctm: i.enclosing_ctm,
            bbox: i.bbox,
        });
    }
    for p in &model.paths {
        out.push(NodeSpan {
            id: p.node_id.clone(),
            op_start: p.op_start,
            op_end: p.op_end,
            enclosing_ctm: p.enclosing_ctm,
            bbox: p.bbox,
        });
    }
    out
}

fn find_node_span(model: &PageEditableModel, node_id: &str) -> Option<NodeSpan> {
    collect_all_spans(model)
        .into_iter()
        .find(|n| n.id == node_id)
}

pub(crate) fn embed_image_xobject_in_tx(
    tx: &mut DocumentTransaction<'_>,
    dyn_img: &DynamicImage,
) -> Result<ObjectId, EditError> {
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

fn decode_pdf_image_xobject(doc: &Document, xid: ObjectId) -> Result<DynamicImage, EditError> {
    let stream = match doc.get_object(xid) {
        Ok(Object::Stream(s)) => s,
        _ => {
            return Err(EditError::ImageError(
                "Görsel XObject akışı bulunamadı.".into(),
            ))
        }
    };
    let w = stream
        .dict
        .get(b"Width")
        .ok()
        .and_then(|o| o.as_i64().ok())
        .unwrap_or(0) as u32;
    let h = stream
        .dict
        .get(b"Height")
        .ok()
        .and_then(|o| o.as_i64().ok())
        .unwrap_or(0) as u32;
    if w == 0 || h == 0 {
        return Err(EditError::ImageError("Görsel boyutları sıfır.".into()));
    }

    let is_jpeg = match stream.dict.get(b"Filter") {
        Ok(Object::Name(n)) => n == b"DCTDecode",
        Ok(Object::Array(arr)) => arr
            .iter()
            .any(|o| o.as_name().ok() == Some(b"DCTDecode")),
        _ => false,
    };

    let base_rgb = if is_jpeg {
        image::load_from_memory_with_format(&stream.content, ImageFormat::Jpeg)
            .map_err(|e| EditError::ImageError(e.to_string()))?
            .to_rgba8()
    } else {
        let raw = stream
            .decompressed_content()
            .unwrap_or_else(|_| stream.content.clone());
        let expected_rgb = (w * h * 3) as usize;
        let expected_gray = (w * h) as usize;
        let expected_cmyk = (w * h * 4) as usize;

        let mut rgba_buf = vec![255u8; (w * h * 4) as usize];
        if raw.len() >= expected_rgb {
            for i in 0..(w * h) as usize {
                rgba_buf[i * 4] = raw[i * 3];
                rgba_buf[i * 4 + 1] = raw[i * 3 + 1];
                rgba_buf[i * 4 + 2] = raw[i * 3 + 2];
            }
        } else if raw.len() >= expected_gray {
            for i in 0..(w * h) as usize {
                let g = raw[i];
                rgba_buf[i * 4] = g;
                rgba_buf[i * 4 + 1] = g;
                rgba_buf[i * 4 + 2] = g;
            }
        } else if raw.len() >= expected_cmyk {
            for i in 0..(w * h) as usize {
                let c = raw[i * 4] as f32 / 255.0;
                let m = raw[i * 4 + 1] as f32 / 255.0;
                let y = raw[i * 4 + 2] as f32 / 255.0;
                let k = raw[i * 4 + 3] as f32 / 255.0;
                rgba_buf[i * 4] = ((1.0 - c) * (1.0 - k) * 255.0).round() as u8;
                rgba_buf[i * 4 + 1] = ((1.0 - m) * (1.0 - k) * 255.0).round() as u8;
                rgba_buf[i * 4 + 2] = ((1.0 - y) * (1.0 - k) * 255.0).round() as u8;
            }
        } else {
            return Err(EditError::ImageError(
                "Desteklenmeyen piksel akış boyutu.".into(),
            ));
        }

        image::RgbaImage::from_raw(w, h, rgba_buf)
            .ok_or_else(|| EditError::ImageError("RGBA tamponu oluşturulamadı.".into()))?
    };

    let mut rgba = base_rgb;
    if let Ok(Object::Reference(smask_id)) = stream.dict.get(b"SMask") {
        if let Ok(Object::Stream(sm)) = doc.get_object(*smask_id) {
            let alpha_raw = sm
                .decompressed_content()
                .unwrap_or_else(|_| sm.content.clone());
            if alpha_raw.len() >= (w * h) as usize {
                for (i, px) in rgba.pixels_mut().enumerate() {
                    px[3] = alpha_raw[i];
                }
            }
        }
    }

    Ok(DynamicImage::ImageRgba8(rgba))
}
