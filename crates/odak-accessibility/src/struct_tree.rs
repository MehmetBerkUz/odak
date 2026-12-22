use std::collections::HashMap;

use lopdf::{Dictionary, Document, Object, ObjectId, Stream};
use odak_core::{object_to_text, pdf_text_object, DocumentTransaction, PdfSession};
use odak_forms::list_form_fields;
use odak_render::{extract_reflow_blocks, ReflowBlockKind};
use odak_stream_editor::parse_page_editable_model;
use odak_tr_locale::normalize_nfc;

use crate::error::AccessibilityError;
use crate::model::{AddTagRequest, AutoTagOptions, StructRole, StructTagNode, TagUpdateRequest};

fn resolve_dict<'a>(doc: &'a Document, obj: &'a Object) -> Option<&'a Dictionary> {
    let mut cur = obj;
    for _ in 0..8 {
        match cur {
            Object::Reference(id) => cur = doc.objects.get(id)?,
            Object::Dictionary(d) => return Some(d),
            Object::Stream(s) => return Some(&s.dict),
            _ => return None,
        }
    }
    None
}

fn resolve_obj<'a>(doc: &'a Document, obj: &'a Object) -> Option<&'a Object> {
    let mut cur = obj;
    for _ in 0..8 {
        match cur {
            Object::Reference(id) => cur = doc.objects.get(id)?,
            _ => return Some(cur),
        }
    }
    Some(cur)
}

fn page_id_to_number_map(doc: &Document) -> HashMap<ObjectId, u32> {
    doc.get_pages().into_iter().map(|(n, id)| (id, n)).collect()
}

fn read_bbox_attr(doc: &Document, dict: &Dictionary) -> Option<[f32; 4]> {
    let arr = dict
        .get(b"OdakBBox")
        .ok()
        .and_then(|o| resolve_obj(doc, o))
        .and_then(|o| o.as_array().ok())?;
    if arr.len() < 4 {
        return None;
    }
    let f = |o: &Object| match o {
        Object::Real(v) => *v as f32,
        Object::Integer(v) => *v as f32,
        _ => 0.0,
    };
    Some([f(&arr[0]), f(&arr[1]), f(&arr[2]), f(&arr[3])])
}

fn read_node_recursive(
    doc: &Document,
    oid: ObjectId,
    page_map: &HashMap<ObjectId, u32>,
    depth: usize,
) -> Option<StructTagNode> {
    if depth > 24 {
        return None;
    }
    let dict = doc.get_dictionary(oid).ok()?;
    let role_bytes = dict
        .get(b"S")
        .and_then(|o| o.as_name())
        .unwrap_or(b"Span");
    let role = StructRole::from_pdf_name(role_bytes);
    let page_number = dict
        .get(b"Pg")
        .and_then(|o| o.as_reference())
        .ok()
        .and_then(|pid| page_map.get(&pid).copied());

    let alt_text = dict
        .get(b"Alt")
        .ok()
        .and_then(|o| resolve_obj(doc, o))
        .and_then(object_to_text);
    let actual_text = dict
        .get(b"ActualText")
        .ok()
        .and_then(|o| resolve_obj(doc, o))
        .and_then(object_to_text);
    let lang = dict
        .get(b"Lang")
        .ok()
        .and_then(|o| resolve_obj(doc, o))
        .and_then(object_to_text);
    let text_preview = dict
        .get(b"OdakText")
        .ok()
        .and_then(|o| resolve_obj(doc, o))
        .and_then(object_to_text)
        .or_else(|| actual_text.clone())
        .or_else(|| alt_text.clone())
        .unwrap_or_default();
    let mcid = dict.get(b"MCID").and_then(|o| o.as_i64()).ok();
    let bbox = read_bbox_attr(doc, dict);

    let mut children = Vec::new();
    if let Ok(k_obj) = dict.get(b"K") {
        match resolve_obj(doc, k_obj) {
            Some(Object::Array(arr)) => {
                for item in arr {
                    if let Ok(cid) = item.as_reference() {
                        if let Some(child) = read_node_recursive(doc, cid, page_map, depth + 1) {
                            children.push(child);
                        }
                    }
                }
            }
            Some(Object::Dictionary(_)) => {
                if let Ok(cid) = k_obj.as_reference() {
                    if let Some(child) = read_node_recursive(doc, cid, page_map, depth + 1) {
                        children.push(child);
                    }
                }
            }
            _ => {}
        }
    }

    Some(StructTagNode {
        id: format!("tag-{}-{}", oid.0, oid.1),
        object_id: Some(oid),
        role,
        page_number,
        text_preview,
        alt_text,
        actual_text,
        lang,
        mcid,
        bbox,
        children,
    })
}

/// PDF belgesindeki `/Catalog -> /StructTreeRoot` yapısını özyinelemeli okur.
pub fn read_structure_tree(doc: &Document) -> Vec<StructTagNode> {
    let Ok(root_id) = doc.trailer.get(b"Root").and_then(|o| o.as_reference()) else {
        return Vec::new();
    };
    let Ok(catalog) = doc.get_dictionary(root_id) else {
        return Vec::new();
    };
    let Ok(st_obj) = catalog.get(b"StructTreeRoot") else {
        return Vec::new();
    };
    let Some(st_dict) = resolve_dict(doc, st_obj) else {
        return Vec::new();
    };

    let page_map = page_id_to_number_map(doc);
    let mut out = Vec::new();
    if let Ok(k_obj) = st_dict.get(b"K") {
        match resolve_obj(doc, k_obj) {
            Some(Object::Array(arr)) => {
                for item in arr {
                    if let Ok(cid) = item.as_reference() {
                        if let Some(node) = read_node_recursive(doc, cid, &page_map, 0) {
                            out.push(node);
                        }
                    }
                }
            }
            _ => {
                if let Ok(cid) = k_obj.as_reference() {
                    if let Some(node) = read_node_recursive(doc, cid, &page_map, 0) {
                        out.push(node);
                    }
                }
            }
        }
    }
    out
}

pub(crate) fn build_pdf_ua_xmp_bytes(title: &str, lang: &str, mark_pdf_ua: bool) -> Vec<u8> {
    let safe_title = odak_convert_ocr::xml_util::xml_escape_text(title);
    let safe_lang = odak_convert_ocr::xml_util::xml_escape_attr(lang);
    let ua_block = if mark_pdf_ua {
        r#"    <rdf:Description rdf:about="" xmlns:pdfuaid="http://www.aiim.org/pdfua/ns/id/">
      <pdfuaid:part>1</pdfuaid:part>
    </rdf:Description>
"#
    } else {
        ""
    };
    let xmp = format!(
        r#"<?xpacket begin="" id="W5M0MpCehiHzreSzNTczkc9d"?>
<x:xmpmeta xmlns:x="adobe:ns:meta/">
  <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
    <rdf:Description rdf:about="" xmlns:dc="http://purl.org/dc/elements/1.1/">
      <dc:title>
        <rdf:Alt>
          <rdf:li xml:lang="x-default">{safe_title}</rdf:li>
          <rdf:li xml:lang="{safe_lang}">{safe_title}</rdf:li>
        </rdf:Alt>
      </dc:title>
      <dc:language>
        <rdf:Bag>
          <rdf:li>{safe_lang}</rdf:li>
        </rdf:Bag>
      </dc:language>
    </rdf:Description>
{ua_block}  </rdf:RDF>
</x:xmpmeta>
<?xpacket end="w"?>"#
    );
    xmp.into_bytes()
}

pub(crate) fn write_xmp_metadata_in_tx(
    tx: &mut DocumentTransaction<'_>,
    root_id: ObjectId,
    title: &str,
    lang: &str,
    mark_pdf_ua: bool,
) -> Result<(), AccessibilityError> {
    let raw = build_pdf_ua_xmp_bytes(title, lang, mark_pdf_ua);
    let mut dict = Dictionary::new();
    dict.set("Type", Object::Name(b"Metadata".to_vec()));
    dict.set("Subtype", Object::Name(b"XML".to_vec()));

    // Sıkıştırılmamış XMP akışı PDF/A ve PDF/UA uyumludur
    let meta_bytes = if raw.is_empty() { b" ".to_vec() } else { raw };
    let meta_id = tx.add_object(Stream::new(dict, meta_bytes));

    let mut catalog = tx.doc().get_dictionary(root_id)?.clone();
    catalog.set("Metadata", Object::Reference(meta_id));
    tx.set_object(root_id, Object::Dictionary(catalog));
    Ok(())
}

pub(crate) fn apply_accessibility_meta_in_tx(
    tx: &mut DocumentTransaction<'_>,
    lang: &str,
    title: Option<&str>,
    display_doc_title: bool,
    mark_pdf_ua_xmp: bool,
) -> Result<(), AccessibilityError> {
    let root_id = tx.doc().trailer.get(b"Root").and_then(|o| o.as_reference())?;
    let mut catalog = tx.doc().get_dictionary(root_id)?.clone();

    let clean_lang = {
        let l = lang.trim();
        if l.is_empty() {
            "tr-TR"
        } else {
            l
        }
    };
    catalog.set("Lang", pdf_text_object(clean_lang));

    let mut mark_info = catalog
        .get(b"MarkInfo")
        .ok()
        .and_then(|o| resolve_dict(tx.doc(), o))
        .cloned()
        .unwrap_or_default();
    mark_info.set("Marked", Object::Boolean(true));
    catalog.set("MarkInfo", Object::Dictionary(mark_info));

    if display_doc_title {
        let mut vp = catalog
            .get(b"ViewerPreferences")
            .ok()
            .and_then(|o| resolve_dict(tx.doc(), o))
            .cloned()
            .unwrap_or_default();
        vp.set("DisplayDocTitle", Object::Boolean(true));
        catalog.set("ViewerPreferences", Object::Dictionary(vp));
    }
    tx.set_object(root_id, Object::Dictionary(catalog));

    // /Info /Title güncelle
    let effective_title = if let Some(t) = title.map(str::trim).filter(|s| !s.is_empty()) {
        normalize_nfc(t)
    } else {
        let existing = tx
            .doc()
            .trailer
            .get(b"Info")
            .and_then(|o| o.as_reference())
            .ok()
            .and_then(|id| tx.doc().get_dictionary(id).ok())
            .and_then(|d| d.get(b"Title").ok())
            .and_then(object_to_text)
            .unwrap_or_default();
        if existing.trim().is_empty() {
            "OdakPDF Belgesi".to_string()
        } else {
            existing
        }
    };

    if let Ok(info_id) = tx.doc().trailer.get(b"Info").and_then(|o| o.as_reference()) {
        if let Ok(mut info) = tx.doc().get_dictionary(info_id).cloned() {
            info.set("Title", pdf_text_object(&effective_title));
            tx.set_object(info_id, Object::Dictionary(info));
        }
    } else {
        let mut info = Dictionary::new();
        info.set("Title", pdf_text_object(&effective_title));
        let info_id = tx.add_object(info);
        let _ = info_id;
    }

    if mark_pdf_ua_xmp {
        write_xmp_metadata_in_tx(tx, root_id, &effective_title, clean_lang, true)?;
    }

    Ok(())
}

/// Belgenin dil, başlık, `DisplayDocTitle` ve `pdfuaid:part=1` XMP üstverilerini günceller.
pub fn set_document_accessibility_meta(
    session: &mut PdfSession,
    lang: &str,
    title: Option<&str>,
    display_doc_title: bool,
    mark_pdf_ua_xmp: bool,
) -> Result<(), AccessibilityError> {
    let clean_lang = lang.trim().to_string();
    let clean_title = title.map(|s| s.to_string());
    session.apply_mutation_with("PDF/UA Üstverilerini Güncelle", |tx| {
        apply_accessibility_meta_in_tx(
            tx,
            &clean_lang,
            clean_title.as_deref(),
            display_doc_title,
            mark_pdf_ua_xmp,
        )
    })
}

fn ensure_struct_tree_root_and_doc_in_tx(
    tx: &mut DocumentTransaction<'_>,
) -> Result<(ObjectId, ObjectId), AccessibilityError> {
    let root_id = tx.doc().trailer.get(b"Root").and_then(|o| o.as_reference())?;
    let catalog = tx.doc().get_dictionary(root_id)?.clone();

    if let Ok(st_id) = catalog.get(b"StructTreeRoot").and_then(|o| o.as_reference()) {
        if let Ok(st_dict) = tx.doc().get_dictionary(st_id).cloned() {
            let doc_elem_id = st_dict
                .get(b"K")
                .ok()
                .and_then(|k| match k {
                    Object::Reference(id) => Some(*id),
                    Object::Array(a) => a.first().and_then(|x| x.as_reference().ok()),
                    _ => None,
                });
            if let Some(de_id) = doc_elem_id {
                return Ok((st_id, de_id));
            }
            let mut doc_elem = Dictionary::new();
            doc_elem.set("Type", Object::Name(b"StructElem".to_vec()));
            doc_elem.set("S", Object::Name(b"Document".to_vec()));
            doc_elem.set("P", Object::Reference(st_id));
            doc_elem.set("K", Object::Array(Vec::new()));
            let de_id = tx.add_object(doc_elem);
            let mut st_mut = st_dict;
            st_mut.set("K", Object::Array(vec![Object::Reference(de_id)]));
            tx.set_object(st_id, Object::Dictionary(st_mut));
            return Ok((st_id, de_id));
        }
    }

    let mut role_map = Dictionary::new();
    role_map.set("Heading1", Object::Name(b"H1".to_vec()));
    role_map.set("Heading2", Object::Name(b"H2".to_vec()));
    role_map.set("Paragraph", Object::Name(b"P".to_vec()));

    let mut st_dict = Dictionary::new();
    st_dict.set("Type", Object::Name(b"StructTreeRoot".to_vec()));
    st_dict.set("RoleMap", Object::Dictionary(role_map));
    st_dict.set("K", Object::Array(Vec::new()));
    let st_id = tx.add_object(st_dict);

    let mut doc_elem = Dictionary::new();
    doc_elem.set("Type", Object::Name(b"StructElem".to_vec()));
    doc_elem.set("S", Object::Name(b"Document".to_vec()));
    doc_elem.set("P", Object::Reference(st_id));
    doc_elem.set("K", Object::Array(Vec::new()));
    let de_id = tx.add_object(doc_elem);

    if let Ok(mut st_mut) = tx.doc().get_dictionary(st_id).cloned() {
        st_mut.set("K", Object::Array(vec![Object::Reference(de_id)]));
        tx.set_object(st_id, Object::Dictionary(st_mut));
    }

    let mut cat_mut = catalog;
    cat_mut.set("StructTreeRoot", Object::Reference(st_id));
    tx.set_object(root_id, Object::Dictionary(cat_mut));
    Ok((st_id, de_id))
}

fn truncate_preview(raw: &str, max_chars: usize) -> String {
    let clean = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out = String::new();
    for (idx, ch) in clean.chars().enumerate() {
        if idx >= max_chars {
            out.push('…');
            break;
        }
        out.push(ch);
    }
    out
}

pub(crate) fn auto_tag_in_tx(
    tx: &mut DocumentTransaction<'_>,
    options: &AutoTagOptions,
) -> Result<Vec<StructTagNode>, AccessibilityError> {
    let clean_lang = {
        let l = options.document_lang.trim();
        if l.is_empty() {
            "tr-TR"
        } else {
            l
        }
    };
    apply_accessibility_meta_in_tx(
        tx,
        clean_lang,
        options.document_title.as_deref(),
        options.set_display_doc_title,
        options.mark_pdf_ua_xmp,
    )?;

    let (st_id, doc_elem_id) = ensure_struct_tree_root_and_doc_in_tx(tx)?;

    let mut doc_kids: Vec<Object> = if options.overwrite_existing {
        Vec::new()
    } else {
        tx.doc()
            .get_dictionary(doc_elem_id)
            .ok()
            .and_then(|d| d.get(b"K").ok())
            .and_then(|o| o.as_array().ok().cloned())
            .unwrap_or_default()
    };

    let pages = tx.doc().get_pages();
    let forms = list_form_fields(tx.doc());

    for (&page_number, &page_id) in &pages {
        let blocks = extract_reflow_blocks(tx.doc(), Some((page_number, page_number)));
        let mut mcid_counter = 0i64;

        for blk in blocks {
            if blk.kind == ReflowBlockKind::ImagePlaceholder {
                continue;
            }
            let role = match blk.kind {
                ReflowBlockKind::Heading1 => StructRole::H1,
                ReflowBlockKind::Heading2 => StructRole::H2,
                ReflowBlockKind::ListItem => StructRole::LI,
                ReflowBlockKind::Paragraph => StructRole::P,
                ReflowBlockKind::ImagePlaceholder => StructRole::Figure,
            };
            let mut elem = Dictionary::new();
            elem.set("Type", Object::Name(b"StructElem".to_vec()));
            elem.set("S", Object::Name(role.as_pdf_name().to_vec()));
            elem.set("P", Object::Reference(doc_elem_id));
            elem.set("Pg", Object::Reference(page_id));
            elem.set("Lang", pdf_text_object(clean_lang));
            elem.set("OdakText", pdf_text_object(&truncate_preview(&blk.text, 220)));
            elem.set("MCID", Object::Integer(mcid_counter));
            mcid_counter += 1;
            let eid = tx.add_object(elem);
            doc_kids.push(Object::Reference(eid));
        }

        if let Ok(model) = parse_page_editable_model(tx.doc(), page_number) {
            for (idx, img) in model.images.iter().enumerate() {
                let mut elem = Dictionary::new();
                elem.set("Type", Object::Name(b"StructElem".to_vec()));
                elem.set("S", Object::Name(b"Figure".to_vec()));
                elem.set("P", Object::Reference(doc_elem_id));
                elem.set("Pg", Object::Reference(page_id));
                elem.set(
                    "OdakBBox",
                    Object::Array(img.bbox.iter().map(|&v| Object::Real(v as f64)).collect()),
                );
                elem.set(
                    "OdakText",
                    pdf_text_object(&format!("Görsel {} (Sayfa {page_number})", idx + 1)),
                );
                let eid = tx.add_object(elem);
                doc_kids.push(Object::Reference(eid));
            }

            for (idx, link) in model.hyperlinks.iter().enumerate() {
                let mut elem = Dictionary::new();
                elem.set("Type", Object::Name(b"StructElem".to_vec()));
                elem.set("S", Object::Name(b"Link".to_vec()));
                elem.set("P", Object::Reference(doc_elem_id));
                elem.set("Pg", Object::Reference(page_id));
                elem.set(
                    "OdakBBox",
                    Object::Array(link.rect.iter().map(|&v| Object::Real(v as f64)).collect()),
                );
                elem.set(
                    "OdakText",
                    pdf_text_object(&format!("Köprü {} (Sayfa {page_number})", idx + 1)),
                );
                let eid = tx.add_object(elem);
                doc_kids.push(Object::Reference(eid));
            }
        }

        for field in forms.iter().filter(|f| f.page_number == page_number) {
            let mut elem = Dictionary::new();
            elem.set("Type", Object::Name(b"StructElem".to_vec()));
            elem.set("S", Object::Name(b"Form".to_vec()));
            elem.set("P", Object::Reference(doc_elem_id));
            elem.set("Pg", Object::Reference(page_id));
            elem.set(
                "OdakBBox",
                Object::Array(field.rect.iter().map(|&v| Object::Real(v as f64)).collect()),
            );
            let label = if !field.tooltip.trim().is_empty() {
                field.tooltip.clone()
            } else {
                field.name.clone()
            };
            elem.set("OdakText", pdf_text_object(&label));
            let eid = tx.add_object(elem);
            doc_kids.push(Object::Reference(eid));
        }
    }

    let mut doc_elem = tx.doc().get_dictionary(doc_elem_id)?.clone();
    doc_elem.set("Lang", pdf_text_object(clean_lang));
    doc_elem.set("K", Object::Array(doc_kids));
    tx.set_object(doc_elem_id, Object::Dictionary(doc_elem));

    // /StructTreeRoot /K her zaman /Document düğümünü göstersin
    let mut st_dict = tx.doc().get_dictionary(st_id)?.clone();
    st_dict.set("K", Object::Array(vec![Object::Reference(doc_elem_id)]));
    tx.set_object(st_id, Object::Dictionary(st_dict));

    Ok(read_structure_tree(tx.doc()))
}

/// Belge içeriğini analiz ederek otomatik PDF/UA `/StructTreeRoot` etiket ağacı oluşturur.
pub fn auto_tag_document(
    session: &mut PdfSession,
    options: &AutoTagOptions,
) -> Result<Vec<StructTagNode>, AccessibilityError> {
    session.apply_mutation_with("PDF/UA Otomatik Yapı Etiketleme", |tx| {
        auto_tag_in_tx(tx, options)
    })
}

/// Tek bir `/StructElem` düğümünün rolünü, `/Alt`, `/ActualText` veya `/Lang` özniteliğini günceller.
pub fn update_structure_tag(
    session: &mut PdfSession,
    req: &TagUpdateRequest,
) -> Result<Vec<StructTagNode>, AccessibilityError> {
    session.apply_mutation_with("PDF/UA Etiketini Güncelle", |tx| {
        let mut dict = tx.doc().get_dictionary(req.object_id)?.clone();
        if let Some(role) = req.role {
            dict.set("S", Object::Name(role.as_pdf_name().to_vec()));
        }
        if let Some(alt_opt) = &req.alt_text {
            match alt_opt.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                Some(txt) => dict.set("Alt", pdf_text_object(&normalize_nfc(txt))),
                None => {
                    dict.remove(b"Alt");
                }
            }
        }
        if let Some(act_opt) = &req.actual_text {
            match act_opt.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                Some(txt) => dict.set("ActualText", pdf_text_object(&normalize_nfc(txt))),
                None => {
                    dict.remove(b"ActualText");
                }
            }
        }
        if let Some(lang_opt) = &req.lang {
            match lang_opt.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                Some(l) => dict.set("Lang", pdf_text_object(l)),
                None => {
                    dict.remove(b"Lang");
                }
            }
        }
        tx.set_object(req.object_id, Object::Dictionary(dict));
        Ok(read_structure_tree(tx.doc()))
    })
}

/// Belirtilen ebeveyn düğüm altına (yoksa `/Document` altına) yeni bir yapı etiketi ekler.
pub fn add_structure_tag(
    session: &mut PdfSession,
    req: &AddTagRequest,
) -> Result<Vec<StructTagNode>, AccessibilityError> {
    let page_id = *session
        .doc
        .get_pages()
        .get(&req.page_number)
        .ok_or_else(|| {
            AccessibilityError::InvalidInput(format!("Sayfa bulunamadı: {}", req.page_number))
        })?;

    session.apply_mutation_with("PDF/UA Etiketi Ekle", |tx| {
        let (_st_id, doc_elem_id) = ensure_struct_tree_root_and_doc_in_tx(tx)?;
        let parent_id = req.parent_object_id.unwrap_or(doc_elem_id);

        let mut elem = Dictionary::new();
        elem.set("Type", Object::Name(b"StructElem".to_vec()));
        elem.set("S", Object::Name(req.role.as_pdf_name().to_vec()));
        elem.set("P", Object::Reference(parent_id));
        elem.set("Pg", Object::Reference(page_id));
        if !req.text_preview.trim().is_empty() {
            elem.set("OdakText", pdf_text_object(&normalize_nfc(req.text_preview.trim())));
        }
        if let Some(alt) = req.alt_text.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            elem.set("Alt", pdf_text_object(&normalize_nfc(alt)));
        }
        if let Some(lang) = req.lang.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            elem.set("Lang", pdf_text_object(lang));
        }
        if let Some(bbox) = req.bbox {
            elem.set(
                "OdakBBox",
                Object::Array(bbox.iter().map(|&v| Object::Real(v as f64)).collect()),
            );
        }
        let eid = tx.add_object(elem);

        let mut pdict = tx.doc().get_dictionary(parent_id)?.clone();
        let mut kids = pdict
            .get(b"K")
            .and_then(|o| o.as_array().cloned())
            .unwrap_or_default();
        kids.push(Object::Reference(eid));
        pdict.set("K", Object::Array(kids));
        tx.set_object(parent_id, Object::Dictionary(pdict));

        Ok(read_structure_tree(tx.doc()))
    })
}

/// Yapı etiketini ebeveyninin `/K` dizisinden ve nesne tablosundan kaldırır.
pub fn delete_structure_tag(
    session: &mut PdfSession,
    object_id: (u32, u16),
) -> Result<Vec<StructTagNode>, AccessibilityError> {
    session.apply_mutation_with("PDF/UA Etiketini Sil", |tx| {
        let parent_id = tx
            .doc()
            .get_dictionary(object_id)
            .ok()
            .and_then(|d| d.get(b"P").and_then(|o| o.as_reference()).ok());
        if let Some(pid) = parent_id {
            if let Ok(mut pd) = tx.doc().get_dictionary(pid).cloned() {
                if let Ok(mut kids) = pd.get(b"K").and_then(|o| o.as_array().cloned()) {
                    kids.retain(|o| o.as_reference().ok() != Some(object_id));
                    pd.set("K", Object::Array(kids));
                    tx.set_object(pid, Object::Dictionary(pd));
                }
            }
        }
        tx.remove_object(object_id);
        Ok(read_structure_tree(tx.doc()))
    })
}

/// Yapı etiketini kardeş düğümler arasında yukarı (`delta < 0`) veya aşağı (`delta > 0`) taşır.
pub fn reorder_structure_tag(
    session: &mut PdfSession,
    object_id: (u32, u16),
    delta: i32,
) -> Result<Vec<StructTagNode>, AccessibilityError> {
    if delta == 0 {
        return Ok(read_structure_tree(&session.doc));
    }
    session.apply_mutation_with("Okuma Sırasını Değiştir", |tx| {
        let parent_id = tx
            .doc()
            .get_dictionary(object_id)?
            .get(b"P")
            .and_then(|o| o.as_reference())?;
        let mut pdict = tx.doc().get_dictionary(parent_id)?.clone();
        let mut kids = pdict
            .get(b"K")
            .and_then(|o| o.as_array().cloned())
            .unwrap_or_default();
        if let Some(pos) = kids.iter().position(|o| o.as_reference().ok() == Some(object_id)) {
            let target = (pos as isize + delta as isize)
                .clamp(0, kids.len().saturating_sub(1) as isize) as usize;
            if target != pos {
                let item = kids.remove(pos);
                kids.insert(target, item);
                pdict.set("K", Object::Array(kids));
                tx.set_object(parent_id, Object::Dictionary(pdict));
            }
        }
        Ok(read_structure_tree(tx.doc()))
    })
}
