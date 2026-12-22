use std::collections::HashSet;
use std::io::Write;

use flate2::write::ZlibEncoder;
use flate2::Compression;
use lopdf::content::{Content, Operation};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream};
use odak_core::{pdf_text_object, DocumentTransaction, PdfSession};
use odak_fonts::{
    collect_used_glyphs, embed_subset_font_in_tx, encode_shaped_line_to_tj, shape_text_tr,
    wrap_paragraph_tr, FontRegistry, ShapedLine,
};
use odak_tr_locale::normalize_nfc;
use uuid::Uuid;

use crate::ast::{
    invert_mat, is_identity_mat, parse_page_editable_model, read_flow_chains, FlowChain,
    FlowFrame, PageEditableModel, TextAlignment, TextStyleSpec,
};
use crate::error::EditError;
use crate::links_media::normalize_rect;

/// Sayfadaki mevcut bir paragrafı gerçek PDF içerik akışı (`BT..ET`) içinde yerinde günceller
/// ve HarfBuzz TRK + alt-kümelenmiş Unicode yazıtipi gömmesiyle otomatik satır yeniden akışı uygular.
pub fn edit_paragraph(
    session: &mut PdfSession,
    page_number: u32,
    block_id: &str,
    new_text: &str,
    style: &TextStyleSpec,
    registry: &FontRegistry,
) -> Result<PageEditableModel, EditError> {
    let model = parse_page_editable_model(&session.doc, page_number)?;
    let para = model
        .paragraphs
        .iter()
        .find(|p| p.block_id == block_id)
        .ok_or_else(|| EditError::NodeNotFound(block_id.to_string()))?
        .clone();

    let page_id = session.page_object_id(page_number)?;
    let geom = session.page_geometry(page_number)?;
    let nfc = normalize_nfc(new_text);
    let resolved =
        registry.resolve_for_text(&style.font_family, style.bold, style.italic, &nfc)?;
    let raw_w = (para.bbox[2] - para.bbox[0]).max(80.0);
    let box_w = if para.text.contains('\n') {
        raw_w
    } else {
        (geom.crop_box[2] - 42.0 - para.bbox[0]).max(raw_w)
    };
    let lines = wrap_paragraph_tr(
        &resolved.ttf_bytes,
        resolved.face_index,
        &nfc,
        style.font_size,
        box_w,
    )?;
    let used = collect_used_glyphs(&lines);

    session.apply_mutation_with::<_, _, EditError>("Paragraf metnini düzenle", |tx| {
        let mut ops = decode_page_ops_in_tx(tx, page_id)?;
        if para.op_end > ops.len() || para.op_start >= para.op_end {
            return Err(EditError::StreamParse("Paragraf işlem aralığı geçersiz.".into()));
        }

        let fname = fresh_font_name(tx, page_id)?;
        let font_handle =
            embed_subset_font_in_tx(tx, &resolved, &used, fname)?;
        register_font_in_page_resources(tx, page_id, &font_handle.resource_name, font_handle.font_obj_id)?;

        let box_rect = [
            para.bbox[0],
            para.bbox[1],
            para.bbox[0] + box_w,
            para.bbox[3],
        ];
        let replacement = build_paragraph_ops(
            &lines,
            &font_handle,
            box_rect,
            style,
            para.enclosing_ctm,
        );

        ops.splice(para.op_start..para.op_end, replacement);
        write_page_ops_in_tx(tx, page_id, &ops)?;
        Ok(())
    })?;

    parse_page_editable_model(&session.doc, page_number)
}

/// Sayfaya belirtilen dikdörtgen içine yeni düzenlenebilir Türkçe/İngilizce metin bloğu ekler.
pub fn add_text_block(
    session: &mut PdfSession,
    page_number: u32,
    rect: [f32; 4],
    text: &str,
    style: &TextStyleSpec,
    registry: &FontRegistry,
) -> Result<PageEditableModel, EditError> {
    let page_id = session.page_object_id(page_number)?;
    let norm = normalize_rect(rect);
    let nfc = normalize_nfc(text);
    let resolved =
        registry.resolve_for_text(&style.font_family, style.bold, style.italic, &nfc)?;
    let box_w = (norm[2] - norm[0]).max(60.0);
    let lines = wrap_paragraph_tr(
        &resolved.ttf_bytes,
        resolved.face_index,
        &nfc,
        style.font_size,
        box_w,
    )?;
    let used = collect_used_glyphs(&lines);

    session.apply_mutation_with::<_, _, EditError>("Metin bloğu ekle", |tx| {
        let mut ops = decode_page_ops_in_tx(tx, page_id)?;
        let fname = fresh_font_name(tx, page_id)?;
        let font_handle =
            embed_subset_font_in_tx(tx, &resolved, &used, fname)?;
        register_font_in_page_resources(
            tx,
            page_id,
            &font_handle.resource_name,
            font_handle.font_obj_id,
        )?;
        let new_ops = build_paragraph_ops(
            &lines,
            &font_handle,
            norm,
            style,
            [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
        );
        ops.extend(new_ops);
        write_page_ops_in_tx(tx, page_id, &ops)?;
        Ok(())
    })?;

    parse_page_editable_model(&session.doc, page_number)
}

/// Seçilen birden çok metin bloğunu okuma sırasına göre tek bir birleşik paragrafta toplar.
pub fn join_text_blocks(
    session: &mut PdfSession,
    page_number: u32,
    block_ids: &[String],
    registry: &FontRegistry,
) -> Result<PageEditableModel, EditError> {
    if block_ids.len() < 2 {
        return Err(EditError::NodeNotFound(
            "Birleştirmek için en az iki metin bloğu seçin.".into(),
        ));
    }

    let model = parse_page_editable_model(&session.doc, page_number)?;
    let id_set: HashSet<&str> = block_ids.iter().map(|s| s.as_str()).collect();
    let mut selected: Vec<_> = model
        .paragraphs
        .into_iter()
        .filter(|p| id_set.contains(p.block_id.as_str()))
        .collect();

    if selected.len() < 2 {
        return Err(EditError::NodeNotFound(
            "Seçilen metin bloklarından bazıları sayfada bulunamadı.".into(),
        ));
    }

    // Okuma düzeni: yukarıdan aşağı, soldan sağa
    selected.sort_by(|a, b| {
        let ay = a.bbox[3];
        let by = b.bbox[3];
        if (ay - by).abs() > a.style.font_size * 0.5 {
            by.total_cmp(&ay)
        } else {
            a.bbox[0].total_cmp(&b.bbox[0])
        }
    });

    let combined_text: String = selected
        .iter()
        .map(|p| p.text.trim())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ");

    let style = selected[0].style.clone();
    let union_rect = [
        selected.iter().map(|p| p.bbox[0]).fold(f32::INFINITY, f32::min),
        selected.iter().map(|p| p.bbox[1]).fold(f32::INFINITY, f32::min),
        selected
            .iter()
            .map(|p| p.bbox[2])
            .fold(f32::NEG_INFINITY, f32::max),
        selected
            .iter()
            .map(|p| p.bbox[3])
            .fold(f32::NEG_INFINITY, f32::max),
    ];

    let resolved = registry.resolve_for_text(
        &style.font_family,
        style.bold,
        style.italic,
        &combined_text,
    )?;
    let box_w = (union_rect[2] - union_rect[0]).max(80.0);
    let lines = wrap_paragraph_tr(
        &resolved.ttf_bytes,
        resolved.face_index,
        &combined_text,
        style.font_size,
        box_w,
    )?;
    let used = collect_used_glyphs(&lines);

    // En küçük op_start noktasından yerleştir, tüm seçili aralıkları tersten sil
    selected.sort_by_key(|p| p.op_start);
    let earliest = &selected[0];
    let insert_at = earliest.op_start;
    let enc_ctm = earliest.enclosing_ctm;

    let page_id = session.page_object_id(page_number)?;
    session.apply_mutation_with::<_, _, EditError>("Metin bloklarını birleştir", |tx| {
        let mut ops = decode_page_ops_in_tx(tx, page_id)?;
        let fname = fresh_font_name(tx, page_id)?;
        let font_handle =
            embed_subset_font_in_tx(tx, &resolved, &used, fname)?;
        register_font_in_page_resources(
            tx,
            page_id,
            &font_handle.resource_name,
            font_handle.font_obj_id,
        )?;

        for item in selected.iter().rev() {
            if item.op_end <= ops.len() && item.op_start < item.op_end {
                ops.drain(item.op_start..item.op_end);
            }
        }

        let new_ops = build_paragraph_ops(&lines, &font_handle, union_rect, &style, enc_ctm);
        let safe_pos = insert_at.min(ops.len());
        ops.splice(safe_pos..safe_pos, new_ops);
        write_page_ops_in_tx(tx, page_id, &ops)?;
        Ok(())
    })?;

    parse_page_editable_model(&session.doc, page_number)
}

/// Sütunlar veya sayfalar arasında birbirine bağlı metin akış zinciri (`FlowChain`) oluşturur.
pub fn link_text_blocks(
    session: &mut PdfSession,
    frames: Vec<FlowFrame>,
    initial_text: &str,
    style: &TextStyleSpec,
    registry: &FontRegistry,
) -> Result<FlowChain, EditError> {
    if frames.is_empty() {
        return Err(EditError::FlowChainNotFound(
            "En az bir metin çerçevesi gerekli.".into(),
        ));
    }
    for frame in &frames {
        let _ = session.page_object_id(frame.page_number)?;
    }

    let chain = FlowChain {
        id: format!("flow-{}", Uuid::new_v4()),
        frames: frames
            .into_iter()
            .enumerate()
            .map(|(i, mut f)| {
                f.rect = normalize_rect(f.rect);
                if f.frame_tag.trim().is_empty() {
                    f.frame_tag = format!("F{}", i + 1);
                }
                f
            })
            .collect(),
        text: normalize_nfc(initial_text),
        style: style.clone(),
    };

    apply_flow_chain_render(session, chain, registry, "Metin bloklarını bağla")
}

/// Mevcut bir bağlı metin akış zincirinin içeriğini veya stilini düzenleyip tüm sütun/sayfaları yeniden akıtır.
pub fn edit_flow_chain(
    session: &mut PdfSession,
    chain_id: &str,
    new_text: &str,
    style: &TextStyleSpec,
    registry: &FontRegistry,
) -> Result<FlowChain, EditError> {
    let chains = read_flow_chains(&session.doc);
    let mut chain = chains
        .into_iter()
        .find(|c| c.id == chain_id)
        .ok_or_else(|| EditError::FlowChainNotFound(chain_id.to_string()))?;
    chain.text = normalize_nfc(new_text);
    chain.style = style.clone();

    apply_flow_chain_render(session, chain, registry, "Bağlı metin zincirini güncelle")
}

/// Bağlı metin zincirinin bağlantısını kaldırır (metinleri sayfalarda statik blok olarak bırakır veya temizler).
pub fn unlink_text_blocks(session: &mut PdfSession, chain_id: &str) -> Result<(), EditError> {
    let mut chains = read_flow_chains(&session.doc);
    let before = chains.len();
    chains.retain(|c| c.id != chain_id);
    if chains.len() == before {
        return Err(EditError::FlowChainNotFound(chain_id.to_string()));
    }

    session
        .apply_mutation_with::<_, _, EditError>("Metin blok bağlantısını çöz", |tx| {
            write_flow_chains_in_tx(tx, &chains)?;
            Ok(())
        })}

fn apply_flow_chain_render(
    session: &mut PdfSession,
    chain: FlowChain,
    registry: &FontRegistry,
    undo_label: &str,
) -> Result<FlowChain, EditError> {
    let resolved = registry.resolve_for_text(
        &chain.style.font_family,
        chain.style.bold,
        chain.style.italic,
        &chain.text,
    )?;

    let line_height_pt = (chain.style.font_size * chain.style.line_height).max(chain.style.font_size);
    let mut remaining = chain.text.clone();
    let mut frame_lines: Vec<Vec<ShapedLine>> = Vec::with_capacity(chain.frames.len());

    for (idx, frame) in chain.frames.iter().enumerate() {
        let fw = (frame.rect[2] - frame.rect[0]).max(40.0);
        let fh = (frame.rect[3] - frame.rect[1]).max(line_height_pt);
        let cap_lines = (fh / line_height_pt).floor().max(1.0) as usize;

        if idx + 1 == chain.frames.len() {
            // Son çerçeve kalan metni alır (gerekirse taşma satırlarını da kapsar)
            let lines = if remaining.is_empty() {
                Vec::new()
            } else {
                wrap_paragraph_tr(
                    &resolved.ttf_bytes,
                    resolved.face_index,
                    &remaining,
                    chain.style.font_size,
                    fw,
                )?
            };
            frame_lines.push(lines);
            remaining.clear();
        } else {
            let (fitted, tail) = wrap_lines_for_frame(
                &resolved.ttf_bytes,
                resolved.face_index,
                &remaining,
                chain.style.font_size,
                fw,
                cap_lines,
            )?;
            frame_lines.push(fitted);
            remaining = tail;
        }
    }

    let all_lines: Vec<ShapedLine> = frame_lines.iter().flatten().cloned().collect();
    let used = collect_used_glyphs(&all_lines);

    let mut chains = read_flow_chains(&session.doc);
    if let Some(existing) = chains.iter_mut().find(|c| c.id == chain.id) {
        *existing = chain.clone();
    } else {
        chains.push(chain.clone());
    }

    let page_ids: Vec<(usize, ObjectId)> = chain
        .frames
        .iter()
        .enumerate()
        .map(|(i, f)| Ok((i, session.page_object_id(f.page_number)?)))
        .collect::<Result<Vec<_>, EditError>>()?;

    session.apply_mutation_with::<_, _, EditError>(undo_label, |tx| {
        // Etkilenen sayfalardaki eski /OdakFlow bloklarını temizle
        let unique_pages: HashSet<ObjectId> = page_ids.iter().map(|(_, pid)| *pid).collect();
        for &pid in &unique_pages {
            let ops = decode_page_ops_in_tx(tx, pid)?;
            let cleaned = strip_flow_chain_ops(&ops, &chain.id);
            write_page_ops_in_tx(tx, pid, &cleaned)?;
        }

        // Her sayfada alt-kümelenmiş yazıtipini bağla ve çerçeve akışını yaz
        let mut page_fonts: std::collections::HashMap<ObjectId, odak_fonts::EmbeddedFontHandle> =
            std::collections::HashMap::new();
        for &pid in &unique_pages {
            let fname = fresh_font_name(tx, pid)?;
            let handle =
                embed_subset_font_in_tx(tx, &resolved, &used, fname)?;
            register_font_in_page_resources(tx, pid, &handle.resource_name, handle.font_obj_id)?;
            page_fonts.insert(pid, handle);
        }

        for (idx, pid) in &page_ids {
            let lines = &frame_lines[*idx];
            if lines.is_empty() {
                continue;
            }
            let frame = &chain.frames[*idx];
            let handle = &page_fonts[pid];
            let mut ops = decode_page_ops_in_tx(tx, *pid)?;

            let mut props = Dictionary::new();
            props.set("ChainId", pdf_text_object(&chain.id));
            props.set("FrameTag", pdf_text_object(&frame.frame_tag));
            ops.push(Operation::new(
                "BDC",
                vec![Object::Name(b"OdakFlow".to_vec()), Object::Dictionary(props)],
            ));
            ops.extend(build_paragraph_ops(
                lines,
                handle,
                frame.rect,
                &chain.style,
                [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            ));
            ops.push(Operation::new("EMC", vec![]));

            write_page_ops_in_tx(tx, *pid, &ops)?;
        }

        write_flow_chains_in_tx(tx, &chains)?;
        Ok(())
    })?;

    Ok(chain)
}

fn wrap_lines_for_frame(
    ttf_bytes: &[u8],
    face_index: u32,
    text: &str,
    font_size: f32,
    max_width: f32,
    max_lines: usize,
) -> Result<(Vec<ShapedLine>, String), EditError> {
    if text.trim().is_empty() || max_lines == 0 {
        return Ok((Vec::new(), text.to_string()));
    }

    let mut lines = Vec::new();
    let mut paragraphs: Vec<&str> = text.split('\n').collect();
    let mut p_idx = 0usize;
    let mut leftover_chunks: Vec<String> = Vec::new();

    while p_idx < paragraphs.len() && lines.len() < max_lines {
        let para = paragraphs[p_idx].trim_end_matches('\r');
        p_idx += 1;
        if para.trim().is_empty() {
            lines.push(shape_text_tr(ttf_bytes, face_index, "", font_size)?);
            continue;
        }
        let words: Vec<&str> = para.split_whitespace().collect();
        let mut w_idx = 0usize;
        let mut current = String::new();

        while w_idx < words.len() {
            let word = words[w_idx];
            let candidate = if current.is_empty() {
                word.to_string()
            } else {
                format!("{current} {word}")
            };
            let shaped = shape_text_tr(ttf_bytes, face_index, &candidate, font_size)?;
            if shaped.width_pt <= max_width || current.is_empty() {
                current = candidate;
                w_idx += 1;
            } else {
                lines.push(shape_text_tr(ttf_bytes, face_index, &current, font_size)?);
                current.clear();
                if lines.len() >= max_lines {
                    break;
                }
            }
        }

        if !current.is_empty() && lines.len() < max_lines {
            lines.push(shape_text_tr(ttf_bytes, face_index, &current, font_size)?);
            current.clear();
        }

        if !current.is_empty() || w_idx < words.len() {
            let mut rem_para = Vec::new();
            if !current.is_empty() {
                rem_para.push(current);
            }
            for w in &words[w_idx..] {
                rem_para.push((*w).to_string());
            }
            leftover_chunks.push(rem_para.join(" "));
            break;
        }
    }

    while p_idx < paragraphs.len() {
        leftover_chunks.push(paragraphs[p_idx].to_string());
        p_idx += 1;
    }

    // Satır sayısı henüz dolmamış olsa da leftover boşsa tamamlandı
    let _ = &mut paragraphs;
    Ok((lines, leftover_chunks.join("\n")))
}

fn strip_flow_chain_ops(ops: &[Operation], chain_id: &str) -> Vec<Operation> {
    let mut out = Vec::with_capacity(ops.len());
    let mut stack: Vec<bool> = Vec::new();
    let mut skipping = 0usize;

    for op in ops {
        match op.operator.as_str() {
            "BMC" => {
                stack.push(false);
                if skipping == 0 {
                    out.push(op.clone());
                }
            }
            "BDC" => {
                let is_target = op.operands.first().and_then(|o| o.as_name().ok())
                    == Some(b"OdakFlow")
                    && op.operands.get(1).and_then(|o| match o {
                        Object::Dictionary(d) => d.get(b"ChainId").ok(),
                        _ => None,
                    }).and_then(odak_core::object_to_text).as_deref()
                        == Some(chain_id);
                stack.push(is_target);
                if is_target {
                    skipping += 1;
                } else if skipping == 0 {
                    out.push(op.clone());
                }
            }
            "EMC" => {
                let was_target = stack.pop().unwrap_or(false);
                if was_target {
                    skipping = skipping.saturating_sub(1);
                } else if skipping == 0 {
                    out.push(op.clone());
                }
            }
            _ => {
                if skipping == 0 {
                    out.push(op.clone());
                }
            }
        }
    }
    out
}

fn write_flow_chains_in_tx(
    tx: &mut DocumentTransaction<'_>,
    chains: &[FlowChain],
) -> Result<(), EditError> {
    let json_bytes = serde_json::to_vec(chains)?;
    let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
    enc.write_all(&json_bytes)?;
    let compressed = enc.finish()?;

    let mut s_dict = Dictionary::new();
    s_dict.set("Filter", Object::Name(b"FlateDecode".to_vec()));
    let stream_id = tx.add_object(Stream::new(s_dict, compressed));

    let catalog_id = tx
        .doc()
        .trailer
        .get(b"Root")
        .ok()
        .and_then(|o| o.as_reference().ok())
        .ok_or_else(|| EditError::StreamParse("Belge /Catalog nesnesi bulunamadı.".into()))?;

    let mut piece_info = tx
        .get_object(catalog_id)?
        .as_dict()
        .ok()
        .and_then(|c| c.get(b"PieceInfo").ok())
        .and_then(|o| match o {
            Object::Dictionary(d) => Some(d.clone()),
            Object::Reference(id) => tx.doc().get_dictionary(*id).ok().cloned(),
            _ => None,
        })
        .unwrap_or_default();

    let mut odak_dict = piece_info
        .get(b"OdakPDF")
        .ok()
        .and_then(|o| match o {
            Object::Dictionary(d) => Some(d.clone()),
            _ => None,
        })
        .unwrap_or_default();

    let mut priv_dict = odak_dict
        .get(b"Private")
        .ok()
        .and_then(|o| match o {
            Object::Dictionary(d) => Some(d.clone()),
            _ => None,
        })
        .unwrap_or_default();

    priv_dict.set("FlowChains", Object::Reference(stream_id));
    odak_dict.set("Private", Object::Dictionary(priv_dict));
    piece_info.set("OdakPDF", Object::Dictionary(odak_dict));

    let cat_dict = tx.get_object_mut(catalog_id)?.as_dict_mut().unwrap();
    cat_dict.set("PieceInfo", Object::Dictionary(piece_info));
    Ok(())
}

pub(crate) fn build_paragraph_ops(
    lines: &[ShapedLine],
    font_handle: &odak_fonts::EmbeddedFontHandle,
    box_rect: [f32; 4],
    style: &TextStyleSpec,
    enclosing_ctm: [f32; 6],
) -> Vec<Operation> {
    let mut ops = Vec::new();
    let wrap_ctm = !is_identity_mat(enclosing_ctm);
    if wrap_ctm {
        if let Some(inv) = invert_mat(enclosing_ctm) {
            ops.push(Operation::new("q", vec![]));
            ops.push(Operation::new(
                "cm",
                inv.iter().map(|&v| Object::Real(v as f64)).collect(),
            ));
        }
    }

    let box_w = (box_rect[2] - box_rect[0]).max(1.0);
    let ascent_pt = (font_handle.ascent_1000 as f32 / 1000.0) * style.font_size;
    let line_step = (style.font_size * style.line_height).max(style.font_size);
    let start_y = box_rect[3] - ascent_pt;

    ops.push(Operation::new("BT", vec![]));
    ops.push(Operation::new(
        "rg",
        vec![
            Object::Real(style.color_rgb[0] as f64),
            Object::Real(style.color_rgb[1] as f64),
            Object::Real(style.color_rgb[2] as f64),
        ],
    ));
    ops.push(Operation::new(
        "Tf",
        vec![
            Object::Name(font_handle.resource_name.as_bytes().to_vec()),
            Object::Real(style.font_size as f64),
        ],
    ));

    for (idx, line) in lines.iter().enumerate() {
        let y = start_y - (idx as f32) * line_step;
        let x = match style.align {
            TextAlignment::Left => box_rect[0],
            TextAlignment::Center => box_rect[0] + ((box_w - line.width_pt) * 0.5).max(0.0),
            TextAlignment::Right => box_rect[0] + (box_w - line.width_pt).max(0.0),
        };
        ops.push(Operation::new(
            "Tm",
            vec![
                1.into(),
                0.into(),
                0.into(),
                1.into(),
                Object::Real(x as f64),
                Object::Real(y as f64),
            ],
        ));
        if !line.glyphs.is_empty() {
            ops.push(Operation::new(
                "TJ",
                vec![encode_shaped_line_to_tj(line, font_handle)],
            ));
        }
    }

    ops.push(Operation::new("ET", vec![]));
    if wrap_ctm && invert_mat(enclosing_ctm).is_some() {
        ops.push(Operation::new("Q", vec![]));
    }
    ops
}

pub(crate) fn decode_page_ops_in_tx(
    tx: &DocumentTransaction<'_>,
    page_id: ObjectId,
) -> Result<Vec<Operation>, odak_core::CoreError> {
    let raw = tx
        .doc()
        .get_page_content_with_limit(page_id, 64 * 1024 * 1024)
        .unwrap_or_default();
    if raw.is_empty() {
        return Ok(Vec::new());
    }
    Content::decode(&raw)
        .map(|c| c.operations)
        .map_err(|e| odak_core::CoreError::PdfParse(e.to_string()))
}

pub(crate) fn write_page_ops_in_tx(
    tx: &mut DocumentTransaction<'_>,
    page_id: ObjectId,
    ops: &[Operation],
) -> Result<(), odak_core::CoreError> {
    let raw = (Content {
        operations: ops.to_vec(),
    })
    .encode()
    .map_err(|e| odak_core::CoreError::PdfParse(e.to_string()))?;

    let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
    enc.write_all(&raw)?;
    let compressed = enc.finish()?;

    let mut s_dict = Dictionary::new();
    s_dict.set("Filter", Object::Name(b"FlateDecode".to_vec()));
    let stream_id = tx.add_object(Stream::new(s_dict, compressed));
    let page_dict = tx.get_object_mut(page_id)?.as_dict_mut().unwrap();
    page_dict.set("Contents", Object::Reference(stream_id));
    Ok(())
}

fn resolve_inherited_page_resources(doc: &Document, page_id: ObjectId) -> Option<Dictionary> {
    let mut cur = doc
        .get_dictionary(page_id)
        .ok()
        .and_then(|d| d.get(b"Parent").ok())
        .and_then(|o| o.as_reference().ok());
    for _ in 0..16 {
        let pid = cur?;
        let Ok(pdict) = doc.get_dictionary(pid) else {
            return None;
        };
        if let Ok(res_obj) = pdict.get(b"Resources") {
            match res_obj {
                Object::Dictionary(d) => return Some(d.clone()),
                Object::Reference(rid) => {
                    if let Ok(d) = doc.get_dictionary(*rid) {
                        return Some(d.clone());
                    }
                }
                _ => {}
            }
        }
        cur = pdict.get(b"Parent").ok().and_then(|o| o.as_reference().ok());
    }
    None
}

fn count_resources_ref_holders(doc: &Document, target_res_id: ObjectId) -> usize {
    doc.objects
        .values()
        .filter(|obj| {
            obj.as_dict()
                .ok()
                .and_then(|d| d.get(b"Resources").ok())
                .and_then(|o| o.as_reference().ok())
                == Some(target_res_id)
        })
        .count()
}

pub(crate) fn ensure_unique_page_resources_id(
    tx: &mut DocumentTransaction<'_>,
    page_id: ObjectId,
) -> Result<ObjectId, odak_core::CoreError> {
    let existing = tx
        .get_object(page_id)?
        .as_dict()
        .ok()
        .and_then(|d| d.get(b"Resources").ok().cloned());

    match existing {
        Some(Object::Reference(res_id)) => {
            // Başka bir sayfa veya /Pages düğümü aynı /Resources nesnesini paylaşıyorsa izole kopya üret
            let ref_count = count_resources_ref_holders(tx.doc(), res_id);
            if ref_count <= 1 {
                Ok(res_id)
            } else {
                let cloned = tx.get_object(res_id)?.clone();
                let new_id = tx.add_object(cloned);
                let p_dict = tx.get_object_mut(page_id)?.as_dict_mut().unwrap();
                p_dict.set("Resources", Object::Reference(new_id));
                Ok(new_id)
            }
        }
        Some(Object::Dictionary(d)) => {
            let new_id = tx.add_object(d);
            let p_dict = tx.get_object_mut(page_id)?.as_dict_mut().unwrap();
            p_dict.set("Resources", Object::Reference(new_id));
            Ok(new_id)
        }
        _ => {
            let base = resolve_inherited_page_resources(tx.doc(), page_id).unwrap_or_default();
            let new_id = tx.add_object(base);
            let p_dict = tx.get_object_mut(page_id)?.as_dict_mut().unwrap();
            p_dict.set("Resources", Object::Reference(new_id));
            Ok(new_id)
        }
    }
}

pub(crate) fn add_resource_to_page_tx(
    tx: &mut DocumentTransaction<'_>,
    page_id: ObjectId,
    category: &[u8],
    prefix: &str,
    target: Object,
) -> Result<String, odak_core::CoreError> {
    let res_id = ensure_unique_page_resources_id(tx, page_id)?;
    let cat_entry = tx
        .get_object(res_id)?
        .as_dict()
        .ok()
        .and_then(|r| r.get(category).ok().cloned());

    let mut cat_dict = match cat_entry {
        Some(Object::Reference(cid)) => {
            tx.get_object(cid)?.as_dict().ok().cloned().unwrap_or_default()
        }
        Some(Object::Dictionary(d)) => d,
        _ => Dictionary::new(),
    };

    let mut counter = 1usize;
    let name = loop {
        let cand = format!("{prefix}{counter}");
        if !cat_dict.has(cand.as_bytes()) {
            break cand;
        }
        counter += 1;
    };
    cat_dict.set(name.as_bytes().to_vec(), target);

    let res_dict = tx.get_object_mut(res_id)?.as_dict_mut().unwrap();
    res_dict.set(category.to_vec(), Object::Dictionary(cat_dict));

    Ok(name)
}

pub(crate) fn register_font_in_page_resources(
    tx: &mut DocumentTransaction<'_>,
    page_id: ObjectId,
    resource_name: &str,
    font_obj_id: ObjectId,
) -> Result<(), odak_core::CoreError> {
    let res_id = ensure_unique_page_resources_id(tx, page_id)?;
    let font_entry = tx
        .get_object(res_id)?
        .as_dict()
        .ok()
        .and_then(|r| r.get(b"Font").ok().cloned());

    let mut d = match font_entry {
        Some(Object::Reference(fid)) => {
            tx.get_object(fid)?.as_dict().ok().cloned().unwrap_or_default()
        }
        Some(Object::Dictionary(existing)) => existing,
        _ => Dictionary::new(),
    };
    d.set(resource_name.as_bytes().to_vec(), Object::Reference(font_obj_id));
    let res_dict = tx.get_object_mut(res_id)?.as_dict_mut().unwrap();
    res_dict.set("Font", Object::Dictionary(d));
    Ok(())
}

pub(crate) fn fresh_font_name(
    tx: &mut DocumentTransaction<'_>,
    page_id: ObjectId,
) -> Result<String, odak_core::CoreError> {
    let res_id = ensure_unique_page_resources_id(tx, page_id)?;
    let existing = tx
        .get_object(res_id)?
        .as_dict()
        .ok()
        .and_then(|r| r.get(b"Font").ok())
        .and_then(|f| match f {
            Object::Dictionary(d) => Some(d.clone()),
            Object::Reference(fid) => tx.doc().get_dictionary(*fid).ok().cloned(),
            _ => None,
        })
        .unwrap_or_default();

    let mut idx = 1usize;
    loop {
        let cand = format!("F_ODAK{idx}");
        if !existing.has(cand.as_bytes()) {
            return Ok(cand);
        }
        idx += 1;
    }
}
