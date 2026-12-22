use std::collections::HashMap;

use lopdf::content::{Content, Operation};
use lopdf::{Dictionary, Document, Object};
use odak_core::object_to_text;
use odak_render::{load_font_decoder, resolve_resources, FontDecoder};
use serde::{Deserialize, Serialize};

use crate::error::EditError;
use crate::links_media::{list_hyperlinks, list_multimedia, HyperlinkInfo, MultimediaInfo};

/// Metin hizalama kipi.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[derive(Default)]
pub enum TextAlignment {
    #[default]
    Left,
    Center,
    Right,
}


/// Paragraf ve metin bloğu biçem özellikleri.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextStyleSpec {
    pub font_family: String,
    pub font_size: f32,
    pub bold: bool,
    pub italic: bool,
    pub color_rgb: [f32; 3],
    pub line_height: f32,
    pub align: TextAlignment,
}

impl Default for TextStyleSpec {
    fn default() -> Self {
        Self {
            font_family: "Liberation Sans".to_string(),
            font_size: 12.0,
            bold: false,
            italic: false,
            color_rgb: [0.05, 0.07, 0.12],
            line_height: 1.35,
            align: TextAlignment::Left,
        }
    }
}

/// Sayfa içerik akışındaki düzenlenebilir gerçek metin/paragraf düğümü (`BT..ET`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EditableParagraph {
    pub block_id: String,
    pub page_number: u32,
    pub op_start: usize,
    pub op_end: usize,
    pub enclosing_ctm: [f32; 6],
    pub bbox: [f32; 4],
    pub text: String,
    pub style: TextStyleSpec,
    pub flow_chain_id: Option<String>,
    pub flow_order: Option<usize>,
}

/// Sayfa içerik akışındaki düzenlenebilir gömülü görsel (`Do`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EditableImage {
    pub node_id: String,
    pub page_number: u32,
    pub op_start: usize,
    pub op_end: usize,
    pub enclosing_ctm: [f32; 6],
    pub xobject_name: String,
    pub xobject_id: (u32, u16),
    pub bbox: [f32; 4],
    pub rotation_deg: f32,
    pub pixel_width: u32,
    pub pixel_height: u32,
}

/// Sayfa içerik akışındaki düzenlenebilir vektör çizim yolu.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EditablePath {
    pub node_id: String,
    pub page_number: u32,
    pub op_start: usize,
    pub op_end: usize,
    pub enclosing_ctm: [f32; 6],
    pub bbox: [f32; 4],
    pub fill_rgb: Option<[f32; 3]>,
    pub stroke_rgb: Option<[f32; 3]>,
    pub line_width: f32,
}

/// Bağlı metin çerçevesi tanımı (`FlowChain` içindeki tek halka).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FlowFrame {
    pub page_number: u32,
    pub rect: [f32; 4],
    pub frame_tag: String,
}

/// Sütunlar veya sayfalar arasında otomatik metin akıtan bağlı metin bloğu zinciri.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FlowChain {
    pub id: String,
    pub frames: Vec<FlowFrame>,
    pub text: String,
    pub style: TextStyleSpec,
}

/// Tek bir sayfanın tüm düzenlenebilir içerik düğümleri, köprüleri ve multimedya nesneleri.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PageEditableModel {
    pub page_number: u32,
    pub paragraphs: Vec<EditableParagraph>,
    pub images: Vec<EditableImage>,
    pub paths: Vec<EditablePath>,
    pub hyperlinks: Vec<HyperlinkInfo>,
    pub multimedia: Vec<MultimediaInfo>,
    pub flow_chains: Vec<FlowChain>,
}

#[derive(Debug, Clone)]
struct ParseGs {
    ctm: [f32; 6],
    fill_rgb: [f32; 3],
    stroke_rgb: [f32; 3],
    line_width: f32,
    font_key: Vec<u8>,
    font_size: f32,
    char_space: f32,
    word_space: f32,
    h_scale: f32,
    leading: f32,
}

impl Default for ParseGs {
    fn default() -> Self {
        Self {
            ctm: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            fill_rgb: [0.0, 0.0, 0.0],
            stroke_rgb: [0.0, 0.0, 0.0],
            line_width: 1.0,
            font_key: Vec::new(),
            font_size: 12.0,
            char_space: 0.0,
            word_space: 0.0,
            h_scale: 1.0,
            leading: 0.0,
        }
    }
}

#[derive(Debug, Clone)]
enum MarkedScope {
    Normal,
    Artifact,
    Flow { chain_id: String, frame_tag: String },
}

/// Sayfanın `/Contents` akışını AST düğümlerine (paragraf, görsel, vektör yol, köprü, multimedya) ayrıştırır.
pub fn parse_page_editable_model(
    doc: &Document,
    page_number: u32,
) -> Result<PageEditableModel, EditError> {
    let page_id = doc
        .get_pages()
        .get(&page_number)
        .copied()
        .ok_or(EditError::InvalidPage(page_number))?;

    let raw = doc
        .get_page_content_with_limit(page_id, 64 * 1024 * 1024)
        .unwrap_or_default();
    let ops = if raw.is_empty() {
        Vec::new()
    } else {
        Content::decode(&raw)
            .map_err(|e| EditError::StreamParse(e.to_string()))?
            .operations
    };

    let res_dict = resolve_resources(doc, page_id);
    let fonts_dict = res_dict
        .and_then(|r| r.get(b"Font").ok())
        .and_then(|o| deref_dict(doc, o));
    let xobj_dict = res_dict
        .and_then(|r| r.get(b"XObject").ok())
        .and_then(|o| deref_dict(doc, o));

    let mut font_cache: HashMap<Vec<u8>, FontDecoder> = HashMap::new();
    let mut gs = ParseGs::default();
    let mut gs_stack: Vec<(ParseGs, usize)> = Vec::new();
    let mut mc_stack: Vec<MarkedScope> = Vec::new();

    let mut paragraphs = Vec::new();
    let mut images = Vec::new();
    let mut paths = Vec::new();

    let mut in_text = false;
    let mut text_start_op = 0usize;
    let mut text_enclosing_ctm = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    let mut text_parts: Vec<String> = Vec::new();
    let mut text_min_x = f32::INFINITY;
    let mut text_min_y = f32::INFINITY;
    let mut text_max_x = f32::NEG_INFINITY;
    let mut text_max_y = f32::NEG_INFINITY;
    let mut text_font_name = String::from("Liberation Sans");
    let mut text_font_size = 12.0f32;
    let mut text_bold = false;
    let mut text_italic = false;
    let mut text_color = [0.05f32, 0.07, 0.12];
    let mut tm = [1.0f32, 0.0, 0.0, 1.0, 0.0, 0.0];
    let mut tlm = tm;
    let mut last_line_y: Option<f32> = None;

    let mut path_start_op: Option<usize> = None;
    let mut path_ctm = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    let mut path_pts: Vec<(f32, f32)> = Vec::new();

    let flow_chains = read_flow_chains(doc);

    let mut idx = 0usize;
    while idx < ops.len() {
        let op = &ops[idx];
        let in_artifact = mc_stack
            .iter()
            .any(|m| matches!(m, MarkedScope::Artifact));
        let active_flow = mc_stack.iter().rev().find_map(|m| match m {
            MarkedScope::Flow {
                chain_id,
                frame_tag,
            } => Some((chain_id.clone(), frame_tag.clone())),
            _ => None,
        });

        match op.operator.as_str() {
            "BMC" => mc_stack.push(MarkedScope::Normal),
            "BDC" => {
                let scope = parse_marked_scope(doc, res_dict, op);
                mc_stack.push(scope);
            }
            "EMC" => {
                mc_stack.pop();
            }
            "q" => gs_stack.push((gs.clone(), idx)),
            "Q" => {
                if let Some((prev, _)) = gs_stack.pop() {
                    gs = prev;
                }
            }
            "cm" if op.operands.len() >= 6 => {
                if let Some(m) = read_matrix(&op.operands) {
                    gs.ctm = mat_mul(m, gs.ctm);
                }
            }
            "rg" if op.operands.len() >= 3 => {
                if let (Some(r), Some(g), Some(b)) = (
                    obj_as_f32(&op.operands[0]),
                    obj_as_f32(&op.operands[1]),
                    obj_as_f32(&op.operands[2]),
                ) {
                    gs.fill_rgb = [r, g, b];
                }
            }
            "RG" if op.operands.len() >= 3 => {
                if let (Some(r), Some(g), Some(b)) = (
                    obj_as_f32(&op.operands[0]),
                    obj_as_f32(&op.operands[1]),
                    obj_as_f32(&op.operands[2]),
                ) {
                    gs.stroke_rgb = [r, g, b];
                }
            }
            "g" if !op.operands.is_empty() => {
                if let Some(v) = obj_as_f32(&op.operands[0]) {
                    gs.fill_rgb = [v, v, v];
                }
            }
            "G" if !op.operands.is_empty() => {
                if let Some(v) = obj_as_f32(&op.operands[0]) {
                    gs.stroke_rgb = [v, v, v];
                }
            }
            "w" if !op.operands.is_empty() => {
                if let Some(lw) = obj_as_f32(&op.operands[0]) {
                    gs.line_width = lw;
                }
            }
            "Tc" => {
                if let Some(v) = op.operands.first().and_then(obj_as_f32) {
                    gs.char_space = v;
                }
            }
            "Tw" => {
                if let Some(v) = op.operands.first().and_then(obj_as_f32) {
                    gs.word_space = v;
                }
            }
            "Tz" => {
                if let Some(v) = op.operands.first().and_then(obj_as_f32) {
                    gs.h_scale = (v / 100.0).max(0.01);
                }
            }
            "TL" => {
                if let Some(v) = op.operands.first().and_then(obj_as_f32) {
                    gs.leading = v;
                }
            }
            "Tf" if op.operands.len() >= 2 => {
                if let Ok(name) = op.operands[0].as_name() {
                    gs.font_key = name.to_vec();
                    if !font_cache.contains_key(name) {
                        if let Some(fd) = fonts_dict {
                            if let Ok(fobj) = fd.get(name) {
                                font_cache.insert(name.to_vec(), load_font_decoder(doc, fobj));
                            }
                        }
                    }
                    if let Some(dec) = font_cache.get(name) {
                        text_font_name = clean_font_family(&dec.name);
                        text_bold = dec.is_bold;
                        text_italic = dec.is_italic;
                    }
                }
                if let Some(sz) = obj_as_f32(&op.operands[1]) {
                    gs.font_size = sz.abs().max(1.0);
                    if in_text {
                        text_font_size = gs.font_size;
                    }
                }
            }
            "BT" => {
                in_text = true;
                text_start_op = idx;
                text_enclosing_ctm = gs.ctm;
                text_parts.clear();
                text_min_x = f32::INFINITY;
                text_min_y = f32::INFINITY;
                text_max_x = f32::NEG_INFINITY;
                text_max_y = f32::NEG_INFINITY;
                text_font_size = gs.font_size;
                text_color = gs.fill_rgb;
                tm = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
                tlm = tm;
                last_line_y = None;
            }
            "ET" if in_text => {
                in_text = false;
                if !in_artifact {
                    let joined = join_text_lines(&text_parts);
                    if !joined.trim().is_empty() && text_min_x.is_finite() {
                        let (chain_id, flow_order) = match &active_flow {
                            Some((cid, tag)) => {
                                let order = flow_chains
                                    .iter()
                                    .find(|c| &c.id == cid)
                                    .and_then(|c| {
                                        c.frames.iter().position(|f| &f.frame_tag == tag)
                                    });
                                (Some(cid.clone()), order)
                            }
                            None => (None, None),
                        };
                        paragraphs.push(EditableParagraph {
                            block_id: format!("p-{page_number}-{text_start_op}"),
                            page_number,
                            op_start: text_start_op,
                            op_end: idx + 1,
                            enclosing_ctm: text_enclosing_ctm,
                            bbox: [text_min_x, text_min_y, text_max_x, text_max_y],
                            text: joined,
                            style: TextStyleSpec {
                                font_family: text_font_name.clone(),
                                font_size: text_font_size,
                                bold: text_bold,
                                italic: text_italic,
                                color_rgb: text_color,
                                line_height: 1.35,
                                align: TextAlignment::Left,
                            },
                            flow_chain_id: chain_id,
                            flow_order,
                        });
                    }
                }
            }
            "Tm" if in_text && op.operands.len() >= 6 => {
                if let Some(m) = read_matrix(&op.operands) {
                    tm = m;
                    tlm = m;
                }
            }
            "Td" if in_text && op.operands.len() >= 2 => {
                let tx = obj_as_f32(&op.operands[0]).unwrap_or(0.0);
                let ty = obj_as_f32(&op.operands[1]).unwrap_or(0.0);
                tlm = mat_mul([1.0, 0.0, 0.0, 1.0, tx, ty], tlm);
                tm = tlm;
            }
            "TD" if in_text && op.operands.len() >= 2 => {
                let tx = obj_as_f32(&op.operands[0]).unwrap_or(0.0);
                let ty = obj_as_f32(&op.operands[1]).unwrap_or(0.0);
                gs.leading = -ty;
                tlm = mat_mul([1.0, 0.0, 0.0, 1.0, tx, ty], tlm);
                tm = tlm;
            }
            "T*" if in_text => {
                tlm = mat_mul([1.0, 0.0, 0.0, 1.0, 0.0, -gs.leading], tlm);
                tm = tlm;
            }
            "Tj" | "'" | "\"" if in_text => {
                if op.operator == "'" {
                    tlm = mat_mul([1.0, 0.0, 0.0, 1.0, 0.0, -gs.leading], tlm);
                    tm = tlm;
                } else if op.operator == "\"" && op.operands.len() >= 3 {
                    gs.word_space = obj_as_f32(&op.operands[0]).unwrap_or(gs.word_space);
                    gs.char_space = obj_as_f32(&op.operands[1]).unwrap_or(gs.char_space);
                    tlm = mat_mul([1.0, 0.0, 0.0, 1.0, 0.0, -gs.leading], tlm);
                    tm = tlm;
                }
                let str_op = if op.operator == "\"" {
                    op.operands.get(2)
                } else {
                    op.operands.first()
                };
                if let Some(Object::String(bytes, _)) = str_op {
                    accumulate_text_bytes(
                        bytes,
                        &gs,
                        &mut tm,
                        &font_cache,
                        &mut text_parts,
                        &mut last_line_y,
                        &mut text_min_x,
                        &mut text_min_y,
                        &mut text_max_x,
                        &mut text_max_y,
                    );
                }
            }
            "TJ" if in_text => {
                if let Some(Object::Array(items)) = op.operands.first() {
                    for item in items {
                        match item {
                            Object::String(bytes, _) => {
                                accumulate_text_bytes(
                                    bytes,
                                    &gs,
                                    &mut tm,
                                    &font_cache,
                                    &mut text_parts,
                                    &mut last_line_y,
                                    &mut text_min_x,
                                    &mut text_min_y,
                                    &mut text_max_x,
                                    &mut text_max_y,
                                );
                            }
                            Object::Integer(adj) => {
                                let shift = -(*adj as f32 / 1000.0) * gs.font_size * gs.h_scale;
                                tm = mat_mul([1.0, 0.0, 0.0, 1.0, shift, 0.0], tm);
                            }
                            Object::Real(adj) => {
                                let shift = -(*adj as f32 / 1000.0) * gs.font_size * gs.h_scale;
                                tm = mat_mul([1.0, 0.0, 0.0, 1.0, shift, 0.0], tm);
                            }
                            _ => {}
                        }
                    }
                }
            }
            "Do" if !in_text && !in_artifact => {
                if let Some(Ok(xname)) = op.operands.first().map(|o| o.as_name()) {
                    if let Some(xd) = xobj_dict {
                        if let Ok(xref) = xd.get(xname) {
                            if let Ok(xid) = xref.as_reference() {
                                if let Ok(Object::Stream(stream)) = doc.get_object(xid) {
                                    let subtype = stream
                                        .dict
                                        .get(b"Subtype")
                                        .ok()
                                        .and_then(|o| o.as_name().ok());
                                    if subtype == Some(b"Image") {
                                        let px_w = stream
                                            .dict
                                            .get(b"Width")
                                            .ok()
                                            .and_then(|o| o.as_i64().ok())
                                            .unwrap_or(0) as u32;
                                        let px_h = stream
                                            .dict
                                            .get(b"Height")
                                            .ok()
                                            .and_then(|o| o.as_i64().ok())
                                            .unwrap_or(0) as u32;
                                        let corners = [
                                            apply_mat(gs.ctm, 0.0, 0.0),
                                            apply_mat(gs.ctm, 1.0, 0.0),
                                            apply_mat(gs.ctm, 0.0, 1.0),
                                            apply_mat(gs.ctm, 1.0, 1.0),
                                        ];
                                        let min_x = corners.iter().map(|c| c.0).fold(f32::INFINITY, f32::min);
                                        let max_x = corners.iter().map(|c| c.0).fold(f32::NEG_INFINITY, f32::max);
                                        let min_y = corners.iter().map(|c| c.1).fold(f32::INFINITY, f32::min);
                                        let max_y = corners.iter().map(|c| c.1).fold(f32::NEG_INFINITY, f32::max);
                                        let rot_deg = gs.ctm[1].atan2(gs.ctm[0]).to_degrees();

                                        let (op_start, op_end, enc_ctm) =
                                            detect_image_wrapper(&ops, &gs_stack, idx);

                                        images.push(EditableImage {
                                            node_id: format!("img-{page_number}-{op_start}"),
                                            page_number,
                                            op_start,
                                            op_end,
                                            enclosing_ctm: enc_ctm,
                                            xobject_name: String::from_utf8_lossy(xname).into_owned(),
                                            xobject_id: xid,
                                            bbox: [min_x, min_y, max_x, max_y],
                                            rotation_deg: rot_deg,
                                            pixel_width: px_w,
                                            pixel_height: px_h,
                                        });
                                    }
                                }
                            }
                        }
                    }
                }
            }
            "m" | "l" | "c" | "v" | "y" | "re" if !in_text && !in_artifact => {
                if path_start_op.is_none() {
                    path_start_op = Some(idx);
                    path_ctm = gs.ctm;
                    path_pts.clear();
                }
                match op.operator.as_str() {
                    "m" | "l" if op.operands.len() >= 2 => {
                        if let (Some(x), Some(y)) =
                            (obj_as_f32(&op.operands[0]), obj_as_f32(&op.operands[1]))
                        {
                            path_pts.push(apply_mat(gs.ctm, x, y));
                        }
                    }
                    "re" if op.operands.len() >= 4 => {
                        if let (Some(x), Some(y), Some(w), Some(h)) = (
                            obj_as_f32(&op.operands[0]),
                            obj_as_f32(&op.operands[1]),
                            obj_as_f32(&op.operands[2]),
                            obj_as_f32(&op.operands[3]),
                        ) {
                            path_pts.push(apply_mat(gs.ctm, x, y));
                            path_pts.push(apply_mat(gs.ctm, x + w, y + h));
                        }
                    }
                    "c" if op.operands.len() >= 6 => {
                        for pair in op.operands.as_chunks::<2>().0.iter().take(3) {
                            if let (Some(x), Some(y)) =
                                (obj_as_f32(&pair[0]), obj_as_f32(&pair[1]))
                            {
                                path_pts.push(apply_mat(gs.ctm, x, y));
                            }
                        }
                    }
                    "v" | "y" if op.operands.len() >= 4 => {
                        for pair in op.operands.as_chunks::<2>().0.iter().take(2) {
                            if let (Some(x), Some(y)) =
                                (obj_as_f32(&pair[0]), obj_as_f32(&pair[1]))
                            {
                                path_pts.push(apply_mat(gs.ctm, x, y));
                            }
                        }
                    }
                    _ => {}
                }
            }
            "S" | "s" | "f" | "F" | "f*" | "B" | "B*" | "b" | "b*"
                if !in_text && !in_artifact =>
            {
                if let Some(p_start) = path_start_op.take() {
                    if !path_pts.is_empty() {
                        let min_x = path_pts.iter().map(|p| p.0).fold(f32::INFINITY, f32::min);
                        let max_x = path_pts.iter().map(|p| p.0).fold(f32::NEG_INFINITY, f32::max);
                        let min_y = path_pts.iter().map(|p| p.1).fold(f32::INFINITY, f32::min);
                        let max_y = path_pts.iter().map(|p| p.1).fold(f32::NEG_INFINITY, f32::max);

                        let is_fill = matches!(
                            op.operator.as_str(),
                            "f" | "F" | "f*" | "B" | "B*" | "b" | "b*"
                        );
                        let is_stroke = matches!(
                            op.operator.as_str(),
                            "S" | "s" | "B" | "B*" | "b" | "b*"
                        );

                        paths.push(EditablePath {
                            node_id: format!("path-{page_number}-{p_start}"),
                            page_number,
                            op_start: p_start,
                            op_end: idx + 1,
                            enclosing_ctm: path_ctm,
                            bbox: [min_x, min_y, max_x, max_y],
                            fill_rgb: if is_fill { Some(gs.fill_rgb) } else { None },
                            stroke_rgb: if is_stroke { Some(gs.stroke_rgb) } else { None },
                            line_width: gs.line_width,
                        });
                    }
                    path_pts.clear();
                }
            }
            "n" | "W" | "W*" => {
                // Kırpma yolları düzenlenebilir şekil değildir
                if op.operator == "n" {
                    path_start_op = None;
                    path_pts.clear();
                }
            }
            _ => {}
        }

        idx += 1;
    }

    Ok(PageEditableModel {
        page_number,
        paragraphs,
        images,
        paths,
        hyperlinks: list_hyperlinks(doc, page_number),
        multimedia: list_multimedia(doc, page_number),
        flow_chains,
    })
}

fn detect_image_wrapper(
    ops: &[Operation],
    gs_stack: &[(ParseGs, usize)],
    do_idx: usize,
) -> (usize, usize, [f32; 6]) {
    if let Some((parent_gs, q_idx)) = gs_stack.last() {
        // q ... Q yalnızca bu Do'yu ve cm/gs/clip'i sarıyorsa tüm q..Q bloğunu yönet
        let mut q_close = None;
        let mut depth = 1usize;
        for (i, op) in ops.iter().enumerate().skip(q_idx + 1) {
            match op.operator.as_str() {
                "q" => depth += 1,
                "Q" => {
                    depth -= 1;
                    if depth == 0 {
                        q_close = Some(i);
                        break;
                    }
                }
                _ => {}
            }
        }
        if let Some(end_q) = q_close {
            let only_this_image = ops[q_idx + 1..end_q].iter().enumerate().all(|(rel, op)| {
                let abs = q_idx + 1 + rel;
                abs == do_idx
                    || matches!(
                        op.operator.as_str(),
                        "cm" | "gs" | "re" | "W" | "W*" | "n"
                    )
            });
            if only_this_image {
                return (*q_idx, end_q + 1, parent_gs.ctm);
            }
        }
    }
    let cur_ctm = gs_stack
        .last()
        .map(|(g, _)| g.ctm)
        .unwrap_or([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
    (do_idx, do_idx + 1, cur_ctm)
}

#[allow(clippy::too_many_arguments)]
fn accumulate_text_bytes(
    bytes: &[u8],
    gs: &ParseGs,
    tm: &mut [f32; 6],
    font_cache: &HashMap<Vec<u8>, FontDecoder>,
    text_parts: &mut Vec<String>,
    last_line_y: &mut Option<f32>,
    min_x: &mut f32,
    min_y: &mut f32,
    max_x: &mut f32,
    max_y: &mut f32,
) {
    let fallback;
    let decoder = match font_cache.get(&gs.font_key) {
        Some(d) => d,
        None => {
            fallback = load_font_decoder(&Document::new(), &Object::Null);
            &fallback
        }
    };

    let decoded = decoder.decode_bytes(bytes);
    if decoded.is_empty() {
        return;
    }

    let mut piece = String::new();
    let mut total_tx = 0.0f32;
    for (s, w1000) in &decoded {
        piece.push_str(s);
        let word_extra = if s == " " { gs.word_space } else { 0.0 };
        let tx =
            ((w1000 / 1000.0) * gs.font_size + gs.char_space + word_extra) * gs.h_scale;
        total_tx += tx;
    }

    let trm = mat_mul(*tm, gs.ctm);
    let eff_size = ((trm[0].hypot(trm[1]) + trm[2].hypot(trm[3])) * 0.5 * gs.font_size).max(1.0);
    let x0 = trm[4];
    let y0 = trm[5] - eff_size * 0.22;
    let end_pt = apply_mat(trm, total_tx, 0.0);
    let x1 = end_pt.0.max(x0 + 1.0);
    let y1 = y0 + eff_size * 1.15;

    if let Some(prev_y) = *last_line_y {
        if (prev_y - trm[5]).abs() > eff_size * 0.45 && !text_parts.is_empty() {
            text_parts.push("\n".to_string());
        }
    }
    *last_line_y = Some(trm[5]);
    text_parts.push(piece);

    *min_x = min_x.min(x0.min(x1));
    *max_x = max_x.max(x0.max(x1));
    *min_y = min_y.min(y0.min(y1));
    *max_y = max_y.max(y0.max(y1));

    *tm = mat_mul([1.0, 0.0, 0.0, 1.0, total_tx, 0.0], *tm);
}

fn join_text_lines(parts: &[String]) -> String {
    let raw: String = parts.concat();
    odak_tr_locale::normalize_nfc(&raw)
}

fn parse_marked_scope(
    doc: &Document,
    _res_dict: Option<&Dictionary>,
    op: &lopdf::content::Operation,
) -> MarkedScope {
    let tag = op.operands.first().and_then(|o| o.as_name().ok());
    let prop_dict = op.operands.get(1).and_then(|o| match o {
        Object::Dictionary(d) => Some(d),
        _ => None,
    });

    if tag == Some(b"Artifact") {
        if let Some(d) = prop_dict {
            if d.get(b"OdakTag").is_ok() {
                return MarkedScope::Artifact;
            }
        }
    }

    if tag == Some(b"OdakFlow") {
        if let Some(d) = prop_dict {
            let chain_id = d
                .get(b"ChainId")
                .ok()
                .and_then(|o| object_to_text(deref_obj(doc, o)))
                .unwrap_or_default();
            let frame_tag = d
                .get(b"FrameTag")
                .ok()
                .and_then(|o| object_to_text(deref_obj(doc, o)))
                .unwrap_or_default();
            if !chain_id.is_empty() {
                return MarkedScope::Flow {
                    chain_id,
                    frame_tag,
                };
            }
        }
    }

    MarkedScope::Normal
}

pub(crate) fn read_flow_chains(doc: &Document) -> Vec<FlowChain> {
    let Ok(catalog) = doc.catalog() else {
        return Vec::new();
    };
    let Ok(pi_obj) = catalog.get(b"PieceInfo") else {
        return Vec::new();
    };
    let Some(pi) = deref_dict(doc, pi_obj) else {
        return Vec::new();
    };
    let Ok(odak_obj) = pi.get(b"OdakPDF") else {
        return Vec::new();
    };
    let Some(odak) = deref_dict(doc, odak_obj) else {
        return Vec::new();
    };
    let Ok(priv_obj) = odak.get(b"Private") else {
        return Vec::new();
    };
    let Some(priv_dict) = deref_dict(doc, priv_obj) else {
        return Vec::new();
    };
    let Ok(fc_obj) = priv_dict.get(b"FlowChains") else {
        return Vec::new();
    };
    let Some(bytes) = deref_stream_bytes(doc, fc_obj) else {
        return Vec::new();
    };
    serde_json::from_slice(&bytes).unwrap_or_default()
}

pub(crate) fn clean_font_family(base_font: &str) -> String {
    let stripped = base_font.split('+').next_back().unwrap_or(base_font);
    let base = stripped.split('-').next().unwrap_or(stripped);
    let lower = base.to_ascii_lowercase();
    if lower.contains("liberationserif") || lower.contains("times") {
        "Liberation Serif".to_string()
    } else if lower.contains("liberationmono") || lower.contains("courier") {
        "Liberation Mono".to_string()
    } else if lower.contains("liberationsans") || lower.contains("helvetica") || lower.contains("arial") {
        "Liberation Sans".to_string()
    } else {
        base.to_string()
    }
}

pub(crate) fn read_matrix(ops: &[Object]) -> Option<[f32; 6]> {
    if ops.len() < 6 {
        return None;
    }
    Some([
        obj_as_f32(&ops[0])?,
        obj_as_f32(&ops[1])?,
        obj_as_f32(&ops[2])?,
        obj_as_f32(&ops[3])?,
        obj_as_f32(&ops[4])?,
        obj_as_f32(&ops[5])?,
    ])
}

#[inline]
pub(crate) fn mat_mul(a: [f32; 6], b: [f32; 6]) -> [f32; 6] {
    [
        a[0] * b[0] + a[1] * b[2],
        a[0] * b[1] + a[1] * b[3],
        a[2] * b[0] + a[3] * b[2],
        a[2] * b[1] + a[3] * b[3],
        a[4] * b[0] + a[5] * b[2] + b[4],
        a[4] * b[1] + a[5] * b[3] + b[5],
    ]
}

#[inline]
pub(crate) fn apply_mat(m: [f32; 6], x: f32, y: f32) -> (f32, f32) {
    (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5])
}

pub(crate) fn invert_mat(m: [f32; 6]) -> Option<[f32; 6]> {
    let det = m[0] * m[3] - m[1] * m[2];
    if det.abs() < 1e-7 {
        return None;
    }
    let inv_det = 1.0 / det;
    let a = m[3] * inv_det;
    let b = -m[1] * inv_det;
    let c = -m[2] * inv_det;
    let d = m[0] * inv_det;
    let e = -(a * m[4] + c * m[5]);
    let f = -(b * m[4] + d * m[5]);
    Some([a, b, c, d, e, f])
}

pub(crate) fn is_identity_mat(m: [f32; 6]) -> bool {
    (m[0] - 1.0).abs() < 1e-4
        && m[1].abs() < 1e-4
        && m[2].abs() < 1e-4
        && (m[3] - 1.0).abs() < 1e-4
        && m[4].abs() < 1e-3
        && m[5].abs() < 1e-3
}

pub(crate) fn obj_as_f32(obj: &Object) -> Option<f32> {
    match obj {
        Object::Real(v) => Some(*v as f32),
        Object::Integer(v) => Some(*v as f32),
        _ => None,
    }
}

pub(crate) fn deref_obj<'a>(doc: &'a Document, mut obj: &'a Object) -> &'a Object {
    for _ in 0..32 {
        if let Object::Reference(id) = obj {
            if let Some(target) = doc.objects.get(id) {
                obj = target;
            } else {
                break;
            }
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

pub(crate) fn deref_stream_bytes(doc: &Document, obj: &Object) -> Option<Vec<u8>> {
    match deref_obj(doc, obj) {
        Object::Stream(s) => s
            .decompressed_content()
            .ok()
            .or_else(|| Some(s.content.clone())),
        _ => None,
    }
}
