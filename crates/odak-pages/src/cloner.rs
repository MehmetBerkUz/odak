use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Write;

use flate2::write::ZlibEncoder;
use flate2::Compression;
use image::{DynamicImage, GenericImageView};
use lopdf::content::{Content, Operation};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream};
use odak_core::{
    object_to_text, pdf_text_object, BookmarkDestType, BookmarkNode, CoreError,
    DocumentTransaction,
};
use odak_fonts::{
    collect_used_glyphs, embed_subset_font_in_tx, encode_shaped_line_to_tj, wrap_paragraph_tr,
    FontRegistry,
};
use odak_tr_locale::normalize_nfc;

use crate::error::PagesError;

/// Belge kök `/Pages` nesnesinin `ObjectId` kimliğini çözümler.
pub fn resolve_root_pages_id_tx(tx: &DocumentTransaction<'_>) -> Result<ObjectId, PagesError> {
    let catalog_id = tx
        .doc()
        .trailer
        .get(b"Root")
        .ok()
        .and_then(|o| o.as_reference().ok())
        .ok_or_else(|| PagesError::Message("Belge /Catalog nesnesi bulunamadı.".into()))?;
    let catalog = tx.doc().get_dictionary(catalog_id).map_err(CoreError::from)?;
    catalog
        .get(b"Pages")
        .ok()
        .and_then(|o| o.as_reference().ok())
        .ok_or_else(|| PagesError::Message("Belge kök /Pages sözlüğü bulunamadı.".into()))
}

/// Bir sayfanın `/Parent` zincirinden kalıtılan `/MediaBox`, `/CropBox`, `/Rotate` ve `/Resources`
/// özniteliklerini sayfa sözlüğüne doğrudan yazar (sıralama/çıkarma sonrası kaybolmaması için).
pub fn materialize_page_inherited_attrs(
    doc: &Document,
    page_id: ObjectId,
    target_dict: &mut Dictionary,
) {
    let keys: [&[u8]; 4] = [b"MediaBox", b"CropBox", b"Rotate", b"Resources"];
    for key in keys {
        if target_dict.has(key) {
            continue;
        }
        let mut curr = doc
            .get_dictionary(page_id)
            .ok()
            .and_then(|d| d.get(b"Parent").ok())
            .and_then(|o| o.as_reference().ok());
        let mut guard = 0usize;
        while let Some(pid) = curr {
            if guard > 64 {
                break;
            }
            guard += 1;
            let Ok(pdict) = doc.get_dictionary(pid) else {
                break;
            };
            if let Ok(val) = pdict.get(key) {
                target_dict.set(key.to_vec(), val.clone());
                break;
            }
            curr = pdict.get(b"Parent").ok().and_then(|o| o.as_reference().ok());
        }
    }

    if !target_dict.has(b"MediaBox") {
        target_dict.set(
            "MediaBox",
            Object::Array(vec![
                Object::Real(0.0),
                Object::Real(0.0),
                Object::Real(595.28),
                Object::Real(841.89),
            ]),
        );
    }
}

/// İç içe `/Pages` ağacını tek düzeyli köke düzleştirir ve tüm yaprak sayfalara
/// kalıtılan kutu/döndürme/kaynak özniteliklerini somutlaştırır.
pub fn flatten_pages_tree_in_tx(
    tx: &mut DocumentTransaction<'_>,
) -> Result<(ObjectId, Vec<ObjectId>), PagesError> {
    let root_pages_id = resolve_root_pages_id_tx(tx)?;
    let ordered_pages: Vec<ObjectId> = tx.doc().get_pages().into_values().collect();
    if ordered_pages.is_empty() {
        return Err(PagesError::EmptyDocument);
    }

    let mut materialized: Vec<(ObjectId, Dictionary)> = Vec::with_capacity(ordered_pages.len());
    for &pid in &ordered_pages {
        let mut dict = tx
            .doc()
            .get_dictionary(pid)
            .map_err(CoreError::from)?
            .clone();
        materialize_page_inherited_attrs(tx.doc(), pid, &mut dict);
        dict.set("Type", Object::Name(b"Page".to_vec()));
        dict.set("Parent", Object::Reference(root_pages_id));
        materialized.push((pid, dict));
    }

    for (pid, dict) in materialized {
        tx.set_object(pid, dict);
    }

    let kids: Vec<Object> = ordered_pages
        .iter()
        .map(|&id| Object::Reference(id))
        .collect();
    let mut root_dict = tx
        .doc()
        .get_dictionary(root_pages_id)
        .map_err(CoreError::from)?
        .clone();
    root_dict.set("Type", Object::Name(b"Pages".to_vec()));
    root_dict.set("Count", Object::Integer(ordered_pages.len() as i64));
    root_dict.set("Kids", Object::Array(kids));
    root_dict.remove(b"MediaBox");
    root_dict.remove(b"CropBox");
    root_dict.remove(b"Rotate");
    root_dict.remove(b"Resources");
    tx.set_object(root_pages_id, root_dict);

    Ok((root_pages_id, ordered_pages))
}

/// Kök `/Pages` sözlüğündeki `/Kids` ve `/Count` alanlarını günceller.
pub fn set_root_pages_kids_in_tx(
    tx: &mut DocumentTransaction<'_>,
    root_pages_id: ObjectId,
    kids: &[ObjectId],
) -> Result<(), PagesError> {
    if kids.is_empty() {
        return Err(PagesError::EmptyDocument);
    }
    let mut root_dict = tx
        .doc()
        .get_dictionary(root_pages_id)
        .map_err(CoreError::from)?
        .clone();
    root_dict.set("Type", Object::Name(b"Pages".to_vec()));
    root_dict.set("Count", Object::Integer(kids.len() as i64));
    root_dict.set(
        "Kids",
        Object::Array(kids.iter().map(|&id| Object::Reference(id)).collect()),
    );
    tx.set_object(root_pages_id, root_dict);
    Ok(())
}

/// Bir grup kaynak sayfayı tek toplu eşleme içinde derin kopyalar (sayfalar arası bağlantıları korur,
/// paylaşılan yazıtipi/görselleri yalnızca bir kez çoğaltır, döngülere karşı güvenlidir).
pub fn clone_pages_batch_into_tx(
    src_doc: &Document,
    src_page_ids: &[ObjectId],
    dst_tx: &mut DocumentTransaction<'_>,
    dst_pages_id: ObjectId,
    id_map: &mut HashMap<ObjectId, ObjectId>,
) -> Result<Vec<ObjectId>, PagesError> {
    let src_page_set: HashSet<ObjectId> = src_doc.get_pages().into_values().collect();
    let mut allocated = Vec::with_capacity(src_page_ids.len());

    // Önce hedeflenen tüm sayfa kimliklerini haritaya kaydet (kopyalanan sayfalar arası /Dest korunsun)
    for &src_pid in src_page_ids {
        let dst_pid = *id_map
            .entry(src_pid)
            .or_insert_with(|| dst_tx.add_object(Dictionary::new()));
        allocated.push((src_pid, dst_pid));
    }

    for (src_pid, dst_pid) in &allocated {
        let mut base_dict = src_doc
            .get_dictionary(*src_pid)
            .map_err(CoreError::from)?
            .clone();
        materialize_page_inherited_attrs(src_doc, *src_pid, &mut base_dict);
        base_dict.remove(b"Parent");
        base_dict.remove(b"StructParents");
        base_dict.remove(b"B");

        let mut cloned_dict = Dictionary::new();
        for (k, v) in base_dict.iter() {
            let cloned_val = clone_object_deep(src_doc, v, dst_tx, &src_page_set, id_map)?;
            cloned_dict.set(k.clone(), cloned_val);
        }
        cloned_dict.set("Type", Object::Name(b"Page".to_vec()));
        cloned_dict.set("Parent", Object::Reference(dst_pages_id));
        dst_tx.set_object(*dst_pid, cloned_dict);
    }

    Ok(allocated.into_iter().map(|(_, dst)| dst).collect())
}

/// Tek bir sayfayı hedef işleme derin kopyalar.
pub fn deep_clone_page_into_tx(
    src_doc: &Document,
    src_page_id: ObjectId,
    dst_tx: &mut DocumentTransaction<'_>,
    dst_pages_id: ObjectId,
    id_map: &mut HashMap<ObjectId, ObjectId>,
) -> Result<ObjectId, PagesError> {
    let mut out = clone_pages_batch_into_tx(src_doc, &[src_page_id], dst_tx, dst_pages_id, id_map)?;
    Ok(out.remove(0))
}

pub(crate) fn clone_object_deep(
    src_doc: &Document,
    obj: &Object,
    dst_tx: &mut DocumentTransaction<'_>,
    src_page_set: &HashSet<ObjectId>,
    id_map: &mut HashMap<ObjectId, ObjectId>,
) -> Result<Object, PagesError> {
    match obj {
        Object::Reference(orig_id) => {
            if let Some(&mapped) = id_map.get(orig_id) {
                return Ok(Object::Reference(mapped));
            }
            if src_page_set.contains(orig_id) {
                return Ok(Object::Null);
            }
            let Ok(src_target) = src_doc.get_object(*orig_id) else {
                return Ok(Object::Null);
            };
            let new_id = dst_tx.add_object(Object::Null);
            id_map.insert(*orig_id, new_id);
            let cloned_target =
                clone_object_deep(src_doc, src_target, dst_tx, src_page_set, id_map)?;
            dst_tx.set_object(new_id, cloned_target);
            Ok(Object::Reference(new_id))
        }
        Object::Array(arr) => {
            let mut out = Vec::with_capacity(arr.len());
            for item in arr {
                out.push(clone_object_deep(src_doc, item, dst_tx, src_page_set, id_map)?);
            }
            Ok(Object::Array(out))
        }
        Object::Dictionary(dict) => {
            let mut out = Dictionary::new();
            for (k, v) in dict.iter() {
                if k == b"StructParent" || k == b"StructParents" {
                    continue;
                }
                let val = clone_object_deep(src_doc, v, dst_tx, src_page_set, id_map)?;
                out.set(k.clone(), val);
            }
            Ok(Object::Dictionary(out))
        }
        Object::Stream(stream) => {
            let mut out_dict = Dictionary::new();
            for (k, v) in stream.dict.iter() {
                let val = clone_object_deep(src_doc, v, dst_tx, src_page_set, id_map)?;
                out_dict.set(k.clone(), val);
            }
            let mut new_stream = Stream::new(out_dict, stream.content.clone());
            new_stream.allows_compression = stream.allows_compression;
            Ok(Object::Stream(new_stream))
        }
        other => Ok(other.clone()),
    }
}

/// Görsel baytlarından yeni bir PDF sayfası üretir (RGBA şeffaflığı için `/SMask` korur, DPI veya A4 ölçekler).
pub fn build_image_page_in_tx(
    tx: &mut DocumentTransaction<'_>,
    pages_id: ObjectId,
    image_bytes: &[u8],
    dpi: Option<u32>,
    fit_a4: bool,
) -> Result<ObjectId, PagesError> {
    let dyn_img = image::load_from_memory(image_bytes)?;
    let (iw, ih) = dyn_img.dimensions();
    let img_id = embed_image_xobject_in_tx(tx, &dyn_img)?;

    let (nat_w_pt, nat_h_pt) = if let Some(d) = dpi.filter(|&v| v >= 72) {
        (iw as f32 * 72.0 / d as f32, ih as f32 * 72.0 / d as f32)
    } else {
        ((iw as f32).max(1.0), (ih as f32).max(1.0))
    };

    let (page_w, page_h, draw_x, draw_y, draw_w, draw_h) = if fit_a4 {
        let (aw, ah) = if iw > ih {
            (841.89f32, 595.28f32)
        } else {
            (595.28f32, 841.89f32)
        };
        let margin = 24.0f32;
        let max_w = (aw - margin * 2.0).max(10.0);
        let max_h = (ah - margin * 2.0).max(10.0);
        let s = (max_w / nat_w_pt.max(1.0)).min(max_h / nat_h_pt.max(1.0));
        let dw = nat_w_pt * s;
        let dh = nat_h_pt * s;
        (aw, ah, (aw - dw) * 0.5, (ah - dh) * 0.5, dw, dh)
    } else {
        let pw = nat_w_pt.clamp(72.0, 2400.0);
        let ph = nat_h_pt.clamp(72.0, 2400.0);
        let s = (pw / nat_w_pt.max(1.0)).min(ph / nat_h_pt.max(1.0));
        let dw = nat_w_pt * s;
        let dh = nat_h_pt * s;
        (pw, ph, (pw - dw) * 0.5, (ph - dh) * 0.5, dw, dh)
    };

    let ops = vec![
        Operation::new("q", vec![]),
        Operation::new(
            "cm",
            vec![
                Object::Real(draw_w as f64),
                0.into(),
                0.into(),
                Object::Real(draw_h as f64),
                Object::Real(draw_x as f64),
                Object::Real(draw_y as f64),
            ],
        ),
        Operation::new("Do", vec![Object::Name(b"Im1".to_vec())]),
        Operation::new("Q", vec![]),
    ];

    let raw = (Content { operations: ops })
        .encode()
        .map_err(|e| CoreError::PdfParse(e.to_string()))?;
    let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
    enc.write_all(&raw)?;
    let compressed = enc.finish()?;

    let mut s_dict = Dictionary::new();
    s_dict.set("Filter", Object::Name(b"FlateDecode".to_vec()));
    let content_id = tx.add_object(Stream::new(s_dict, compressed));

    let mut xobj_dict = Dictionary::new();
    xobj_dict.set("Im1", Object::Reference(img_id));
    let mut res_dict = Dictionary::new();
    res_dict.set("XObject", Object::Dictionary(xobj_dict));
    let res_id = tx.add_object(res_dict);

    let media_box = vec![
        Object::Real(0.0),
        Object::Real(0.0),
        Object::Real(page_w as f64),
        Object::Real(page_h as f64),
    ];
    let mut page_dict = Dictionary::new();
    page_dict.set("Type", Object::Name(b"Page".to_vec()));
    page_dict.set("Parent", Object::Reference(pages_id));
    page_dict.set("MediaBox", Object::Array(media_box.clone()));
    page_dict.set("CropBox", Object::Array(media_box));
    page_dict.set("Resources", Object::Reference(res_id));
    page_dict.set("Contents", Object::Reference(content_id));

    Ok(tx.add_object(page_dict))
}

/// UTF-8 düz metin (`.txt`/`.md`) dosyalarını Türkçe karakterleri koruyarak bir veya daha çok A4 PDF sayfasına sarar.
pub fn build_text_pages_in_tx(
    tx: &mut DocumentTransaction<'_>,
    pages_id: ObjectId,
    utf8_text: &str,
    registry: &FontRegistry,
) -> Result<Vec<ObjectId>, PagesError> {
    let nfc = normalize_nfc(utf8_text);
    let page_w = 595.28f32;
    let page_h = 841.89f32;
    let margin_x = 48.0f32;
    let margin_y = 54.0f32;
    let font_size = 11.0f32;
    let line_height = font_size * 1.42;
    let max_w = page_w - margin_x * 2.0;

    let resolved = registry.resolve_for_text("Liberation Sans", false, false, &nfc)?;
    let shaped_lines =
        wrap_paragraph_tr(&resolved.ttf_bytes, resolved.face_index, &nfc, font_size, max_w)?;
    let used_glyphs = collect_used_glyphs(&shaped_lines);
    let font_handle = embed_subset_font_in_tx(tx, &resolved, &used_glyphs, "F_ODAK1".into())?;

    let usable_h = page_h - margin_y * 2.0;
    let lines_per_page = ((usable_h / line_height).floor() as usize).max(1);

    let chunks: Vec<&_> = if shaped_lines.is_empty() {
        vec![&shaped_lines[..]]
    } else {
        shaped_lines.chunks(lines_per_page).collect()
    };

    let mut page_ids = Vec::with_capacity(chunks.len());
    for chunk in chunks {
        let mut ops = vec![
            Operation::new("BT", vec![]),
            Operation::new("rg", vec![0.05.into(), 0.07.into(), 0.12.into()]),
            Operation::new(
                "Tf",
                vec![
                    Object::Name(font_handle.resource_name.as_bytes().to_vec()),
                    Object::Real(font_size as f64),
                ],
            ),
        ];

        let mut y = page_h - margin_y - font_size;
        for line in chunk {
            ops.push(Operation::new(
                "Tm",
                vec![
                    1.into(),
                    0.into(),
                    0.into(),
                    1.into(),
                    Object::Real(margin_x as f64),
                    Object::Real(y as f64),
                ],
            ));
            ops.push(Operation::new(
                "TJ",
                vec![encode_shaped_line_to_tj(line, &font_handle)],
            ));
            y -= line_height;
        }
        ops.push(Operation::new("ET", vec![]));

        let raw = (Content { operations: ops })
            .encode()
            .map_err(|e| CoreError::PdfParse(e.to_string()))?;
        let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
        enc.write_all(&raw)?;
        let compressed = enc.finish()?;

        let mut s_dict = Dictionary::new();
        s_dict.set("Filter", Object::Name(b"FlateDecode".to_vec()));
        let content_id = tx.add_object(Stream::new(s_dict, compressed));

        let mut font_dict = Dictionary::new();
        font_dict.set(
            font_handle.resource_name.as_bytes().to_vec(),
            Object::Reference(font_handle.font_obj_id),
        );
        let mut res_dict = Dictionary::new();
        res_dict.set("Font", Object::Dictionary(font_dict));
        let res_id = tx.add_object(res_dict);

        let media_box = vec![
            Object::Real(0.0),
            Object::Real(0.0),
            Object::Real(page_w as f64),
            Object::Real(page_h as f64),
        ];
        let mut page_dict = Dictionary::new();
        page_dict.set("Type", Object::Name(b"Page".to_vec()));
        page_dict.set("Parent", Object::Reference(pages_id));
        page_dict.set("MediaBox", Object::Array(media_box.clone()));
        page_dict.set("CropBox", Object::Array(media_box));
        page_dict.set("Resources", Object::Reference(res_id));
        page_dict.set("Contents", Object::Reference(content_id));
        page_ids.push(tx.add_object(page_dict));
    }

    Ok(page_ids)
}

pub(crate) fn embed_image_xobject_in_tx(
    tx: &mut DocumentTransaction<'_>,
    dyn_img: &DynamicImage,
) -> Result<ObjectId, PagesError> {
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

/// `"1-3, 5, 7-9"` biçimindeki sayfa aralığı ifadesini doğrulanmış 1-tabanlı sayfa listesine çözer.
pub fn parse_page_range_expression(expr: &str, max_page: u32) -> Result<Vec<u32>, PagesError> {
    let trimmed = expr.trim();
    if trimmed.is_empty() {
        return Err(PagesError::InvalidRange("Sayfa aralığı boş olamaz.".into()));
    }
    let mut out = Vec::new();
    for part in trimmed.split([',', ';']) {
        let seg = part.trim();
        if seg.is_empty() {
            continue;
        }
        if let Some((a_str, b_str)) = seg.split_once('-') {
            let start: u32 = a_str
                .trim()
                .parse()
                .map_err(|_| PagesError::InvalidRange(format!("Geçersiz başlangıç: '{seg}'")))?;
            let end: u32 = b_str
                .trim()
                .parse()
                .map_err(|_| PagesError::InvalidRange(format!("Geçersiz bitiş: '{seg}'")))?;
            if start == 0 || end == 0 || start > end || end > max_page {
                return Err(PagesError::InvalidRange(format!(
                    "Sayfa aralığı belge sınırları (1-{max_page}) dışında: '{seg}'"
                )));
            }
            for p in start..=end {
                out.push(p);
            }
        } else {
            let p: u32 = seg
                .parse()
                .map_err(|_| PagesError::InvalidRange(format!("Geçersiz sayfa numarası: '{seg}'")))?;
            if p == 0 || p > max_page {
                return Err(PagesError::InvalidRange(format!(
                    "Sayfa numarası ({p}) 1-{max_page} aralığında olmalıdır."
                )));
            }
            out.push(p);
        }
    }
    if out.is_empty() {
        return Err(PagesError::InvalidRange("Geçerli sayfa bulunamadı.".into()));
    }
    Ok(out)
}

/// Eski sayfa numaralarından yeni sayfa numaralarına (`old -> new`) yer imi ağacını eşler.
/// Hedef sayfası eşlemede bulunmayan yaprak yer imleri temizlenir; alt düğümleri kalan ebeveynler korunur.
pub fn remap_bookmarks_for_page_map(
    nodes: &[BookmarkNode],
    page_remap: &HashMap<u32, u32>,
) -> Vec<BookmarkNode> {
    let mut out = Vec::new();
    for node in nodes {
        let mapped_children = remap_bookmarks_for_page_map(&node.children, page_remap);
        match node.target_page {
            Some(old_p) => {
                if let Some(&new_p) = page_remap.get(&old_p) {
                    let mut cloned = node.clone();
                    cloned.target_page = Some(new_p);
                    cloned.children = mapped_children;
                    out.push(cloned);
                } else {
                    out.extend(mapped_children);
                }
            }
            None => {
                if !mapped_children.is_empty() {
                    let mut cloned = node.clone();
                    cloned.children = mapped_children;
                    out.push(cloned);
                }
            }
        }
    }
    out
}

/// Mevcut `DocumentTransaction` içinde `/Outlines` ağacını güncel `page_map` ile yazar.
pub fn write_bookmarks_in_tx(
    tx: &mut DocumentTransaction<'_>,
    roots: &[BookmarkNode],
    page_map: &BTreeMap<u32, ObjectId>,
) -> Result<(), PagesError> {
    let catalog_id = tx
        .doc()
        .trailer
        .get(b"Root")
        .ok()
        .and_then(|o| o.as_reference().ok())
        .ok_or_else(|| PagesError::Message("Belge /Catalog nesnesi bulunamadı.".into()))?;

    if roots.is_empty() {
        let mut catalog_dict = tx
            .doc()
            .get_dictionary(catalog_id)
            .map_err(CoreError::from)?
            .clone();
        catalog_dict.remove(b"Outlines");
        tx.set_object(catalog_id, catalog_dict);
        return Ok(());
    }

    let outlines_root_id = tx.add_object(Dictionary::new());
    let (first_id, last_id, visible_total) =
        write_bookmark_siblings_in_tx(tx, roots, outlines_root_id, page_map)?;

    let mut root_dict = Dictionary::new();
    root_dict.set("Type", Object::Name(b"Outlines".to_vec()));
    if let Some(fid) = first_id {
        root_dict.set("First", Object::Reference(fid));
    }
    if let Some(lid) = last_id {
        root_dict.set("Last", Object::Reference(lid));
    }
    root_dict.set("Count", Object::Integer(visible_total));
    tx.set_object(outlines_root_id, root_dict);

    let mut catalog_dict = tx
        .doc()
        .get_dictionary(catalog_id)
        .map_err(CoreError::from)?
        .clone();
    catalog_dict.set("Outlines", Object::Reference(outlines_root_id));
    tx.set_object(catalog_id, catalog_dict);
    Ok(())
}

fn write_bookmark_siblings_in_tx(
    tx: &mut DocumentTransaction<'_>,
    nodes: &[BookmarkNode],
    parent_id: ObjectId,
    page_map: &BTreeMap<u32, ObjectId>,
) -> Result<(Option<ObjectId>, Option<ObjectId>, i64), PagesError> {
    if nodes.is_empty() {
        return Ok((None, None, 0));
    }
    let ids: Vec<ObjectId> = nodes.iter().map(|_| tx.add_object(Dictionary::new())).collect();
    let mut visible_count = 0i64;

    for (idx, node) in nodes.iter().enumerate() {
        let my_id = ids[idx];
        let (child_first, child_last, child_visible) =
            write_bookmark_siblings_in_tx(tx, &node.children, my_id, page_map)?;

        let mut dict = Dictionary::new();
        dict.set("Title", pdf_text_object(&node.title));
        dict.set("Parent", Object::Reference(parent_id));
        if idx > 0 {
            dict.set("Prev", Object::Reference(ids[idx - 1]));
        }
        if idx + 1 < ids.len() {
            dict.set("Next", Object::Reference(ids[idx + 1]));
        }
        if let Some(cf) = child_first {
            dict.set("First", Object::Reference(cf));
        }
        if let Some(cl) = child_last {
            dict.set("Last", Object::Reference(cl));
        }
        if !node.children.is_empty() {
            let signed_count = if node.expanded {
                child_visible
            } else {
                -child_visible
            };
            dict.set("Count", Object::Integer(signed_count));
        }

        if let Some(p) = node.target_page {
            if let Some(&pid) = page_map.get(&p) {
                let mut arr = vec![Object::Reference(pid)];
                match node.dest_type {
                    BookmarkDestType::FitH => {
                        arr.push(Object::Name(b"FitH".to_vec()));
                        arr.push(
                            node.dest_top
                                .map(|v| Object::Real(v as f64))
                                .unwrap_or(Object::Null),
                        );
                    }
                    BookmarkDestType::XYZ => {
                        arr.push(Object::Name(b"XYZ".to_vec()));
                        arr.push(Object::Null);
                        arr.push(
                            node.dest_top
                                .map(|v| Object::Real(v as f64))
                                .unwrap_or(Object::Null),
                        );
                        arr.push(
                            node.dest_zoom
                                .map(|v| Object::Real(v as f64))
                                .unwrap_or(Object::Null),
                        );
                    }
                    BookmarkDestType::FitV => arr.push(Object::Name(b"FitV".to_vec())),
                    _ => arr.push(Object::Name(b"Fit".to_vec())),
                }
                dict.set("Dest", Object::Array(arr));
            }
        }

        if let Some(rgb) = node.color_rgb {
            dict.set(
                "C",
                Object::Array(rgb.iter().map(|&c| Object::Real(c as f64)).collect()),
            );
        }
        let mut flags = 0i64;
        if node.italic {
            flags |= 1;
        }
        if node.bold {
            flags |= 2;
        }
        if flags != 0 {
            dict.set("F", Object::Integer(flags));
        }

        tx.set_object(my_id, dict);
        visible_count += 1 + if node.expanded { child_visible } else { 0 };
    }

    Ok((Some(ids[0]), Some(*ids.last().unwrap()), visible_count))
}

pub(crate) fn decode_page_ops_in_tx(
    tx: &DocumentTransaction<'_>,
    page_id: ObjectId,
) -> Result<Vec<Operation>, PagesError> {
    let raw = tx
        .doc()
        .get_page_content_with_limit(page_id, 64 * 1024 * 1024)
        .unwrap_or_default();
    if raw.is_empty() {
        return Ok(Vec::new());
    }
    Content::decode(&raw)
        .map(|c| c.operations)
        .map_err(|e| PagesError::Core(CoreError::PdfParse(e.to_string())))
}

pub(crate) fn write_page_ops_in_tx(
    tx: &mut DocumentTransaction<'_>,
    page_id: ObjectId,
    ops: &[Operation],
) -> Result<(), PagesError> {
    let raw = (Content {
        operations: ops.to_vec(),
    })
    .encode()
    .map_err(|e| PagesError::Core(CoreError::PdfParse(e.to_string())))?;

    let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
    enc.write_all(&raw)?;
    let compressed = enc.finish()?;

    let mut s_dict = Dictionary::new();
    s_dict.set("Filter", Object::Name(b"FlateDecode".to_vec()));
    let stream_id = tx.add_object(Stream::new(s_dict, compressed));
    let mut page_dict = tx
        .doc()
        .get_dictionary(page_id)
        .map_err(CoreError::from)?
        .clone();
    page_dict.set("Contents", Object::Reference(stream_id));
    tx.set_object(page_id, page_dict);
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

pub(crate) fn ensure_unique_page_resources_id(
    tx: &mut DocumentTransaction<'_>,
    page_id: ObjectId,
) -> Result<ObjectId, PagesError> {
    let existing = tx
        .doc()
        .get_dictionary(page_id)
        .ok()
        .and_then(|d| d.get(b"Resources").ok().cloned());

    match existing {
        Some(Object::Reference(res_id)) => {
            let ref_count = tx
                .doc()
                .objects
                .values()
                .filter(|obj| {
                    obj.as_dict()
                        .ok()
                        .and_then(|d| d.get(b"Resources").ok())
                        .and_then(|o| o.as_reference().ok())
                        == Some(res_id)
                })
                .count();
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

pub(crate) fn fresh_font_name(
    tx: &mut DocumentTransaction<'_>,
    page_id: ObjectId,
) -> Result<String, PagesError> {
    let res_id = ensure_unique_page_resources_id(tx, page_id)?;
    let existing = tx
        .doc()
        .get_dictionary(res_id)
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
        let cand = format!("F_ODAKB{idx}");
        if !existing.has(cand.as_bytes()) {
            return Ok(cand);
        }
        idx += 1;
    }
}

pub(crate) fn register_font_in_page_resources(
    tx: &mut DocumentTransaction<'_>,
    page_id: ObjectId,
    resource_name: &str,
    font_obj_id: ObjectId,
) -> Result<(), PagesError> {
    let res_id = ensure_unique_page_resources_id(tx, page_id)?;
    let font_entry = tx
        .doc()
        .get_dictionary(res_id)
        .ok()
        .and_then(|r| r.get(b"Font").ok().cloned());

    let mut d = match font_entry {
        Some(Object::Reference(fid)) => tx
            .doc()
            .get_dictionary(fid)
            .ok()
            .cloned()
            .unwrap_or_default(),
        Some(Object::Dictionary(existing)) => existing,
        _ => Dictionary::new(),
    };
    d.set(resource_name.as_bytes().to_vec(), Object::Reference(font_obj_id));
    let res_dict = tx.get_object_mut(res_id)?.as_dict_mut().unwrap();
    res_dict.set("Font", Object::Dictionary(d));
    Ok(())
}

pub(crate) fn strip_odak_artifact(ops: &[Operation], target_tag: &str) -> Vec<Operation> {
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
                    == Some(b"Artifact")
                    && op
                        .operands
                        .get(1)
                        .and_then(|o| match o {
                            Object::Dictionary(d) => d.get(b"OdakTag").ok(),
                            _ => None,
                        })
                        .and_then(object_to_text)
                        .as_deref()
                        == Some(target_tag);
                stack.push(is_target);
                if is_target {
                    skipping += 1;
                } else if skipping == 0 {
                    out.push(op.clone());
                }
            }
            "EMC" => {
                let was = stack.pop().unwrap_or(false);
                if was {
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
