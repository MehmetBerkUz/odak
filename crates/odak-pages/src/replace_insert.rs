use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::Path;

use flate2::write::ZlibEncoder;
use flate2::Compression;
use lopdf::{Dictionary, Object, ObjectId, Stream};
use odak_core::{CoreError, PdfSession};
use odak_platform_win::ScannedPage;

use crate::cloner::{
    build_image_page_in_tx, clone_object_deep, flatten_pages_tree_in_tx,
    materialize_page_inherited_attrs, set_root_pages_kids_in_tx,
};
use crate::crop_resize::{PageOrientation, StandardPageSize};
use crate::error::PagesError;

/// Hedef belgedeki `[target_start_page..=target_end_page]` sayfalarını kaynak PDF'ten alınan
/// sayfalarla değiştirir; hedef sayfa `ObjectId`lerini koruduğu için tüm yer imleri
/// (`/Outlines`) ve sayfa içi/dışı `/Link` köprüleri bozulmadan yaşar.
pub fn replace_pages_preserving_links(
    session: &mut PdfSession,
    target_start_page: u32,
    target_end_page: u32,
    source_pdf_path: &Path,
    source_start_page: u32,
) -> Result<u32, PagesError> {
    let target_total = session.page_count();
    if target_start_page == 0
        || target_end_page < target_start_page
        || target_end_page > target_total
    {
        return Err(PagesError::InvalidRange(format!(
            "Hedef sayfa aralığı ({target_start_page}-{target_end_page}) geçersiz (1-{target_total})."
        )));
    }
    if source_start_page == 0 {
        return Err(PagesError::InvalidRange(
            "Kaynak başlangıç sayfası en az 1 olmalıdır.".into(),
        ));
    }

    let replace_count = target_end_page - target_start_page + 1;
    let src_session = PdfSession::open(source_pdf_path)?;
    let src_pages = src_session.doc.get_pages();
    let src_total = src_pages.len() as u32;
    let src_end_page = source_start_page + replace_count - 1;
    if src_end_page > src_total {
        return Err(PagesError::InvalidRange(format!(
            "Kaynak PDF'te {source_start_page}. sayfadan itibaren {replace_count} sayfa bulunmuyor (toplam: {src_total})."
        )));
    }

    let mut pairs = Vec::with_capacity(replace_count as usize);
    for offset in 0..replace_count {
        let t_num = target_start_page + offset;
        let s_num = source_start_page + offset;
        let t_pid = session.page_object_id(t_num)?;
        let s_pid = src_pages[&s_num];
        pairs.push((t_pid, s_pid));
    }

    let src_doc = src_session.doc;
    let src_page_set: HashSet<ObjectId> = src_doc.get_pages().into_values().collect();

    session.apply_mutation_with::<_, _, PagesError>(
        "Sayfaları yer imlerini ve köprüleri koruyarak değiştir",
        |tx| {
            flatten_pages_tree_in_tx(tx)?;
            let mut id_map = HashMap::new();

            for &(t_pid, s_pid) in &pairs {
                // Hedef sayfa üzerindeki mevcut `/Link` köprü açıklamalarını koru
                let preserved_links = collect_existing_link_annots(tx.doc(), t_pid);

                let orig_target_dict = tx
                    .doc()
                    .get_dictionary(t_pid)
                    .map_err(CoreError::from)?
                    .clone();
                let parent_ref = orig_target_dict.get(b"Parent").ok().cloned();

                let mut src_dict = src_doc
                    .get_dictionary(s_pid)
                    .map_err(CoreError::from)?
                    .clone();
                materialize_page_inherited_attrs(&src_doc, s_pid, &mut src_dict);
                src_dict.remove(b"Parent");
                src_dict.remove(b"StructParents");
                src_dict.remove(b"B");
                src_dict.remove(b"Annots");

                let mut next_dict = Dictionary::new();
                for (k, v) in src_dict.iter() {
                    let cloned_v =
                        clone_object_deep(&src_doc, v, tx, &src_page_set, &mut id_map)?;
                    next_dict.set(k.clone(), cloned_v);
                }
                next_dict.set("Type", Object::Name(b"Page".to_vec()));
                if let Some(pref) = parent_ref {
                    next_dict.set("Parent", pref);
                }
                if !preserved_links.is_empty() {
                    next_dict.set("Annots", Object::Array(preserved_links));
                }

                // Aynı `ObjectId` üzerinde güncelle: tüm `/Outlines` ve gelen `/Link`ler sağlam kalır
                tx.set_object(t_pid, next_dict);
            }
            Ok(())
        },
    )?;

    Ok(replace_count)
}

fn collect_existing_link_annots(doc: &lopdf::Document, page_id: ObjectId) -> Vec<Object> {
    let Ok(page_dict) = doc.get_dictionary(page_id) else {
        return Vec::new();
    };
    let Ok(annots_obj) = page_dict.get(b"Annots") else {
        return Vec::new();
    };
    let arr = match annots_obj {
        Object::Array(a) => a.clone(),
        Object::Reference(rid) => doc
            .get_object(*rid)
            .ok()
            .and_then(|o| o.as_array().ok())
            .cloned()
            .unwrap_or_default(),
        _ => Vec::new(),
    };

    let mut kept = Vec::new();
    for item in arr {
        let is_link = match &item {
            Object::Reference(aid) => doc
                .get_dictionary(*aid)
                .ok()
                .and_then(|d| d.get(b"Subtype").ok())
                .and_then(|o| o.as_name().ok())
                == Some(b"Link"),
            Object::Dictionary(d) => d.get(b"Subtype").ok().and_then(|o| o.as_name().ok())
                == Some(b"Link"),
            _ => false,
        };
        if is_link {
            kept.push(item);
        }
    }
    kept
}

/// Belirtilen sayfanın (`0` = en baş) arkasına bir veya daha çok boş sayfa ekler.
pub fn insert_blank_pages(
    session: &mut PdfSession,
    insert_after_page: u32,
    count: u32,
    size: StandardPageSize,
    orientation: PageOrientation,
) -> Result<(), PagesError> {
    let total = session.page_count();
    if insert_after_page > total {
        return Err(PagesError::InvalidRange(format!(
            "Ekleme konumu ({insert_after_page}) 0-{total} aralığında olmalıdır."
        )));
    }
    let add_count = count.clamp(1, 200);
    let ref_page = insert_after_page.max(1).min(total);
    let ref_geom = session.page_geometry(ref_page)?;
    let (w, h) = size.resolve_dimensions(ref_geom.width_pt, ref_geom.height_pt, orientation);

    session.apply_mutation_with::<_, _, PagesError>("Boş sayfa ekle", |tx| {
        let (root_pages_id, mut kids) = flatten_pages_tree_in_tx(tx)?;
        let mut new_ids = Vec::with_capacity(add_count as usize);

        let empty_compressed = {
            let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
            enc.write_all(b"")?;
            enc.finish()?
        };

        for _ in 0..add_count {
            let mut s_dict = Dictionary::new();
            s_dict.set("Filter", Object::Name(b"FlateDecode".to_vec()));
            let content_id = tx.add_object(Stream::new(s_dict, empty_compressed.clone()));
            let res_id = tx.add_object(Dictionary::new());
            let media = vec![
                Object::Real(0.0),
                Object::Real(0.0),
                Object::Real(w as f64),
                Object::Real(h as f64),
            ];
            let mut p_dict = Dictionary::new();
            p_dict.set("Type", Object::Name(b"Page".to_vec()));
            p_dict.set("Parent", Object::Reference(root_pages_id));
            p_dict.set("MediaBox", Object::Array(media.clone()));
            p_dict.set("CropBox", Object::Array(media));
            p_dict.set("Resources", Object::Reference(res_id));
            p_dict.set("Contents", Object::Reference(content_id));
            new_ids.push(tx.add_object(p_dict));
        }

        let tail = kids.split_off(insert_after_page as usize);
        kids.extend(new_ids);
        kids.extend(tail);
        set_root_pages_kids_in_tx(tx, root_pages_id, &kids)
    })
}

/// Tarayıcıdan veya yerel taranmış görsel dosyasından alınan sayfayı belgeye ekler.
pub fn insert_scanned_page(
    session: &mut PdfSession,
    insert_after_page: u32,
    scanned: &ScannedPage,
) -> Result<(), PagesError> {
    let total = session.page_count();
    if insert_after_page > total {
        return Err(PagesError::InvalidRange(format!(
            "Ekleme konumu ({insert_after_page}) 0-{total} aralığında olmalıdır."
        )));
    }

    session.apply_mutation_with::<_, _, PagesError>("Taranmış sayfa ekle", |tx| {
        let (root_pages_id, mut kids) = flatten_pages_tree_in_tx(tx)?;
        let new_pid = build_image_page_in_tx(
            tx,
            root_pages_id,
            &scanned.image_bytes,
            Some(scanned.dpi),
            true,
        )?;
        let tail = kids.split_off(insert_after_page as usize);
        kids.push(new_pid);
        kids.extend(tail);
        set_root_pages_kids_in_tx(tx, root_pages_id, &kids)
    })
}
