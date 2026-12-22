use std::collections::BTreeMap;
use std::io::Write;

use flate2::write::ZlibEncoder;
use flate2::Compression;
use lopdf::content::{Content, Operation};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream, StringFormat};
use odak_core::{
    object_to_text, pdf_text_object, DocumentTransaction, PdfSession,
};
use odak_fonts::{
    collect_used_glyphs, embed_subset_font_in_tx, encode_shaped_line_to_tj, shape_text_tr,
    FontRegistry,
};
use serde::{Deserialize, Serialize};

use crate::error::EditError;

/// Köprü hedef türü (sayfa içi, belge dışı URL üstverisi veya yerel dosya).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum HyperlinkTarget {
    InternalPage { page_number: u32, top_pt: Option<f32> },
    ExternalUrl { url: String },
    LocalFile { path: String },
}

/// Sayfa üzerindeki tıklanabilir köprü açıklaması.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HyperlinkInfo {
    pub annot_id: (u32, u16),
    pub page_number: u32,
    pub rect: [f32; 4],
    pub target: HyperlinkTarget,
    pub border_rgb: Option<[f32; 3]>,
}

/// Gömülü multimedya veya 3B nesne türü.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MultimediaKind {
    Audio,
    Video,
    Model3D,
}

/// Sayfaya gömülü yerel ses, video veya 3B nesne özeti.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MultimediaInfo {
    pub annot_id: (u32, u16),
    pub page_number: u32,
    pub rect: [f32; 4],
    pub kind: MultimediaKind,
    pub filename: String,
    pub mime_type: String,
    pub byte_size: usize,
}

/// Belirtilen sayfadaki tüm `/Link` köprü açıklamalarını listeler.
pub fn list_hyperlinks(doc: &Document, page_number: u32) -> Vec<HyperlinkInfo> {
    let Ok(page_id) = page_id_for(doc, page_number) else {
        return Vec::new();
    };
    let page_map: BTreeMap<ObjectId, u32> = doc
        .get_pages()
        .into_iter()
        .map(|(n, id)| (id, n))
        .collect();

    let mut out = Vec::new();
    for annot_id in page_annot_ids(doc, page_id) {
        let Ok(dict) = doc.get_dictionary(annot_id) else {
            continue;
        };
        let subtype = dict.get(b"Subtype").ok().and_then(|o| o.as_name().ok());
        if subtype != Some(b"Link") {
            continue;
        }
        let rect = parse_rect(doc, dict.get(b"Rect").ok()).unwrap_or([0.0, 0.0, 100.0, 20.0]);
        let border_rgb = parse_color_rgb(doc, dict.get(b"C").ok());

        let target = if let Ok(dest) = dict.get(b"Dest") {
            parse_link_dest(doc, dest, &page_map)
        } else if let Ok(act_obj) = dict.get(b"A") {
            parse_link_action(doc, act_obj, &page_map)
        } else {
            None
        };

        if let Some(target) = target {
            out.push(HyperlinkInfo {
                annot_id,
                page_number,
                rect,
                target,
                border_rgb,
            });
        }
    }
    out
}

/// Sayfaya tıklanabilir köprü (`/Subtype /Link`) ekler.
pub fn add_hyperlink(
    session: &mut PdfSession,
    page_number: u32,
    rect: [f32; 4],
    target: HyperlinkTarget,
    border_rgb: Option<[f32; 3]>,
) -> Result<HyperlinkInfo, EditError> {
    let page_id = session.page_object_id(page_number)?;
    let target_page_id = match &target {
        HyperlinkTarget::InternalPage { page_number: p, .. } => {
            Some(session.page_object_id(*p)?)
        }
        _ => None,
    };

    let norm_rect = normalize_rect(rect);

    session
        .apply_mutation_with::<_, _, EditError>("Köprü ekle", |tx| {
            let mut annot = Dictionary::new();
            annot.set("Type", Object::Name(b"Annot".to_vec()));
            annot.set("Subtype", Object::Name(b"Link".to_vec()));
            annot.set(
                "Rect",
                Object::Array(norm_rect.iter().map(|&v| Object::Real(v as f64)).collect()),
            );

            if let Some([r, g, b]) = border_rgb {
                annot.set("Border", Object::Array(vec![0.into(), 0.into(), 1.into()]));
                annot.set(
                    "C",
                    Object::Array(vec![
                        Object::Real(r as f64),
                        Object::Real(g as f64),
                        Object::Real(b as f64),
                    ]),
                );
            } else {
                annot.set("Border", Object::Array(vec![0.into(), 0.into(), 0.into()]));
            }

            match &target {
                HyperlinkTarget::InternalPage { top_pt, .. } => {
                    let pid = target_page_id.unwrap();
                    let dest = match top_pt {
                        Some(top) => Object::Array(vec![
                            Object::Reference(pid),
                            Object::Name(b"XYZ".to_vec()),
                            Object::Null,
                            Object::Real(*top as f64),
                            Object::Null,
                        ]),
                        None => Object::Array(vec![
                            Object::Reference(pid),
                            Object::Name(b"Fit".to_vec()),
                        ]),
                    };
                    annot.set("Dest", dest);
                }
                HyperlinkTarget::ExternalUrl { url } => {
                    let mut action = Dictionary::new();
                    action.set("Type", Object::Name(b"Action".to_vec()));
                    action.set("S", Object::Name(b"URI".to_vec()));
                    action.set(
                        "URI",
                        Object::String(url.as_bytes().to_vec(), StringFormat::Literal),
                    );
                    annot.set("A", Object::Dictionary(action));
                }
                HyperlinkTarget::LocalFile { path } => {
                    let mut filespec = Dictionary::new();
                    filespec.set("Type", Object::Name(b"Filespec".to_vec()));
                    filespec.set("F", pdf_text_object(path));
                    filespec.set("UF", pdf_text_object(path));
                    let fs_id = tx.add_object(filespec);

                    let mut action = Dictionary::new();
                    action.set("Type", Object::Name(b"Action".to_vec()));
                    action.set("S", Object::Name(b"Launch".to_vec()));
                    action.set("F", Object::Reference(fs_id));
                    annot.set("A", Object::Dictionary(action));
                }
            }

            let annot_id = tx.add_object(annot);
            append_page_annot(tx, page_id, annot_id)?;

            Ok(HyperlinkInfo {
                annot_id,
                page_number,
                rect: norm_rect,
                target: target.clone(),
                border_rgb,
            })
        })}

/// Sayfadan bir köprüyü kaldırır.
pub fn delete_hyperlink(
    session: &mut PdfSession,
    page_number: u32,
    annot_id: (u32, u16),
) -> Result<(), EditError> {
    delete_page_annot(session, page_number, annot_id, "Köprüyü sil")
}

/// Sayfadaki gömülü ses, video ve 3B (`/3D`, `/RichMedia`) nesnelerini listeler.
pub fn list_multimedia(doc: &Document, page_number: u32) -> Vec<MultimediaInfo> {
    let Ok(page_id) = page_id_for(doc, page_number) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for annot_id in page_annot_ids(doc, page_id) {
        let Ok(dict) = doc.get_dictionary(annot_id) else {
            continue;
        };
        let subtype = dict.get(b"Subtype").ok().and_then(|o| o.as_name().ok());
        if subtype != Some(b"RichMedia") && subtype != Some(b"3D") {
            continue;
        }
        let kind_str = dict
            .get(b"OdakMediaKind")
            .ok()
            .and_then(|o| object_to_text(deref_obj(doc, o)));
        let kind = match (subtype, kind_str.as_deref()) {
            (Some(b"3D"), _) | (_, Some("Model3D")) => MultimediaKind::Model3D,
            (_, Some("Audio")) => MultimediaKind::Audio,
            _ => MultimediaKind::Video,
        };
        let mime_type = dict
            .get(b"OdakMimeType")
            .ok()
            .and_then(|o| object_to_text(deref_obj(doc, o)))
            .unwrap_or_else(|| "application/octet-stream".to_string());
        let rect = parse_rect(doc, dict.get(b"Rect").ok()).unwrap_or([72.0, 400.0, 320.0, 580.0]);

        let (filename, byte_size) = resolve_annot_file_info(doc, dict);
        out.push(MultimediaInfo {
            annot_id,
            page_number,
            rect,
            kind,
            filename,
            mime_type,
            byte_size,
        });
    }
    out
}

/// Sayfaya yerel ses (MP3/WAV), video (MP4/WebM) veya 3B model (OBJ/STL/U3D) gömer.
#[allow(clippy::too_many_arguments)]
pub fn embed_multimedia(
    session: &mut PdfSession,
    page_number: u32,
    rect: [f32; 4],
    kind: MultimediaKind,
    filename: &str,
    mime_type: &str,
    file_bytes: &[u8],
    registry: &FontRegistry,
) -> Result<MultimediaInfo, EditError> {
    let page_id = session.page_object_id(page_number)?;
    let norm_rect = normalize_rect(rect);
    let byte_size = file_bytes.len();
    let label_prefix = match kind {
        MultimediaKind::Audio => "Ses Kaydı",
        MultimediaKind::Video => "Video",
        MultimediaKind::Model3D => "3B Nesne",
    };
    let poster_text = format!("{label_prefix}: {filename}");
    let resolved = registry.resolve_for_text("Liberation Sans", true, false, &poster_text)?;

    session
        .apply_mutation_with::<_, _, EditError>("Multimedya / 3B nesne göm", |tx| {
            // 1. Gömülü dosya akışı
            let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
            enc.write_all(file_bytes)?;
            let compressed = enc.finish()?;

            let mut params = Dictionary::new();
            params.set("Size", Object::Integer(byte_size as i64));
            let mut ef_dict = Dictionary::new();
            ef_dict.set("Type", Object::Name(b"EmbeddedFile".to_vec()));
            ef_dict.set("Subtype", Object::Name(mime_type.as_bytes().to_vec()));
            ef_dict.set("Filter", Object::Name(b"FlateDecode".to_vec()));
            ef_dict.set("Params", Object::Dictionary(params));
            let ef_stream_id = tx.add_object(Stream::new(ef_dict, compressed.clone()));

            // 2. Filespec
            let mut ef_map = Dictionary::new();
            ef_map.set("F", Object::Reference(ef_stream_id));
            ef_map.set("UF", Object::Reference(ef_stream_id));

            let mut filespec = Dictionary::new();
            filespec.set("Type", Object::Name(b"Filespec".to_vec()));
            filespec.set("F", pdf_text_object(filename));
            filespec.set("UF", pdf_text_object(filename));
            filespec.set("EF", Object::Dictionary(ef_map));
            let filespec_id = tx.add_object(filespec);

            // 3. Alt-kümelenmiş Türkçe poster görünüm akışı (/AP /N)
            let ap_id = build_media_poster_ap(tx, norm_rect, &poster_text, kind, &resolved)?;

            // 4. Açıklama sözlüğü (/3D veya /RichMedia)
            let mut annot = Dictionary::new();
            annot.set("Type", Object::Name(b"Annot".to_vec()));
            annot.set(
                "Rect",
                Object::Array(norm_rect.iter().map(|&v| Object::Real(v as f64)).collect()),
            );
            annot.set(
                "OdakMediaKind",
                pdf_text_object(match kind {
                    MultimediaKind::Audio => "Audio",
                    MultimediaKind::Video => "Video",
                    MultimediaKind::Model3D => "Model3D",
                }),
            );
            annot.set("OdakMimeType", pdf_text_object(mime_type));
            annot.set("OdakFilespec", Object::Reference(filespec_id));
            annot.set("Contents", pdf_text_object(&poster_text));

            let mut ap_dict = Dictionary::new();
            ap_dict.set("N", Object::Reference(ap_id));
            annot.set("AP", Object::Dictionary(ap_dict));

            if kind == MultimediaKind::Model3D {
                annot.set("Subtype", Object::Name(b"3D".to_vec()));
                let mut stream_3d_dict = Dictionary::new();
                stream_3d_dict.set("Type", Object::Name(b"3D".to_vec()));
                stream_3d_dict.set("Subtype", Object::Name(b"U3D".to_vec()));
                stream_3d_dict.set("Filter", Object::Name(b"FlateDecode".to_vec()));
                let stream_3d_id = tx.add_object(Stream::new(stream_3d_dict, compressed));

                let mut view_dict = Dictionary::new();
                view_dict.set("Type", Object::Name(b"3DView".to_vec()));
                view_dict.set("XN", pdf_text_object("Varsayılan Görünüm"));
                let view_id = tx.add_object(view_dict);

                annot.set("3DD", Object::Reference(stream_3d_id));
                annot.set("3DV", Object::Reference(view_id));
            } else {
                annot.set("Subtype", Object::Name(b"RichMedia".to_vec()));
                let mut assets = Dictionary::new();
                assets.set(
                    "Names",
                    Object::Array(vec![
                        pdf_text_object(filename),
                        Object::Reference(filespec_id),
                    ]),
                );
                let mut content = Dictionary::new();
                content.set("Assets", Object::Dictionary(assets));
                annot.set("RichMediaContent", Object::Dictionary(content));
            }

            let annot_id = tx.add_object(annot);
            append_page_annot(tx, page_id, annot_id)?;

            Ok(MultimediaInfo {
                annot_id,
                page_number,
                rect: norm_rect,
                kind,
                filename: filename.to_string(),
                mime_type: mime_type.to_string(),
                byte_size,
            })
        })}

/// Sayfaya gömülü multimedya / 3B nesnenin dosya adını, MIME türünü ve ham baytlarını çıkarır.
pub fn extract_multimedia_bytes(
    doc: &Document,
    annot_id: (u32, u16),
) -> Result<(String, String, Vec<u8>), EditError> {
    let dict = doc
        .get_dictionary(annot_id)
        .map_err(|_| EditError::NodeNotFound(format!("Multimedya nesnesi ({} {})", annot_id.0, annot_id.1)))?;

    let mime = dict
        .get(b"OdakMimeType")
        .ok()
        .and_then(|o| object_to_text(deref_obj(doc, o)))
        .unwrap_or_else(|| "application/octet-stream".to_string());

    if let Ok(fs_obj) = dict.get(b"OdakFilespec") {
        if let Some(fs_dict) = deref_dict(doc, fs_obj) {
            let fname = fs_dict
                .get(b"UF")
                .or_else(|_| fs_dict.get(b"F"))
                .ok()
                .and_then(|o| object_to_text(deref_obj(doc, o)))
                .unwrap_or_else(|| "medya.bin".to_string());
            if let Ok(ef_obj) = fs_dict.get(b"EF") {
                if let Some(ef_dict) = deref_dict(doc, ef_obj) {
                    if let Ok(stream_ref) = ef_dict.get(b"F") {
                        if let Some(bytes) = deref_stream_bytes(doc, stream_ref) {
                            return Ok((fname, mime, bytes));
                        }
                    }
                }
            }
        }
    }

    if let Ok(s3d) = dict.get(b"3DD") {
        if let Some(bytes) = deref_stream_bytes(doc, s3d) {
            return Ok(("model.3d".to_string(), mime, bytes));
        }
    }

    Err(EditError::MediaError(
        "Gömülü multimedya akışı çözümlenemedi.".into(),
    ))
}

/// Sayfadan gömülü multimedya / 3B nesnesini kaldırır.
pub fn delete_multimedia(
    session: &mut PdfSession,
    page_number: u32,
    annot_id: (u32, u16),
) -> Result<(), EditError> {
    delete_page_annot(session, page_number, annot_id, "Multimedya nesnesini sil")
}

fn build_media_poster_ap(
    tx: &mut DocumentTransaction<'_>,
    rect: [f32; 4],
    label: &str,
    kind: MultimediaKind,
    resolved: &odak_fonts::ResolvedFont,
) -> Result<ObjectId, EditError> {
    let w = (rect[2] - rect[0]).max(40.0);
    let h = (rect[3] - rect[1]).max(24.0);
    let shaped = shape_text_tr(&resolved.ttf_bytes, resolved.face_index, label, 10.0)?;
    let used = collect_used_glyphs(std::slice::from_ref(&shaped));
    let font_handle = embed_subset_font_in_tx(tx, resolved, &used, "F_MEDIA".to_string())?;

    let (bg_r, bg_g, bg_b) = match kind {
        MultimediaKind::Audio => (0.93, 0.96, 1.0),
        MultimediaKind::Video => (0.94, 0.95, 0.98),
        MultimediaKind::Model3D => (0.95, 0.97, 0.94),
    };

    let ops = vec![
        Operation::new("q", vec![]),
        Operation::new("rg", vec![bg_r.into(), bg_g.into(), bg_b.into()]),
        Operation::new("RG", vec![0.25.into(), 0.4.into(), 0.75.into()]),
        Operation::new("w", vec![1.0.into()]),
        Operation::new("re", vec![0.5.into(), 0.5.into(), (w - 1.0).into(), (h - 1.0).into()]),
        Operation::new("B", vec![]),
        Operation::new("BT", vec![]),
        Operation::new("rg", vec![0.1.into(), 0.15.into(), 0.25.into()]),
        Operation::new("Tf", vec![Object::Name(b"F_MEDIA".to_vec()), 10.into()]),
        Operation::new("Td", vec![10.into(), (h * 0.5 - 4.0).into()]),
        Operation::new("TJ", vec![encode_shaped_line_to_tj(&shaped, &font_handle)]),
        Operation::new("ET", vec![]),
        Operation::new("Q", vec![]),
    ];
    let bytes = (Content { operations: ops })
        .encode()
        .map_err(|e| EditError::StreamParse(e.to_string()))?;

    let mut fonts = Dictionary::new();
    fonts.set("F_MEDIA", Object::Reference(font_handle.font_obj_id));
    let mut res = Dictionary::new();
    res.set("Font", Object::Dictionary(fonts));

    let mut ap_dict = Dictionary::new();
    ap_dict.set("Type", Object::Name(b"XObject".to_vec()));
    ap_dict.set("Subtype", Object::Name(b"Form".to_vec()));
    ap_dict.set(
        "BBox",
        Object::Array(vec![0.into(), 0.into(), Object::Real(w as f64), Object::Real(h as f64)]),
    );
    ap_dict.set("Resources", Object::Dictionary(res));
    Ok(tx.add_object(Stream::new(ap_dict, bytes)))
}

fn delete_page_annot(
    session: &mut PdfSession,
    page_number: u32,
    annot_id: (u32, u16),
    label_tr: &str,
) -> Result<(), EditError> {
    let page_id = session.page_object_id(page_number)?;
    session
        .apply_mutation_with::<_, _, EditError>(label_tr, |tx| {
            let annots_entry = tx
                .get_object(page_id)?
                .as_dict()
                .ok()
                .and_then(|d| d.get(b"Annots").ok().cloned());
            match annots_entry {
                Some(Object::Reference(arr_id)) => {
                    if let Ok(Object::Array(arr)) = tx.get_object_mut(arr_id) {
                        arr.retain(|o| o.as_reference().ok() != Some(annot_id));
                    }
                }
                Some(Object::Array(_)) => {
                    if let Ok(Object::Dictionary(page_dict)) = tx.get_object_mut(page_id) {
                        if let Ok(Object::Array(arr)) = page_dict.get_mut(b"Annots") {
                            arr.retain(|o| o.as_reference().ok() != Some(annot_id));
                        }
                    }
                }
                _ => {}
            }
            tx.remove_object(annot_id);
            Ok(())
        })}

fn append_page_annot(
    tx: &mut DocumentTransaction<'_>,
    page_id: ObjectId,
    annot_id: ObjectId,
) -> Result<(), odak_core::CoreError> {
    let existing = tx
        .get_object(page_id)?
        .as_dict()
        .ok()
        .and_then(|d| d.get(b"Annots").ok().cloned());
    match existing {
        Some(Object::Reference(arr_id)) => {
            if let Ok(Object::Array(arr)) = tx.get_object_mut(arr_id) {
                arr.push(Object::Reference(annot_id));
                return Ok(());
            }
        }
        Some(Object::Array(mut arr)) => {
            arr.push(Object::Reference(annot_id));
            let dict = tx.get_object_mut(page_id)?.as_dict_mut().unwrap();
            dict.set("Annots", Object::Array(arr));
            return Ok(());
        }
        _ => {}
    }
    let dict = tx.get_object_mut(page_id)?.as_dict_mut().unwrap();
    dict.set("Annots", Object::Array(vec![Object::Reference(annot_id)]));
    Ok(())
}

fn resolve_annot_file_info(doc: &Document, dict: &Dictionary) -> (String, usize) {
    if let Ok(fs_obj) = dict.get(b"OdakFilespec") {
        if let Some(fs_dict) = deref_dict(doc, fs_obj) {
            let fname = fs_dict
                .get(b"UF")
                .or_else(|_| fs_dict.get(b"F"))
                .ok()
                .and_then(|o| object_to_text(deref_obj(doc, o)))
                .unwrap_or_else(|| "ekli_medya".to_string());
            let size = fs_dict
                .get(b"EF")
                .ok()
                .and_then(|o| deref_dict(doc, o))
                .and_then(|ef| ef.get(b"F").ok())
                .and_then(|s| deref_stream_bytes(doc, s))
                .map(|b| b.len())
                .unwrap_or(0);
            return (fname, size);
        }
    }
    ("medya".to_string(), 0)
}

fn parse_link_dest(
    doc: &Document,
    dest_obj: &Object,
    page_map: &BTreeMap<ObjectId, u32>,
) -> Option<HyperlinkTarget> {
    let arr = match deref_obj(doc, dest_obj) {
        Object::Array(a) => a.as_slice(),
        _ => return None,
    };
    let page_num = arr
        .first()
        .and_then(|o| o.as_reference().ok())
        .and_then(|pid| page_map.get(&pid).copied())?;
    let top_pt = if arr.get(1).and_then(|o| o.as_name().ok()) == Some(b"XYZ") {
        arr.get(3).and_then(obj_as_f32)
    } else if arr.get(1).and_then(|o| o.as_name().ok()) == Some(b"FitH") {
        arr.get(2).and_then(obj_as_f32)
    } else {
        None
    };
    Some(HyperlinkTarget::InternalPage {
        page_number: page_num,
        top_pt,
    })
}

fn parse_link_action(
    doc: &Document,
    act_obj: &Object,
    page_map: &BTreeMap<ObjectId, u32>,
) -> Option<HyperlinkTarget> {
    let act = deref_dict(doc, act_obj)?;
    let s = act.get(b"S").ok().and_then(|o| o.as_name().ok())?;
    match s {
        b"URI" => {
            let uri = act
                .get(b"URI")
                .ok()
                .and_then(|o| object_to_text(deref_obj(doc, o)))?;
            Some(HyperlinkTarget::ExternalUrl { url: uri })
        }
        b"GoTo" => act
            .get(b"D")
            .ok()
            .and_then(|d| parse_link_dest(doc, d, page_map)),
        b"Launch" => {
            let f_obj = act.get(b"F").ok()?;
            let path = match deref_obj(doc, f_obj) {
                Object::Dictionary(fs) => fs
                    .get(b"UF")
                    .or_else(|_| fs.get(b"F"))
                    .ok()
                    .and_then(|o| object_to_text(deref_obj(doc, o))),
                other => object_to_text(other),
            }?;
            Some(HyperlinkTarget::LocalFile { path })
        }
        _ => None,
    }
}

fn page_id_for(doc: &Document, page_number: u32) -> Result<ObjectId, EditError> {
    doc.get_pages()
        .get(&page_number)
        .copied()
        .ok_or(EditError::InvalidPage(page_number))
}

fn page_annot_ids(doc: &Document, page_id: ObjectId) -> Vec<ObjectId> {
    let Ok(page_dict) = doc.get_dictionary(page_id) else {
        return Vec::new();
    };
    let Ok(annots_obj) = page_dict.get(b"Annots") else {
        return Vec::new();
    };
    let Some(arr) = (match deref_obj(doc, annots_obj) {
        Object::Array(a) => Some(a.as_slice()),
        _ => None,
    }) else {
        return Vec::new();
    };
    arr.iter().filter_map(|o| o.as_reference().ok()).collect()
}

pub(crate) fn normalize_rect(r: [f32; 4]) -> [f32; 4] {
    [r[0].min(r[2]), r[1].min(r[3]), r[0].max(r[2]), r[1].max(r[3])]
}

fn parse_rect(doc: &Document, obj: Option<&Object>) -> Option<[f32; 4]> {
    let Object::Array(arr) = deref_obj(doc, obj?) else {
        return None;
    };
    if arr.len() < 4 {
        return None;
    }
    Some([
        obj_as_f32(&arr[0])?,
        obj_as_f32(&arr[1])?,
        obj_as_f32(&arr[2])?,
        obj_as_f32(&arr[3])?,
    ])
}

fn parse_color_rgb(doc: &Document, obj: Option<&Object>) -> Option<[f32; 3]> {
    let Object::Array(arr) = deref_obj(doc, obj?) else {
        return None;
    };
    if arr.len() < 3 {
        return None;
    }
    Some([
        obj_as_f32(&arr[0])?,
        obj_as_f32(&arr[1])?,
        obj_as_f32(&arr[2])?,
    ])
}

fn obj_as_f32(obj: &Object) -> Option<f32> {
    match obj {
        Object::Real(v) => Some(*v as f32),
        Object::Integer(v) => Some(*v as f32),
        _ => None,
    }
}

fn deref_obj<'a>(doc: &'a Document, mut obj: &'a Object) -> &'a Object {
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

fn deref_dict<'a>(doc: &'a Document, obj: &'a Object) -> Option<&'a Dictionary> {
    match deref_obj(doc, obj) {
        Object::Dictionary(d) => Some(d),
        _ => None,
    }
}

fn deref_stream_bytes(doc: &Document, obj: &Object) -> Option<Vec<u8>> {
    match deref_obj(doc, obj) {
        Object::Stream(s) => s
            .decompressed_content()
            .ok()
            .or_else(|| Some(s.content.clone())),
        _ => None,
    }
}
