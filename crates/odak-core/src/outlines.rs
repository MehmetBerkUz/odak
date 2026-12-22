use std::collections::{HashMap, HashSet};

use lopdf::{Dictionary, Document, Object, ObjectId};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::document::{obj_to_f32, PdfSession};
use crate::error::CoreError;
use crate::pdf_string::{object_to_text, pdf_text_object};

/// Yer imi hedefinin sayfa görüntüleme kipi.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BookmarkDestType {
    Fit,
    FitH,
    XYZ,
    FitV,
    None,
}

/// PDF `/Outlines` ağacındaki tek bir yer imi düğümü (iç içe alt yer imleriyle).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BookmarkNode {
    pub id: String,
    pub title: String,
    pub target_page: Option<u32>,
    pub dest_type: BookmarkDestType,
    pub dest_top: Option<f32>,
    pub dest_zoom: Option<f32>,
    pub color_rgb: Option<[f32; 3]>,
    pub bold: bool,
    pub italic: bool,
    pub expanded: bool,
    pub children: Vec<BookmarkNode>,
}

/// Belgedeki `/Outlines` ağacını ve hedeflerini (doğrudan, `/GoTo` eylemi ve adlandırılmış hedefler) okur.
pub fn read_bookmarks(doc: &Document) -> Vec<BookmarkNode> {
    let Ok(catalog) = doc.catalog() else {
        return Vec::new();
    };
    let Ok(outlines_ref) = catalog.get(b"Outlines") else {
        return Vec::new();
    };
    let Some(outlines_dict) = deref_dict(doc, outlines_ref) else {
        return Vec::new();
    };

    let page_map: HashMap<ObjectId, u32> = doc
        .get_pages()
        .into_iter()
        .map(|(num, id)| (id, num))
        .collect();
    let named_dests = collect_named_dests(doc, catalog);

    let mut visited = HashSet::new();
    let first = outlines_dict.get(b"First").ok().and_then(|o| o.as_reference().ok());
    read_sibling_chain(doc, first, &page_map, &named_dests, &mut visited)
}

fn read_sibling_chain(
    doc: &Document,
    mut current: Option<ObjectId>,
    page_map: &HashMap<ObjectId, u32>,
    named_dests: &HashMap<Vec<u8>, Vec<Object>>,
    visited: &mut HashSet<ObjectId>,
) -> Vec<BookmarkNode> {
    let mut nodes = Vec::new();
    while let Some(id) = current {
        if !visited.insert(id) {
            break;
        }
        let Ok(dict) = doc.get_dictionary(id) else {
            break;
        };

        let title = dict
            .get(b"Title")
            .ok()
            .and_then(|o| object_to_text(deref_obj(doc, o)))
            .unwrap_or_else(|| "Adsız Yer İmi".to_string());

        let (target_page, dest_type, dest_top, dest_zoom) =
            resolve_bookmark_destination(doc, dict, page_map, named_dests);

        let color_rgb = dict.get(b"C").ok().and_then(|o| {
            let arr = deref_array(doc, o)?;
            if arr.len() >= 3 {
                Some([
                    obj_to_f32(&arr[0])?,
                    obj_to_f32(&arr[1])?,
                    obj_to_f32(&arr[2])?,
                ])
            } else {
                None
            }
        });

        let flags = dict
            .get(b"F")
            .ok()
            .and_then(|o| deref_obj(doc, o).as_i64().ok())
            .unwrap_or(0);
        let italic = (flags & 1) != 0;
        let bold = (flags & 2) != 0;

        let count = dict
            .get(b"Count")
            .ok()
            .and_then(|o| deref_obj(doc, o).as_i64().ok())
            .unwrap_or(0);
        let expanded = count >= 0;

        let first_child = dict.get(b"First").ok().and_then(|o| o.as_reference().ok());
        let children = read_sibling_chain(doc, first_child, page_map, named_dests, visited);

        nodes.push(BookmarkNode {
            id: format!("bm-{}-{}", id.0, id.1),
            title,
            target_page,
            dest_type,
            dest_top,
            dest_zoom,
            color_rgb,
            bold,
            italic,
            expanded,
            children,
        });

        current = dict.get(b"Next").ok().and_then(|o| o.as_reference().ok());
    }
    nodes
}

fn resolve_bookmark_destination(
    doc: &Document,
    dict: &Dictionary,
    page_map: &HashMap<ObjectId, u32>,
    named_dests: &HashMap<Vec<u8>, Vec<Object>>,
) -> (Option<u32>, BookmarkDestType, Option<f32>, Option<f32>) {
    if let Ok(dest_obj) = dict.get(b"Dest") {
        return parse_dest_object(doc, dest_obj, page_map, named_dests);
    }
    if let Ok(action_obj) = dict.get(b"A") {
        if let Some(action_dict) = deref_dict(doc, action_obj) {
            let is_goto = action_dict
                .get(b"S")
                .ok()
                .and_then(|o| deref_obj(doc, o).as_name().ok())
                .is_some_and(|n| n == b"GoTo");
            if is_goto {
                if let Ok(d_obj) = action_dict.get(b"D") {
                    return parse_dest_object(doc, d_obj, page_map, named_dests);
                }
            }
        }
    }
    (None, BookmarkDestType::None, None, None)
}

fn parse_dest_object(
    doc: &Document,
    obj: &Object,
    page_map: &HashMap<ObjectId, u32>,
    named_dests: &HashMap<Vec<u8>, Vec<Object>>,
) -> (Option<u32>, BookmarkDestType, Option<f32>, Option<f32>) {
    let resolved = deref_obj(doc, obj);
    let owned_arr;
    let arr: &[Object] = match resolved {
        Object::Array(a) => a.as_slice(),
        Object::String(bytes, _) => {
            if let Some(found) = named_dests.get(bytes) {
                owned_arr = found.clone();
                owned_arr.as_slice()
            } else {
                return (None, BookmarkDestType::None, None, None);
            }
        }
        Object::Name(bytes) => {
            if let Some(found) = named_dests.get(bytes) {
                owned_arr = found.clone();
                owned_arr.as_slice()
            } else {
                return (None, BookmarkDestType::None, None, None);
            }
        }
        _ => return (None, BookmarkDestType::None, None, None),
    };

    if arr.is_empty() {
        return (None, BookmarkDestType::None, None, None);
    }

    let target_page = match &arr[0] {
        Object::Reference(pid) => page_map.get(pid).copied(),
        Object::Integer(idx) => {
            // Bazı PDF'lerde 0-tabanlı sayfa indeksi bulunur
            let p = (*idx + 1) as u32;
            if page_map.values().any(|&v| v == p) {
                Some(p)
            } else {
                None
            }
        }
        _ => None,
    };

    let mode = arr
        .get(1)
        .and_then(|o| deref_obj(doc, o).as_name().ok())
        .unwrap_or(b"Fit");

    match mode {
        b"XYZ" => (
            target_page,
            BookmarkDestType::XYZ,
            arr.get(3).and_then(obj_to_f32),
            arr.get(4).and_then(obj_to_f32),
        ),
        b"FitH" | b"FitBH" => (
            target_page,
            BookmarkDestType::FitH,
            arr.get(2).and_then(obj_to_f32),
            None,
        ),
        b"FitV" | b"FitBV" => (target_page, BookmarkDestType::FitV, None, None),
        _ => (target_page, BookmarkDestType::Fit, None, None),
    }
}

fn collect_named_dests(doc: &Document, catalog: &Dictionary) -> HashMap<Vec<u8>, Vec<Object>> {
    let mut map = HashMap::new();

    // PDF 1.1 /Catalog -> /Dests sözlüğü
    if let Ok(dests_obj) = catalog.get(b"Dests") {
        if let Some(dict) = deref_dict(doc, dests_obj) {
            for (k, v) in dict.iter() {
                if let Some(arr) = extract_dest_array(doc, v) {
                    map.insert(k.clone(), arr);
                }
            }
        }
    }

    // PDF 1.2+ /Catalog -> /Names -> /Dests ad ağacı
    if let Ok(names_obj) = catalog.get(b"Names") {
        if let Some(names_dict) = deref_dict(doc, names_obj) {
            if let Ok(dests_tree) = names_dict.get(b"Dests") {
                let mut seen = HashSet::new();
                collect_name_tree(doc, dests_tree, &mut map, &mut seen);
            }
        }
    }

    map
}

fn collect_name_tree(
    doc: &Document,
    node_obj: &Object,
    out: &mut HashMap<Vec<u8>, Vec<Object>>,
    seen: &mut HashSet<ObjectId>,
) {
    if let Ok(id) = node_obj.as_reference() {
        if !seen.insert(id) {
            return;
        }
    }
    let Some(dict) = deref_dict(doc, node_obj) else {
        return;
    };

    if let Ok(names_obj) = dict.get(b"Names") {
        if let Some(arr) = deref_array(doc, names_obj) {
            for pair in arr.as_chunks::<2>().0 {
                if let Object::String(key, _) = deref_obj(doc, &pair[0]) {
                    if let Some(dest_arr) = extract_dest_array(doc, &pair[1]) {
                        out.insert(key.clone(), dest_arr);
                    }
                }
            }
        }
    }

    if let Ok(kids_obj) = dict.get(b"Kids") {
        if let Some(kids) = deref_array(doc, kids_obj) {
            for kid in kids {
                collect_name_tree(doc, kid, out, seen);
            }
        }
    }
}

fn extract_dest_array(doc: &Document, obj: &Object) -> Option<Vec<Object>> {
    match deref_obj(doc, obj) {
        Object::Array(arr) => Some(arr.clone()),
        Object::Dictionary(d) => d
            .get(b"D")
            .ok()
            .and_then(|o| deref_array(doc, o))
            .map(|a| a.to_vec()),
        _ => None,
    }
}

/// Yer imi ağacını standart çift yönlü bağlı `/Outlines` yapısı olarak yazar (Undo destekli).
pub fn write_bookmarks(session: &mut PdfSession, roots: &[BookmarkNode]) -> Result<(), CoreError> {
    let page_map = session.doc.get_pages();
    let total_pages = page_map.len() as u32;
    validate_bookmarks(roots, total_pages)?;

    session.apply_mutation("Yer imlerini güncelle", |tx| {
        let catalog_id = tx
            .doc()
            .trailer
            .get(b"Root")
            .ok()
            .and_then(|o| o.as_reference().ok())
            .ok_or_else(|| CoreError::InvalidBookmark("Belge /Catalog nesnesi bulunamadı.".into()))?;

        if roots.is_empty() {
            let catalog_obj = tx.get_object_mut(catalog_id)?;
            let catalog_dict = catalog_obj
                .as_dict_mut()
                .map_err(|e| CoreError::InvalidBookmark(e.to_string()))?;
            catalog_dict.remove(b"Outlines");
            return Ok(());
        }

        let outlines_root_id = tx.add_object(Dictionary::new());
        let (first_id, last_id, visible_total) =
            write_bookmark_siblings(tx, roots, outlines_root_id, &page_map)?;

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

        let catalog_obj = tx.get_object_mut(catalog_id)?;
        let catalog_dict = catalog_obj
            .as_dict_mut()
            .map_err(|e| CoreError::InvalidBookmark(e.to_string()))?;
        catalog_dict.set("Outlines", Object::Reference(outlines_root_id));

        Ok(())
    })
}

fn validate_bookmarks(nodes: &[BookmarkNode], total_pages: u32) -> Result<(), CoreError> {
    for node in nodes {
        if let Some(page) = node.target_page {
            if page == 0 || page > total_pages {
                return Err(CoreError::InvalidBookmark(format!(
                    "'{}' yer imi geçersiz sayfa numarasına ({page}) işaret ediyor.",
                    node.title
                )));
            }
        }
        validate_bookmarks(&node.children, total_pages)?;
    }
    Ok(())
}

fn write_bookmark_siblings(
    tx: &mut crate::undo::DocumentTransaction<'_>,
    nodes: &[BookmarkNode],
    parent_id: ObjectId,
    page_map: &std::collections::BTreeMap<u32, ObjectId>,
) -> Result<(Option<ObjectId>, Option<ObjectId>, i64), CoreError> {
    if nodes.is_empty() {
        return Ok((None, None, 0));
    }

    let ids: Vec<ObjectId> = (0..nodes.len())
        .map(|_| tx.add_object(Dictionary::new()))
        .collect();

    let mut visible_count_here = 0i64;
    for (idx, node) in nodes.iter().enumerate() {
        let my_id = ids[idx];
        let mut dict = Dictionary::new();
        dict.set("Title", pdf_text_object(&node.title));
        dict.set("Parent", Object::Reference(parent_id));

        if idx > 0 {
            dict.set("Prev", Object::Reference(ids[idx - 1]));
        }
        if idx + 1 < ids.len() {
            dict.set("Next", Object::Reference(ids[idx + 1]));
        }

        if let Some(page_num) = node.target_page {
            if let Some(&page_id) = page_map.get(&page_num) {
                let dest = build_dest_array(page_id, node);
                if !dest.is_empty() {
                    dict.set("Dest", Object::Array(dest));
                }
            }
        }

        if let Some([r, g, b]) = node.color_rgb {
            dict.set(
                "C",
                Object::Array(vec![
                    Object::Real(r as f64),
                    Object::Real(g as f64),
                    Object::Real(b as f64),
                ]),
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

        visible_count_here += 1;
        if !node.children.is_empty() {
            let (child_first, child_last, child_visible) =
                write_bookmark_siblings(tx, &node.children, my_id, page_map)?;
            if let Some(cf) = child_first {
                dict.set("First", Object::Reference(cf));
            }
            if let Some(cl) = child_last {
                dict.set("Last", Object::Reference(cl));
            }
            let signed_count = if node.expanded {
                visible_count_here += child_visible;
                child_visible
            } else {
                -child_visible
            };
            dict.set("Count", Object::Integer(signed_count));
        }

        tx.set_object(my_id, dict);
    }

    Ok((Some(ids[0]), Some(ids[ids.len() - 1]), visible_count_here))
}

fn build_dest_array(page_id: ObjectId, node: &BookmarkNode) -> Vec<Object> {
    match node.dest_type {
        BookmarkDestType::None => Vec::new(),
        BookmarkDestType::Fit => vec![Object::Reference(page_id), Object::Name(b"Fit".to_vec())],
        BookmarkDestType::FitH => vec![
            Object::Reference(page_id),
            Object::Name(b"FitH".to_vec()),
            node.dest_top
                .map(|v| Object::Real(v as f64))
                .unwrap_or(Object::Null),
        ],
        BookmarkDestType::FitV => vec![
            Object::Reference(page_id),
            Object::Name(b"FitV".to_vec()),
            Object::Null,
        ],
        BookmarkDestType::XYZ => vec![
            Object::Reference(page_id),
            Object::Name(b"XYZ".to_vec()),
            Object::Null,
            node.dest_top
                .map(|v| Object::Real(v as f64))
                .unwrap_or(Object::Null),
            node.dest_zoom
                .map(|v| Object::Real(v as f64))
                .unwrap_or(Object::Null),
        ],
    }
}

/// Yeni bir yer imi düğümü oluşturmak için yardımcı kurucu.
pub fn new_bookmark(title: impl Into<String>, target_page: Option<u32>) -> BookmarkNode {
    BookmarkNode {
        id: format!("bm-new-{}", Uuid::new_v4()),
        title: title.into(),
        target_page,
        dest_type: if target_page.is_some() {
            BookmarkDestType::Fit
        } else {
            BookmarkDestType::None
        },
        dest_top: None,
        dest_zoom: None,
        color_rgb: None,
        bold: false,
        italic: false,
        expanded: true,
        children: Vec::new(),
    }
}

fn deref_obj<'a>(doc: &'a Document, mut obj: &'a Object) -> &'a Object {
    let mut guard = 0usize;
    while let Object::Reference(id) = obj {
        if guard > 32 {
            break;
        }
        guard += 1;
        if let Some(target) = doc.objects.get(id) {
            obj = target;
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

fn deref_array<'a>(doc: &'a Document, obj: &'a Object) -> Option<&'a [Object]> {
    match deref_obj(doc, obj) {
        Object::Array(a) => Some(a.as_slice()),
        _ => None,
    }
}
