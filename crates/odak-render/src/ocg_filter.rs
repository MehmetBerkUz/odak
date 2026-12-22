use std::collections::{HashMap, HashSet};

use lopdf::content::{Content, Operation};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream};
use odak_core::read_ocg_layers;

use crate::error::RenderError;

/// Belgedeki görünürlüğü kapalı (`visible == false`) tüm OCG katman kimliklerini döndürür.
pub fn hidden_ocg_ids(doc: &Document) -> HashSet<ObjectId> {
    let mut hidden = HashSet::new();
    fn walk(layers: &[odak_core::OcgLayer], out: &mut HashSet<ObjectId>, parent_visible: bool) {
        for layer in layers {
            let eff_visible = parent_visible && layer.visible;
            if !eff_visible {
                out.insert(layer.object_id);
            }
            walk(&layer.children, out, eff_visible);
        }
    }
    let layers = read_ocg_layers(doc);
    walk(&layers, &mut hidden, true);
    hidden
}

/// Gizli OCG katmanlarının `/OC /PropName BDC ... EMC` içerik bloklarını geçici çizim kopyasından
/// temizleyerek her çizim motorunda (PDFium ve Hayro) tutarlı katman görünürlüğü sağlar.
pub fn build_ocg_filtered_pdf_bytes(doc: &Document) -> Result<Vec<u8>, RenderError> {
    let hidden = hidden_ocg_ids(doc);
    if hidden.is_empty() {
        let mut clone = doc.clone();
        let mut out = Vec::new();
        clone
            .save_to(&mut out)
            .map_err(|e| RenderError::PdfLoad(e.to_string()))?;
        return Ok(out);
    }

    let mut filtered = doc.clone();
    let page_ids: Vec<ObjectId> = filtered.get_pages().into_values().collect();
    let mut processed_xobjects = HashSet::new();

    for page_id in page_ids {
        let prop_map = collect_page_ocg_properties(&filtered, page_id);
        let hidden_props: HashSet<Vec<u8>> = prop_map
            .iter()
            .filter_map(|(name, oid)| {
                if hidden.contains(oid) {
                    Some(name.clone())
                } else {
                    None
                }
            })
            .collect();

        if !hidden_props.is_empty() {
            if let Ok(raw_content) = filtered.get_page_content_with_limit(page_id, 64 * 1024 * 1024) {
                if let Ok(content) = Content::decode(&raw_content) {
                    let stripped = strip_hidden_ocg_ops(&content.operations, &hidden_props);
                    if let Ok(new_bytes) = (Content {
                        operations: stripped,
                    })
                    .encode()
                    {
                        let stream_id = filtered.add_object(Stream::new(Dictionary::new(), new_bytes));
                        if let Ok(Object::Dictionary(page_dict)) =
                            filtered.get_object_mut(page_id)
                        {
                            page_dict.set("Contents", Object::Reference(stream_id));
                        }
                    }
                }
            }
        }

        // Form XObject'ler içindeki gizli /OC bloklarını da süz
        let xobj_ids = collect_xobject_ids(&filtered, page_id);
        for xid in xobj_ids {
            if !processed_xobjects.insert(xid) {
                continue;
            }
            let x_prop_map = collect_page_ocg_properties(&filtered, xid);
            let mut x_hidden = hidden_props.clone();
            for (name, oid) in x_prop_map {
                if hidden.contains(&oid) {
                    x_hidden.insert(name);
                }
            }
            if x_hidden.is_empty() {
                continue;
            }
            if let Ok(Object::Stream(stream)) = filtered.get_object(xid).cloned() {
                if let Ok(raw) = stream.decompressed_content() {
                    if let Ok(content) = Content::decode(&raw) {
                        let stripped = strip_hidden_ocg_ops(&content.operations, &x_hidden);
                        if let Ok(new_bytes) = (Content {
                            operations: stripped,
                        })
                        .encode()
                        {
                            if let Ok(Object::Stream(s_mut)) = filtered.get_object_mut(xid) {
                                s_mut.set_plain_content(new_bytes);
                            }
                        }
                    }
                }
            }
        }
    }

    let mut out = Vec::new();
    filtered
        .save_to(&mut out)
        .map_err(|e| RenderError::PdfLoad(e.to_string()))?;
    Ok(out)
}

fn strip_hidden_ocg_ops(ops: &[Operation], hidden_props: &HashSet<Vec<u8>>) -> Vec<Operation> {
    let mut out = Vec::with_capacity(ops.len());
    // Her işaretli içerik açılışı (BMC/BDC) için gizli olup olmadığını yığında izle
    let mut mc_stack: Vec<bool> = Vec::new();
    let mut hidden_depth = 0usize;

    for op in ops {
        match op.operator.as_str() {
            "BMC" => {
                mc_stack.push(false);
                if hidden_depth == 0 {
                    out.push(op.clone());
                }
            }
            "BDC" => {
                let is_hidden = is_hidden_oc_bdc(op, hidden_props);
                mc_stack.push(is_hidden);
                if is_hidden {
                    hidden_depth += 1;
                } else if hidden_depth == 0 {
                    out.push(op.clone());
                }
            }
            "EMC" => {
                let was_hidden = mc_stack.pop().unwrap_or(false);
                if was_hidden {
                    hidden_depth = hidden_depth.saturating_sub(1);
                } else if hidden_depth == 0 {
                    out.push(op.clone());
                }
            }
            _ => {
                if hidden_depth == 0 {
                    out.push(op.clone());
                }
            }
        }
    }
    out
}

fn is_hidden_oc_bdc(op: &Operation, hidden_props: &HashSet<Vec<u8>>) -> bool {
    if op.operands.len() < 2 {
        return false;
    }
    let Ok(tag) = op.operands[0].as_name() else {
        return false;
    };
    if tag != b"OC" {
        return false;
    }
    let Ok(prop_name) = op.operands[1].as_name() else {
        return false;
    };
    hidden_props.contains(prop_name)
}

fn resolve_owner_resources(doc: &Document, owner_id: ObjectId) -> Option<&Dictionary> {
    let mut cur = Some(owner_id);
    for _ in 0..16 {
        let id = cur?;
        let dict = doc.get_dictionary(id).ok()?;
        if let Ok(res_obj) = dict.get(b"Resources") {
            if let Some(res_dict) = deref_dict(doc, res_obj) {
                return Some(res_dict);
            }
        }
        cur = dict.get(b"Parent").ok().and_then(|o| o.as_reference().ok());
    }
    None
}

fn collect_page_ocg_properties(doc: &Document, owner_id: ObjectId) -> HashMap<Vec<u8>, ObjectId> {
    let mut map = HashMap::new();
    let Some(res_dict) = resolve_owner_resources(doc, owner_id) else {
        return map;
    };
    let Ok(props_obj) = res_dict.get(b"Properties") else {
        return map;
    };
    let Some(props_dict) = deref_dict(doc, props_obj) else {
        return map;
    };
    for (k, v) in props_dict.iter() {
        if let Ok(oid) = v.as_reference() {
            if let Ok(d) = doc.get_dictionary(oid) {
                if d.get(b"Type").and_then(|o| o.as_name()).ok() == Some(b"OCMD") {
                    if let Ok(ocg_id) = d.get(b"OCGs").and_then(|o| o.as_reference()) {
                        map.insert(k.clone(), ocg_id);
                        continue;
                    }
                    if let Ok(arr) = d.get(b"OCGs").and_then(|o| o.as_array()) {
                        if let Some(ocg_id) = arr.first().and_then(|o| o.as_reference().ok()) {
                            map.insert(k.clone(), ocg_id);
                            continue;
                        }
                    }
                }
            }
            map.insert(k.clone(), oid);
        }
    }
    map
}

fn collect_xobject_ids(doc: &Document, owner_id: ObjectId) -> Vec<ObjectId> {
    let mut ids = Vec::new();
    let Some(res_dict) = resolve_owner_resources(doc, owner_id) else {
        return ids;
    };
    let Ok(xobj_entry) = res_dict.get(b"XObject") else {
        return ids;
    };
    let Some(xobj_dict) = deref_dict(doc, xobj_entry) else {
        return ids;
    };
    for (_, v) in xobj_dict.iter() {
        if let Ok(id) = v.as_reference() {
            ids.push(id);
        }
    }
    ids
}

fn deref_dict<'a>(doc: &'a Document, mut obj: &'a Object) -> Option<&'a Dictionary> {
    for _ in 0..32 {
        match obj {
            Object::Dictionary(d) => return Some(d),
            Object::Reference(id) => {
                obj = doc.objects.get(id)?;
            }
            _ => return None,
        }
    }
    None
}
