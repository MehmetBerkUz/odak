use std::collections::HashSet;
use std::io::Write;
use std::path::Path;

use chrono::Local;
use flate2::write::ZlibEncoder;
use flate2::Compression;
use lopdf::{Dictionary, Document, Object, ObjectId, Stream};
use odak_core::{
    encode_pdf_date, object_to_text, pdf_text_object, DocumentTransaction, PdfSession,
};
use odak_tr_locale::normalize_nfc;
use serde::{Deserialize, Serialize};

use crate::appearance::build_attachment_icon_appearance;
use crate::crud::{
    append_page_annot, deref_dict, deref_obj, new_nm_uuid, page_annot_ids, read_single_record,
    rect_array, remove_page_annot_refs, rgb_array, set_ap_normal,
};
use crate::error::AnnotError;
use crate::model::AnnotationRecord;

/// Gömülü dosya eki kapsamı.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AttachmentScope {
    DocumentLevel,
    PageAnnotation,
}

/// PDF içinde gömülü bulunan bir dosyanın özet bilgisi.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EmbeddedAttachmentInfo {
    pub filespec_id: (u32, u16),
    pub annot_id: Option<(u32, u16)>,
    pub page_number: Option<u32>,
    pub scope: AttachmentScope,
    pub filename: String,
    pub description: String,
    pub byte_size: usize,
    pub created_date: String,
    pub mime_type: String,
}

/// Belge düzeyindeki (`/Catalog /Names /EmbeddedFiles`) ve sayfa düzeyindeki (`/FileAttachment`)
/// tüm gömülü dosya eklerini listeler.
pub fn list_attachments(doc: &Document) -> Vec<EmbeddedAttachmentInfo> {
    let mut out = Vec::new();
    let mut seen_fs: HashSet<ObjectId> = HashSet::new();

    if let Some(ef_root_id) = catalog_embedded_files_id(doc) {
        let mut entries = Vec::new();
        collect_name_tree_filespecs(doc, ef_root_id, &mut entries, 0);
        for (tree_name, fs_id) in entries {
            if seen_fs.insert(fs_id) {
                if let Some(info) = build_attachment_info(
                    doc,
                    fs_id,
                    None,
                    None,
                    AttachmentScope::DocumentLevel,
                    Some(&tree_name),
                ) {
                    out.push(info);
                }
            }
        }
    }

    for (page_num, page_id) in doc.get_pages() {
        for aid in page_annot_ids(doc, page_id) {
            let Ok(dict) = doc.get_dictionary(aid) else {
                continue;
            };
            if dict.get(b"Subtype").ok().and_then(|o| o.as_name().ok()) != Some(b"FileAttachment") {
                continue;
            }
            if let Ok(Object::Reference(fs_id)) = dict.get(b"FS") {
                if let Some(info) = build_attachment_info(
                    doc,
                    *fs_id,
                    Some(aid),
                    Some(page_num),
                    AttachmentScope::PageAnnotation,
                    None,
                ) {
                    seen_fs.insert(*fs_id);
                    out.push(info);
                }
            }
        }
    }

    out
}

/// Belge düzeyinde (`/Catalog /Names /EmbeddedFiles`) yerel bir dosyayı gömer.
pub fn add_document_attachment(
    session: &mut PdfSession,
    filename: &str,
    description: &str,
    bytes: &[u8],
) -> Result<EmbeddedAttachmentInfo, AnnotError> {
    let clean_name = clean_filename(filename);
    let desc_nfc = normalize_nfc(description);
    let mime = guess_mime_type(&clean_name).to_string();

    let fs_id = session.apply_mutation_with::<_, _, AnnotError>("Belgeye dosya eki ekle", |tx| {
        let fs_id = create_filespec_in_tx(tx, &clean_name, &desc_nfc, &mime, bytes)?;
        insert_into_embedded_files_tree(tx, &clean_name, fs_id)?;
        Ok(fs_id)
    })?;

    build_attachment_info(
        &session.doc,
        fs_id,
        None,
        None,
        AttachmentScope::DocumentLevel,
        Some(&clean_name),
    )
    .ok_or_else(|| AnnotError::AttachmentNotFound("Eklenen dosya eki okunamadı.".into()))
}

/// Belirli bir sayfaya `/FileAttachment` açıklaması olarak yerel dosya ekler.
#[allow(clippy::too_many_arguments)]
pub fn add_page_attachment(
    session: &mut PdfSession,
    page_number: u32,
    point: [f32; 2],
    filename: &str,
    description: &str,
    bytes: &[u8],
    color_rgb: [f32; 3],
    author: &str,
) -> Result<AnnotationRecord, AnnotError> {
    let page_id = session.page_object_id(page_number)?;
    let clean_name = clean_filename(filename);
    let desc_nfc = normalize_nfc(description);
    let author_nfc = normalize_nfc(author);
    let mime = guess_mime_type(&clean_name).to_string();
    let now_pdf = encode_pdf_date(Local::now());
    let nm = new_nm_uuid();
    let rect = [
        point[0] - 11.0,
        point[1] - 11.0,
        point[0] + 11.0,
        point[1] + 11.0,
    ];

    let created_id =
        session.apply_mutation_with::<_, _, AnnotError>("Sayfaya dosya eki ekle", |tx| {
            let fs_id = create_filespec_in_tx(tx, &clean_name, &desc_nfc, &mime, bytes)?;
            let ap_id = build_attachment_icon_appearance(tx, color_rgb, 1.0)?;

            let contents = if desc_nfc.is_empty() {
                clean_name.clone()
            } else {
                format!("{clean_name} — {desc_nfc}")
            };

            let mut annot = Dictionary::new();
            annot.set("Type", Object::Name(b"Annot".to_vec()));
            annot.set("Subtype", Object::Name(b"FileAttachment".to_vec()));
            annot.set("Name", Object::Name(b"Paperclip".to_vec()));
            annot.set("FS", Object::Reference(fs_id));
            annot.set("Rect", rect_array(rect));
            annot.set("NM", pdf_text_object(&nm));
            annot.set("P", Object::Reference(page_id));
            annot.set("F", Object::Integer(4));
            annot.set("C", rgb_array(color_rgb));
            annot.set("CA", Object::Real(1.0));
            annot.set("T", pdf_text_object(&author_nfc));
            annot.set("Subj", pdf_text_object("Dosya Eki"));
            annot.set("Contents", pdf_text_object(&contents));
            annot.set("CreationDate", pdf_text_object(&now_pdf));
            annot.set("M", pdf_text_object(&now_pdf));
            set_ap_normal(&mut annot, ap_id);

            let aid = tx.add_object(annot);
            append_page_annot(tx, page_id, aid)?;
            Ok(aid)
        })?;

    read_single_record(&session.doc, page_number, created_id)
}

/// Gömülü dosya ekinin dosya adını ve açılmış ikili baytlarını çıkarır.
/// Hem `Filespec` kimliğini hem de sayfa `/FileAttachment` `annot_id` kimliğini kabul eder.
pub fn extract_attachment_bytes(
    doc: &Document,
    id: (u32, u16),
) -> Result<(String, Vec<u8>), AnnotError> {
    let dict = doc
        .get_dictionary(id)
        .map_err(|_| AnnotError::AttachmentNotFound(format!("{id:?}")))?;

    let fs_dict = if dict.get(b"Subtype").ok().and_then(|o| o.as_name().ok())
        == Some(b"FileAttachment")
    {
        dict.get(b"FS")
            .ok()
            .and_then(|o| deref_dict(doc, o))
            .ok_or_else(|| AnnotError::AttachmentNotFound(format!("{id:?}")))?
    } else {
        dict
    };

    let filename = fs_dict
        .get(b"UF")
        .or_else(|_| fs_dict.get(b"F"))
        .ok()
        .and_then(|o| object_to_text(deref_obj(doc, o)))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "ekli_dosya".to_string());

    let ef_dict = fs_dict
        .get(b"EF")
        .ok()
        .and_then(|o| deref_dict(doc, o))
        .ok_or_else(|| AnnotError::AttachmentNotFound(filename.clone()))?;

    let stream_obj = ef_dict
        .get(b"UF")
        .or_else(|_| ef_dict.get(b"F"))
        .map_err(|_| AnnotError::AttachmentNotFound(filename.clone()))?;

    let Object::Stream(stream) = deref_obj(doc, stream_obj) else {
        return Err(AnnotError::AttachmentNotFound(filename));
    };

    let raw = stream
        .decompressed_content()
        .unwrap_or_else(|_| stream.content.clone());
    Ok((filename, raw))
}

/// Belge veya sayfa düzeyindeki gömülü dosya ekini siler.
pub fn delete_attachment(
    session: &mut PdfSession,
    filespec_id: (u32, u16),
    page_number: Option<u32>,
    annot_id: Option<(u32, u16)>,
) -> Result<(), AnnotError> {
    if let (Some(p), Some(aid)) = (page_number, annot_id) {
        let page_id = session.page_object_id(p)?;
        let ef_ids = collect_filespec_streams(&session.doc, filespec_id);
        return session.apply_mutation_with::<_, _, AnnotError>("Sayfa dosya ekini sil", |tx| {
            let mut rem = HashSet::new();
            rem.insert(aid);
            remove_page_annot_refs(tx, page_id, &rem)?;
            tx.remove_object(filespec_id);
            for sid in ef_ids {
                tx.remove_object(sid);
            }
            Ok(())
        });
    }

    let ef_root = catalog_embedded_files_id(&session.doc)
        .ok_or_else(|| AnnotError::AttachmentNotFound(format!("{filespec_id:?}")))?;
    let ef_ids = collect_filespec_streams(&session.doc, filespec_id);

    session.apply_mutation_with::<_, _, AnnotError>("Belge dosya ekini sil", |tx| {
        let removed = remove_from_name_tree(tx, ef_root, filespec_id, 0);
        if !removed {
            return Err(AnnotError::AttachmentNotFound(format!("{filespec_id:?}")));
        }
        tx.remove_object(filespec_id);
        for sid in ef_ids {
            tx.remove_object(sid);
        }
        Ok(())
    })
}

fn create_filespec_in_tx(
    tx: &mut DocumentTransaction<'_>,
    filename: &str,
    description: &str,
    mime_type: &str,
    bytes: &[u8],
) -> Result<ObjectId, AnnotError> {
    let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
    enc.write_all(bytes)?;
    let compressed = enc.finish()?;

    let now_pdf = encode_pdf_date(Local::now());
    let mut params = Dictionary::new();
    params.set("Size", Object::Integer(bytes.len() as i64));
    params.set("CreationDate", pdf_text_object(&now_pdf));
    params.set("ModDate", pdf_text_object(&now_pdf));

    let mut ef_dict = Dictionary::new();
    ef_dict.set("Type", Object::Name(b"EmbeddedFile".to_vec()));
    ef_dict.set("Subtype", Object::Name(mime_type.as_bytes().to_vec()));
    ef_dict.set("Filter", Object::Name(b"FlateDecode".to_vec()));
    ef_dict.set("Params", Object::Dictionary(params));
    let ef_id = tx.add_object(Stream::new(ef_dict, compressed));

    let mut ef_map = Dictionary::new();
    ef_map.set("F", Object::Reference(ef_id));
    ef_map.set("UF", Object::Reference(ef_id));

    let mut fs = Dictionary::new();
    fs.set("Type", Object::Name(b"Filespec".to_vec()));
    fs.set("F", pdf_text_object(filename));
    fs.set("UF", pdf_text_object(filename));
    if !description.is_empty() {
        fs.set("Desc", pdf_text_object(description));
    }
    fs.set("EF", Object::Dictionary(ef_map));
    Ok(tx.add_object(fs))
}

fn insert_into_embedded_files_tree(
    tx: &mut DocumentTransaction<'_>,
    name: &str,
    fs_id: ObjectId,
) -> Result<(), AnnotError> {
    let catalog_id = tx
        .doc()
        .trailer
        .get(b"Root")
        .ok()
        .and_then(|o| o.as_reference().ok())
        .ok_or_else(|| AnnotError::Message("Belge /Catalog bulunamadı.".into()))?;

    let names_id = {
        let cat = tx
            .doc()
            .get_dictionary(catalog_id)
            .map_err(odak_core::CoreError::from)?;
        if let Ok(Object::Reference(nid)) = cat.get(b"Names") {
            *nid
        } else {
            let nid = tx.add_object(Dictionary::new());
            if let Ok(Object::Dictionary(cat_mut)) = tx.get_object_mut(catalog_id) {
                cat_mut.set("Names", Object::Reference(nid));
            }
            nid
        }
    };

    let ef_tree_id = {
        let nd = tx
            .doc()
            .get_dictionary(names_id)
            .map_err(odak_core::CoreError::from)?;
        if let Ok(Object::Reference(eid)) = nd.get(b"EmbeddedFiles") {
            *eid
        } else {
            let mut tree = Dictionary::new();
            tree.set("Names", Object::Array(Vec::new()));
            let eid = tx.add_object(tree);
            if let Ok(Object::Dictionary(nd_mut)) = tx.get_object_mut(names_id) {
                nd_mut.set("EmbeddedFiles", Object::Reference(eid));
            }
            eid
        }
    };

    let tree_dict = tx
        .get_object_mut(ef_tree_id)?
        .as_dict_mut()
        .map_err(odak_core::CoreError::from)?;

    if let Ok(Object::Array(arr)) = tree_dict.get_mut(b"Names") {
        arr.push(pdf_text_object(name));
        arr.push(Object::Reference(fs_id));
    } else if !tree_dict.has(b"Kids") {
        tree_dict.set(
            "Names",
            Object::Array(vec![pdf_text_object(name), Object::Reference(fs_id)]),
        );
    } else {
        // /Kids ağacının ilk yaprağına ekle veya kök /Names ekle
        let first_kid = tree_dict
            .get(b"Kids")
            .ok()
            .and_then(|o| match o {
                Object::Array(k) => k.first().and_then(|r| r.as_reference().ok()),
                _ => None,
            });
        if let Some(kid_id) = first_kid {
            insert_into_leaf_node(tx, kid_id, name, fs_id, 0)?;
        }
    }
    Ok(())
}

fn insert_into_leaf_node(
    tx: &mut DocumentTransaction<'_>,
    node_id: ObjectId,
    name: &str,
    fs_id: ObjectId,
    depth: usize,
) -> Result<(), AnnotError> {
    if depth > 16 {
        return Ok(());
    }
    let child_kid = {
        let node = tx
            .get_object_mut(node_id)?
            .as_dict_mut()
            .map_err(odak_core::CoreError::from)?;
        if let Ok(Object::Array(arr)) = node.get_mut(b"Names") {
            arr.push(pdf_text_object(name));
            arr.push(Object::Reference(fs_id));
            return Ok(());
        }
        node.get(b"Kids")
            .ok()
            .and_then(|o| match o {
                Object::Array(k) => k.first().and_then(|r| r.as_reference().ok()),
                _ => None,
            })
    };
    if let Some(kid) = child_kid {
        return insert_into_leaf_node(tx, kid, name, fs_id, depth + 1);
    }
    if let Ok(Object::Dictionary(d)) = tx.get_object_mut(node_id) {
        d.set(
            "Names",
            Object::Array(vec![pdf_text_object(name), Object::Reference(fs_id)]),
        );
    }
    Ok(())
}

fn remove_from_name_tree(
    tx: &mut DocumentTransaction<'_>,
    node_id: ObjectId,
    target_fs_id: ObjectId,
    depth: usize,
) -> bool {
    if depth > 16 {
        return false;
    }
    let mut removed = false;
    let kids: Vec<ObjectId> = {
        let Ok(Object::Dictionary(d)) = tx.get_object_mut(node_id) else {
            return false;
        };
        if let Ok(Object::Array(arr)) = d.get_mut(b"Names") {
            let mut kept = Vec::with_capacity(arr.len());
            let mut i = 0usize;
            while i + 1 < arr.len() {
                let matches = arr[i + 1].as_reference().ok() == Some(target_fs_id);
                if matches {
                    removed = true;
                } else {
                    kept.push(arr[i].clone());
                    kept.push(arr[i + 1].clone());
                }
                i += 2;
            }
            *arr = kept;
        }
        d.get(b"Kids")
            .ok()
            .and_then(|o| match o {
                Object::Array(a) => Some(a.iter().filter_map(|r| r.as_reference().ok()).collect()),
                _ => None,
            })
            .unwrap_or_default()
    };

    for kid in kids {
        if remove_from_name_tree(tx, kid, target_fs_id, depth + 1) {
            removed = true;
        }
    }
    removed
}

fn collect_filespec_streams(doc: &Document, fs_id: ObjectId) -> Vec<ObjectId> {
    let mut ids = Vec::new();
    let Ok(fs) = doc.get_dictionary(fs_id) else {
        return ids;
    };
    if let Ok(Some(ef_dict)) = fs.get(b"EF").map(|o| deref_dict(doc, o)) {
        for (_, v) in ef_dict.iter() {
            if let Ok(id) = v.as_reference() {
                if !ids.contains(&id) {
                    ids.push(id);
                }
            }
        }
    }
    ids
}

fn catalog_embedded_files_id(doc: &Document) -> Option<ObjectId> {
    let cat_id = doc.trailer.get(b"Root").ok()?.as_reference().ok()?;
    let cat = doc.get_dictionary(cat_id).ok()?;
    let names_dict = deref_dict(doc, cat.get(b"Names").ok()?)?;
    names_dict.get(b"EmbeddedFiles").ok()?.as_reference().ok()
}

fn collect_name_tree_filespecs(
    doc: &Document,
    node_id: ObjectId,
    out: &mut Vec<(String, ObjectId)>,
    depth: usize,
) {
    if depth > 16 {
        return;
    }
    let Ok(node) = doc.get_dictionary(node_id) else {
        return;
    };
    if let Ok(Object::Array(names_arr)) = node.get(b"Names").map(|o| deref_obj(doc, o)) {
        for pair in names_arr.as_chunks::<2>().0 {
            let name = object_to_text(deref_obj(doc, &pair[0])).unwrap_or_default();
            if let Ok(fs_id) = pair[1].as_reference() {
                out.push((name, fs_id));
            }
        }
    }
    if let Ok(Object::Array(kids_arr)) = node.get(b"Kids").map(|o| deref_obj(doc, o)) {
        for kid in kids_arr {
            if let Ok(kid_id) = kid.as_reference() {
                collect_name_tree_filespecs(doc, kid_id, out, depth + 1);
            }
        }
    }
}

fn build_attachment_info(
    doc: &Document,
    fs_id: ObjectId,
    annot_id: Option<ObjectId>,
    page_number: Option<u32>,
    scope: AttachmentScope,
    fallback_name: Option<&str>,
) -> Option<EmbeddedAttachmentInfo> {
    let fs = doc.get_dictionary(fs_id).ok()?;
    let filename = fs
        .get(b"UF")
        .or_else(|_| fs.get(b"F"))
        .ok()
        .and_then(|o| object_to_text(deref_obj(doc, o)))
        .filter(|s| !s.is_empty())
        .or_else(|| fallback_name.map(|s| s.to_string()))
        .unwrap_or_else(|| "ekli_dosya".to_string());
    let description = fs
        .get(b"Desc")
        .ok()
        .and_then(|o| object_to_text(deref_obj(doc, o)))
        .unwrap_or_default();

    let mut byte_size = 0usize;
    let mut created_date = String::new();
    let mut mime_type = guess_mime_type(&filename).to_string();

    if let Some(ef_dict) = fs.get(b"EF").ok().and_then(|o| deref_dict(doc, o)) {
        if let Ok(st_obj) = ef_dict.get(b"UF").or_else(|_| ef_dict.get(b"F")) {
            if let Object::Stream(st) = deref_obj(doc, st_obj) {
                if let Ok(st_mime) = st.dict.get(b"Subtype").and_then(|o| o.as_name()) {
                    let s = String::from_utf8_lossy(st_mime).into_owned();
                    if !s.is_empty() {
                        mime_type = s;
                    }
                }
                if let Some(params) = st.dict.get(b"Params").ok().and_then(|o| deref_dict(doc, o)) {
                    if let Ok(sz) = params.get(b"Size").and_then(|o| o.as_i64()) {
                        byte_size = sz.max(0) as usize;
                    }
                    if let Some(cd) = params
                        .get(b"CreationDate")
                        .ok()
                        .and_then(|o| object_to_text(deref_obj(doc, o)))
                    {
                        created_date = cd;
                    }
                }
                if byte_size == 0 {
                    byte_size = st
                        .decompressed_content()
                        .map(|d| d.len())
                        .unwrap_or_else(|_| st.content.len());
                }
            }
        }
    }

    Some(EmbeddedAttachmentInfo {
        filespec_id: fs_id,
        annot_id,
        page_number,
        scope,
        filename,
        description,
        byte_size,
        created_date,
        mime_type,
    })
}

fn clean_filename(raw: &str) -> String {
    let base = Path::new(raw)
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| raw.to_string());
    let nfc = normalize_nfc(base.trim());
    if nfc.is_empty() {
        "ekli_dosya".to_string()
    } else {
        nfc
    }
}

fn guess_mime_type(filename: &str) -> &'static str {
    let ext = Path::new(filename)
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "pdf" => "application/pdf",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        "txt" | "csv" | "xfdf" | "xml" => "text/plain",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        _ => "application/octet-stream",
    }
}
