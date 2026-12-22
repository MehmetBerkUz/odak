use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

use lopdf::{Document, Object, ObjectId};
use odak_core::{
    read_bookmarks, save_document_atomic, CoreError, PdfSession, SaveReport,
};

use crate::cloner::{
    deep_clone_page_into_tx, flatten_pages_tree_in_tx, remap_bookmarks_for_page_map,
    set_root_pages_kids_in_tx, write_bookmarks_in_tx,
};
use crate::error::PagesError;
use crate::merge_split::build_chunk_session;

/// Sayfaları verilen 1-tabanlı yeni sıraya (`new_order`) göre yeniden düzenler.
/// Mevcut yer imi ve sayfa içi köprü `ObjectId` başvurularını bozmadan korur.
pub fn reorder_pages(session: &mut PdfSession, new_order: &[u32]) -> Result<(), PagesError> {
    let total = session.page_count();
    if new_order.len() != total as usize {
        return Err(PagesError::InvalidRange(format!(
            "Sıralama listesi tam olarak {total} sayfa içermelidir (verilen: {}).",
            new_order.len()
        )));
    }
    let mut seen = HashSet::with_capacity(new_order.len());
    for &p in new_order {
        if p == 0 || p > total || !seen.insert(p) {
            return Err(PagesError::InvalidRange(format!(
                "Geçersiz veya yinelenen sayfa numarası: {p}"
            )));
        }
    }

    session.apply_mutation_with::<_, _, PagesError>("Sayfaları yeniden sırala", |tx| {
        let (root_pages_id, leaf_ids) = flatten_pages_tree_in_tx(tx)?;
        let reordered: Vec<ObjectId> = new_order
            .iter()
            .map(|&p| leaf_ids[(p - 1) as usize])
            .collect();
        set_root_pages_kids_in_tx(tx, root_pages_id, &reordered)
    })
}

/// Seçilen sayfaları `delta_deg` (90, -90, 180) kadar döndürür.
pub fn rotate_pages(
    session: &mut PdfSession,
    page_numbers: &[u32],
    delta_deg: i32,
) -> Result<(), PagesError> {
    if page_numbers.is_empty() {
        return Err(PagesError::InvalidRange(
            "Döndürmek için en az bir sayfa seçin.".into(),
        ));
    }
    let total = session.page_count();
    let mut targets = Vec::with_capacity(page_numbers.len());
    for &p in page_numbers {
        if p == 0 || p > total {
            return Err(PagesError::InvalidRange(format!(
                "Geçersiz sayfa numarası: {p}"
            )));
        }
        let geom = session.page_geometry(p)?;
        let pid = session.page_object_id(p)?;
        targets.push((pid, (geom.rotation + delta_deg).rem_euclid(360)));
    }

    session.apply_mutation_with::<_, _, PagesError>("Sayfaları döndür", |tx| {
        flatten_pages_tree_in_tx(tx)?;
        for (pid, new_rot) in &targets {
            let mut dict = tx
                .doc()
                .get_dictionary(*pid)
                .map_err(CoreError::from)?
                .clone();
            if *new_rot == 0 {
                dict.remove(b"Rotate");
            } else {
                dict.set("Rotate", Object::Integer(*new_rot as i64));
            }
            tx.set_object(*pid, dict);
        }
        Ok(())
    })
}

/// Seçilen sayfaları belgeden siler ve hayatta kalan yer imlerini günceller (en az 1 sayfa kalmalıdır).
pub fn delete_pages(session: &mut PdfSession, page_numbers: &[u32]) -> Result<(), PagesError> {
    if page_numbers.is_empty() {
        return Err(PagesError::InvalidRange(
            "Silmek için en az bir sayfa seçin.".into(),
        ));
    }
    let total = session.page_count();
    let mut del_set = HashSet::new();
    for &p in page_numbers {
        if p == 0 || p > total {
            return Err(PagesError::InvalidRange(format!(
                "Geçersiz sayfa numarası: {p}"
            )));
        }
        del_set.insert(p);
    }
    if del_set.len() >= total as usize {
        return Err(PagesError::EmptyDocument);
    }

    let bookmarks = read_bookmarks(&session.doc);
    let mut remap = HashMap::new();
    let mut next_num = 1u32;
    for old_p in 1..=total {
        if !del_set.contains(&old_p) {
            remap.insert(old_p, next_num);
            next_num += 1;
        }
    }
    let updated_bms = remap_bookmarks_for_page_map(&bookmarks, &remap);

    session.apply_mutation_with::<_, _, PagesError>("Sayfaları sil", |tx| {
        let (root_pages_id, leaf_ids) = flatten_pages_tree_in_tx(tx)?;
        let surviving: Vec<ObjectId> = leaf_ids
            .into_iter()
            .enumerate()
            .filter_map(|(idx, pid)| {
                if del_set.contains(&(idx as u32 + 1)) {
                    None
                } else {
                    Some(pid)
                }
            })
            .collect();

        set_root_pages_kids_in_tx(tx, root_pages_id, &surviving)?;

        if !bookmarks.is_empty() {
            let new_map: BTreeMap<u32, ObjectId> = surviving
                .iter()
                .enumerate()
                .map(|(i, &pid)| ((i + 1) as u32, pid))
                .collect();
            write_bookmarks_in_tx(tx, &updated_bms, &new_map)?;
        }
        Ok(())
    })
}

/// Seçilen sayfaları bulundukları konumun hemen arkasına çoğaltır.
pub fn duplicate_pages(session: &mut PdfSession, page_numbers: &[u32]) -> Result<(), PagesError> {
    if page_numbers.is_empty() {
        return Err(PagesError::InvalidRange(
            "Çoğaltmak için en az bir sayfa seçin.".into(),
        ));
    }
    let total = session.page_count();
    let mut target_set = HashSet::new();
    for &p in page_numbers {
        if p == 0 || p > total {
            return Err(PagesError::InvalidRange(format!(
                "Geçersiz sayfa numarası: {p}"
            )));
        }
        target_set.insert(p);
    }

    let src_snapshot = session.doc.clone();
    session.apply_mutation_with::<_, _, PagesError>("Sayfaları çoğalt", |tx| {
        let (root_pages_id, leaf_ids) = flatten_pages_tree_in_tx(tx)?;
        let mut next_kids = Vec::with_capacity(leaf_ids.len() + target_set.len());

        for (idx, pid) in leaf_ids.into_iter().enumerate() {
            next_kids.push(pid);
            let p_num = idx as u32 + 1;
            if target_set.contains(&p_num) {
                let mut local_map = HashMap::new();
                let dup_pid = deep_clone_page_into_tx(
                    &src_snapshot,
                    pid,
                    tx,
                    root_pages_id,
                    &mut local_map,
                )?;
                next_kids.push(dup_pid);
            }
        }

        set_root_pages_kids_in_tx(tx, root_pages_id, &next_kids)
    })
}

/// Seçilen sayfaları bağımsız yeni bir `PdfSession` belgesine ayıklar.
pub fn extract_pages_to_session(
    doc: &Document,
    page_numbers: &[u32],
) -> Result<PdfSession, PagesError> {
    let bms = read_bookmarks(doc);
    build_chunk_session(doc, page_numbers, &bms)
}

/// Seçilen sayfaları yeni bir yerel PDF dosyasına ayıklar ve atomik olarak kaydeder.
pub fn extract_pages_to_file(
    doc: &Document,
    page_numbers: &[u32],
    output_path: &Path,
) -> Result<SaveReport, PagesError> {
    let mut extracted = extract_pages_to_session(doc, page_numbers)?;
    save_document_atomic(&mut extracted.doc, output_path).map_err(PagesError::from)
}
