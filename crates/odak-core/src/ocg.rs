use std::collections::{HashMap, HashSet};

use lopdf::{Dictionary, Document, Object, ObjectId};
use serde::{Deserialize, Serialize};

use crate::document::PdfSession;
use crate::error::CoreError;
use crate::pdf_string::{object_to_text, pdf_text_object};

/// CAD ve tasarım PDF'lerindeki İsteğe Bağlı İçerik Grubu (OCG) katmanı.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OcgLayer {
    pub object_id: (u32, u16),
    pub name: String,
    pub visible: bool,
    pub locked: bool,
    pub intent: Vec<String>,
    pub children: Vec<OcgLayer>,
}

#[derive(Debug, Clone)]
struct OcgInfo {
    id: ObjectId,
    name: String,
    visible: bool,
    locked: bool,
    intent: Vec<String>,
}

/// Belgenin `/OCProperties` katman ağacını, görünürlük ve kilit durumlarıyla okur.
pub fn read_ocg_layers(doc: &Document) -> Vec<OcgLayer> {
    let Ok(catalog) = doc.catalog() else {
        return Vec::new();
    };
    let Ok(oc_props_obj) = catalog.get(b"OCProperties") else {
        return Vec::new();
    };
    let Some(oc_props) = deref_dict(doc, oc_props_obj) else {
        return Vec::new();
    };

    let ocgs_arr = oc_props
        .get(b"OCGs")
        .ok()
        .and_then(|o| deref_array(doc, o))
        .unwrap_or(&[]);

    let default_dict = oc_props.get(b"D").ok().and_then(|o| deref_dict(doc, o));
    let base_on = default_dict
        .and_then(|d| d.get(b"BaseState").ok())
        .and_then(|o| deref_obj(doc, o).as_name().ok())
        .is_none_or(|name| name != b"OFF");

    let on_set = default_dict
        .and_then(|d| d.get(b"ON").ok())
        .map(|o| collect_ref_set(doc, o))
        .unwrap_or_default();
    let off_set = default_dict
        .and_then(|d| d.get(b"OFF").ok())
        .map(|o| collect_ref_set(doc, o))
        .unwrap_or_default();
    let locked_set = default_dict
        .and_then(|d| d.get(b"Locked").ok())
        .map(|o| collect_ref_set(doc, o))
        .unwrap_or_default();

    let mut info_map: HashMap<ObjectId, OcgInfo> = HashMap::new();
    let mut ordered_ids: Vec<ObjectId> = Vec::new();

    for item in ocgs_arr {
        let Ok(id) = item.as_reference() else {
            continue;
        };
        if info_map.contains_key(&id) {
            continue;
        }
        let Ok(ocg_dict) = doc.get_dictionary(id) else {
            continue;
        };
        let name = ocg_dict
            .get(b"Name")
            .ok()
            .and_then(|o| object_to_text(deref_obj(doc, o)))
            .unwrap_or_else(|| format!("Katman {}", id.0));

        let intent = match ocg_dict.get(b"Intent").ok().map(|o| deref_obj(doc, o)) {
            Some(Object::Name(n)) => vec![String::from_utf8_lossy(n).into_owned()],
            Some(Object::Array(arr)) => arr
                .iter()
                .filter_map(|x| deref_obj(doc, x).as_name().ok())
                .map(|n| String::from_utf8_lossy(n).into_owned())
                .collect(),
            _ => Vec::new(),
        };

        let visible = if base_on {
            !off_set.contains(&id)
        } else {
            on_set.contains(&id)
        };
        let locked = locked_set.contains(&id);

        ordered_ids.push(id);
        info_map.insert(
            id,
            OcgInfo {
                id,
                name,
                visible,
                locked,
                intent,
            },
        );
    }

    let mut seen_in_order = HashSet::new();
    let mut layers = if let Some(order_arr) = default_dict
        .and_then(|d| d.get(b"Order").ok())
        .and_then(|o| deref_array(doc, o))
    {
        parse_order_array(doc, order_arr, &info_map, &mut seen_in_order)
    } else {
        Vec::new()
    };

    for id in ordered_ids {
        if !seen_in_order.contains(&id) {
            if let Some(info) = info_map.get(&id) {
                layers.push(info_to_layer(info, Vec::new()));
            }
        }
    }

    layers
}

fn parse_order_array(
    doc: &Document,
    arr: &[Object],
    info_map: &HashMap<ObjectId, OcgInfo>,
    seen: &mut HashSet<ObjectId>,
) -> Vec<OcgLayer> {
    let mut result: Vec<OcgLayer> = Vec::new();
    for item in arr {
        match deref_obj(doc, item) {
            Object::Reference(_) | Object::Dictionary(_) => {
                if let Ok(id) = item.as_reference() {
                    if let Some(info) = info_map.get(&id) {
                        if seen.insert(id) {
                            result.push(info_to_layer(info, Vec::new()));
                        }
                    }
                }
            }
            Object::Array(sub) => {
                // ISO 32000-1 8.11.4.3: bir OCG'yi hemen izleyen dizi onun alt katmanlarıdır
                let child_slice = if sub
                    .first()
                    .is_some_and(|first| matches!(deref_obj(doc, first), Object::String(_, _)))
                {
                    &sub[1..]
                } else {
                    sub.as_slice()
                };
                let children = parse_order_array(doc, child_slice, info_map, seen);
                if let Some(last) = result.last_mut() {
                    last.children.extend(children);
                } else {
                    result.extend(children);
                }
            }
            _ => {}
        }
    }
    result
}

fn info_to_layer(info: &OcgInfo, children: Vec<OcgLayer>) -> OcgLayer {
    OcgLayer {
        object_id: info.id,
        name: info.name.clone(),
        visible: info.visible,
        locked: info.locked,
        intent: info.intent.clone(),
        children,
    }
}

/// Belgede yeni bir OCG grafik katmanı oluşturur ve `/OCProperties` altına kaydeder.
pub fn create_ocg_layer(
    session: &mut PdfSession,
    name: &str,
    visible: bool,
) -> Result<(u32, u16), CoreError> {
    session.apply_mutation("Yeni katman oluştur", |tx| {
        let mut ocg_dict = Dictionary::new();
        ocg_dict.set("Type", Object::Name(b"OCG".to_vec()));
        ocg_dict.set("Name", pdf_text_object(name));
        let ocg_id = tx.add_object(ocg_dict);

        let catalog_id = tx
            .doc()
            .trailer
            .get(b"Root")
            .ok()
            .and_then(|o| o.as_reference().ok())
            .ok_or_else(|| CoreError::InvalidOcg("Belge /Catalog nesnesi bulunamadı.".into()))?;

        let existing_oc_props = tx
            .get_object(catalog_id)?
            .as_dict()
            .ok()
            .and_then(|c| c.get(b"OCProperties").ok().cloned());

        let (mut oc_props, oc_props_target_id) = match existing_oc_props {
            Some(Object::Reference(pid)) => {
                let d = tx
                    .get_object(pid)?
                    .as_dict()
                    .map_err(|e| CoreError::InvalidOcg(e.to_string()))?
                    .clone();
                (d, Some(pid))
            }
            Some(Object::Dictionary(d)) => (d, None),
            _ => (Dictionary::new(), None),
        };

        let mut ocgs = match oc_props.get(b"OCGs") {
            Ok(Object::Array(a)) => a.clone(),
            Ok(Object::Reference(aid)) => tx
                .get_object(*aid)?
                .as_array()
                .map_err(|e| CoreError::InvalidOcg(e.to_string()))?
                .clone(),
            _ => Vec::new(),
        };
        ocgs.push(Object::Reference(ocg_id));
        oc_props.set("OCGs", Object::Array(ocgs));

        let (mut d_dict, d_target_id) = match oc_props.get(b"D") {
            Ok(Object::Reference(did)) => {
                let d = tx
                    .get_object(*did)?
                    .as_dict()
                    .map_err(|e| CoreError::InvalidOcg(e.to_string()))?
                    .clone();
                (d, Some(*did))
            }
            Ok(Object::Dictionary(d)) => (d.clone(), None),
            _ => {
                let mut d = Dictionary::new();
                d.set("BaseState", Object::Name(b"ON".to_vec()));
                (d, None)
            }
        };

        append_ref_to_dict_array(&mut d_dict, b"Order", ocg_id);
        if visible {
            append_ref_to_dict_array(&mut d_dict, b"ON", ocg_id);
        } else {
            append_ref_to_dict_array(&mut d_dict, b"OFF", ocg_id);
        }

        if let Some(did) = d_target_id {
            tx.set_object(did, d_dict);
        } else {
            oc_props.set("D", Object::Dictionary(d_dict));
        }

        if let Some(pid) = oc_props_target_id {
            tx.set_object(pid, oc_props);
        } else {
            let cat = tx.get_object_mut(catalog_id)?;
            let cat_dict = cat
                .as_dict_mut()
                .map_err(|e| CoreError::InvalidOcg(e.to_string()))?;
            cat_dict.set("OCProperties", Object::Dictionary(oc_props));
        }

        Ok(ocg_id)
    })
}

/// Belirtilen OCG katmanının varsayılan görünürlüğünü açar veya kapatır.
pub fn set_layer_visibility(
    session: &mut PdfSession,
    ocg_id: (u32, u16),
    visible: bool,
) -> Result<(), CoreError> {
    validate_ocg_exists(&session.doc, ocg_id)?;
    let label = if visible {
        "Katmanı görünür yap"
    } else {
        "Katmanı gizle"
    };

    session.apply_mutation(label, |tx| {
        mutate_oc_default_dict(tx, |d_dict| {
            remove_ref_from_dict_array(d_dict, b"ON", ocg_id);
            remove_ref_from_dict_array(d_dict, b"OFF", ocg_id);
            if visible {
                append_ref_to_dict_array(d_dict, b"ON", ocg_id);
            } else {
                append_ref_to_dict_array(d_dict, b"OFF", ocg_id);
            }
        })
    })
}

/// Belirtilen OCG katmanını kilitler veya kilidini açar (`/D -> /Locked`).
pub fn set_layer_locked(
    session: &mut PdfSession,
    ocg_id: (u32, u16),
    locked: bool,
) -> Result<(), CoreError> {
    validate_ocg_exists(&session.doc, ocg_id)?;
    let label = if locked {
        "Katmanı kilitle"
    } else {
        "Katman kilidini aç"
    };

    session.apply_mutation(label, |tx| {
        mutate_oc_default_dict(tx, |d_dict| {
            remove_ref_from_dict_array(d_dict, b"Locked", ocg_id);
            if locked {
                append_ref_to_dict_array(d_dict, b"Locked", ocg_id);
            }
        })
    })
}

/// Kaynak katmanları hedef katmana birleştirir: sayfa/XObject `/Properties` eşlemelerini yeniden bağlar
/// ve birleştirilen kaynak katmanları `/OCProperties` ağacından kaldırır.
pub fn merge_layers(
    session: &mut PdfSession,
    source_ocg_ids: &[(u32, u16)],
    target_ocg_id: (u32, u16),
) -> Result<(), CoreError> {
    validate_ocg_exists(&session.doc, target_ocg_id)?;
    let mut source_set: HashSet<ObjectId> = source_ocg_ids.iter().copied().collect();
    source_set.remove(&target_ocg_id);
    if source_set.is_empty() {
        return Err(CoreError::InvalidOcg(
            "Birleştirmek için hedef katmandan farklı en az bir kaynak katman seçin.".into(),
        ));
    }
    for &src_id in &source_set {
        validate_ocg_exists(&session.doc, src_id)?;
    }

    session.apply_mutation("Katmanları birleştir", |tx| {
        // 1. Sayfa ve Form XObject kaynaklarındaki /Resources -> /Properties eşlemelerini hedef katmana yönlendir
        let page_ids: Vec<ObjectId> = tx.doc().get_pages().into_values().collect();
        let mut resource_dict_ids: Vec<ObjectId> = Vec::new();
        let mut inline_owner_ids: Vec<ObjectId> = Vec::new();
        let mut visited_xobjects = HashSet::new();
        let mut xobject_queue = Vec::new();

        for page_id in page_ids {
            collect_resources_and_xobjects(
                tx.doc(),
                page_id,
                &mut resource_dict_ids,
                &mut inline_owner_ids,
                &mut xobject_queue,
                &mut visited_xobjects,
            );
        }

        while let Some(xobj_id) = xobject_queue.pop() {
            collect_resources_and_xobjects(
                tx.doc(),
                xobj_id,
                &mut resource_dict_ids,
                &mut inline_owner_ids,
                &mut xobject_queue,
                &mut visited_xobjects,
            );
        }

        // Dolaylı /Resources sözlüklerini güncelle
        for res_id in resource_dict_ids {
            let prop_ref = tx
                .doc()
                .get_dictionary(res_id)
                .ok()
                .and_then(|d| d.get(b"Properties").ok().cloned());
            match prop_ref {
                Some(Object::Reference(prop_id)) => {
                    if let Ok(Object::Dictionary(prop_dict)) = tx.get_object_mut(prop_id) {
                        remap_properties_dict(prop_dict, &source_set, target_ocg_id);
                    }
                }
                Some(Object::Dictionary(_)) => {
                    if let Ok(Object::Dictionary(res_dict)) = tx.get_object_mut(res_id) {
                        if let Ok(Object::Dictionary(prop_dict)) = res_dict.get_mut(b"Properties") {
                            remap_properties_dict(prop_dict, &source_set, target_ocg_id);
                        }
                    }
                }
                _ => {}
            }
        }

        // Sayfa veya Form XObject içindeki satır içi /Resources sözlüklerini güncelle
        for owner_id in inline_owner_ids {
            let prop_ref = tx
                .doc()
                .get_dictionary(owner_id)
                .ok()
                .and_then(|d| d.get(b"Resources").ok())
                .and_then(|r| match r {
                    Object::Dictionary(rd) => rd.get(b"Properties").ok().cloned(),
                    _ => None,
                });
            match prop_ref {
                Some(Object::Reference(prop_id)) => {
                    if let Ok(Object::Dictionary(prop_dict)) = tx.get_object_mut(prop_id) {
                        remap_properties_dict(prop_dict, &source_set, target_ocg_id);
                    }
                }
                Some(Object::Dictionary(_)) => {
                    if let Ok(owner_obj) = tx.get_object_mut(owner_id) {
                        if let Ok(owner_dict) = owner_obj.as_dict_mut() {
                            if let Ok(Object::Dictionary(res_dict)) = owner_dict.get_mut(b"Resources") {
                                if let Ok(Object::Dictionary(prop_dict)) =
                                    res_dict.get_mut(b"Properties")
                                {
                                    remap_properties_dict(prop_dict, &source_set, target_ocg_id);
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
        }

        // 2. /OCProperties içerisinden birleştirilen kaynak katmanları temizle
        let catalog_id = tx
            .doc()
            .trailer
            .get(b"Root")
            .ok()
            .and_then(|o| o.as_reference().ok())
            .ok_or_else(|| CoreError::InvalidOcg("Belge /Catalog nesnesi bulunamadı.".into()))?;

        let oc_props_ref = tx
            .get_object(catalog_id)?
            .as_dict()
            .ok()
            .and_then(|c| c.get(b"OCProperties").ok().cloned());

        let (mut oc_props, oc_props_id) = match oc_props_ref {
            Some(Object::Reference(pid)) => (
                tx.get_object(pid)?
                    .as_dict()
                    .map_err(|e| CoreError::InvalidOcg(e.to_string()))?
                    .clone(),
                Some(pid),
            ),
            Some(Object::Dictionary(d)) => (d, None),
            _ => return Err(CoreError::InvalidOcg("/OCProperties bulunamadı.".into())),
        };

        if let Ok(Object::Array(ocgs)) = oc_props.get_mut(b"OCGs") {
            ocgs.retain(|o| {
                o.as_reference()
                    .map(|id| !source_set.contains(&id))
                    .unwrap_or(true)
            });
        }

        let d_ref = oc_props.get(b"D").ok().cloned();
        match d_ref {
            Some(Object::Reference(did)) => {
                if let Ok(Object::Dictionary(d_dict)) = tx.get_object_mut(did) {
                    prune_sources_from_default_dict(d_dict, &source_set);
                }
            }
            Some(Object::Dictionary(_)) => {
                if let Ok(Object::Dictionary(d_dict)) = oc_props.get_mut(b"D") {
                    prune_sources_from_default_dict(d_dict, &source_set);
                }
            }
            _ => {}
        }

        if let Some(pid) = oc_props_id {
            tx.set_object(pid, oc_props);
        } else {
            let cat = tx.get_object_mut(catalog_id)?;
            cat.as_dict_mut()
                .map_err(|e| CoreError::InvalidOcg(e.to_string()))?
                .set("OCProperties", Object::Dictionary(oc_props));
        }

        for src_id in source_set {
            tx.remove_object(src_id);
        }

        Ok(())
    })
}

fn collect_resources_and_xobjects(
    doc: &Document,
    owner_id: ObjectId,
    resource_dict_ids: &mut Vec<ObjectId>,
    inline_owner_ids: &mut Vec<ObjectId>,
    xobject_queue: &mut Vec<ObjectId>,
    visited_xobjects: &mut HashSet<ObjectId>,
) {
    let mut cur = Some(owner_id);
    let mut found = None;
    for _ in 0..16 {
        let Some(cid) = cur else {
            break;
        };
        let Ok(cdict) = doc.get_dictionary(cid) else {
            break;
        };
        if let Ok(res_obj) = cdict.get(b"Resources") {
            found = Some((cid, res_obj));
            break;
        }
        cur = cdict.get(b"Parent").ok().and_then(|o| o.as_reference().ok());
    }
    let Some((holder_id, res_obj)) = found else {
        return;
    };
    let res_dict = match res_obj {
        Object::Reference(rid) => {
            if !resource_dict_ids.contains(rid) {
                resource_dict_ids.push(*rid);
            }
            match doc.get_dictionary(*rid) {
                Ok(d) => d,
                Err(_) => return,
            }
        }
        Object::Dictionary(d) => {
            if !inline_owner_ids.contains(&holder_id) {
                inline_owner_ids.push(holder_id);
            }
            d
        }
        _ => return,
    };

    if let Ok(xobj_entry) = res_dict.get(b"XObject") {
        if let Some(xobj_dict) = deref_dict(doc, xobj_entry) {
            for (_, v) in xobj_dict.iter() {
                if let Ok(xid) = v.as_reference() {
                    if visited_xobjects.insert(xid) {
                        xobject_queue.push(xid);
                    }
                }
            }
        }
    }
}

fn remap_properties_dict(
    prop_dict: &mut Dictionary,
    sources: &HashSet<ObjectId>,
    target: ObjectId,
) {
    let keys: Vec<Vec<u8>> = prop_dict.iter().map(|(k, _)| k.clone()).collect();
    for key in keys {
        if let Ok(Object::Reference(id)) = prop_dict.get(&key) {
            if sources.contains(id) {
                prop_dict.set(key, Object::Reference(target));
            }
        }
    }
}

fn prune_sources_from_default_dict(d_dict: &mut Dictionary, sources: &HashSet<ObjectId>) {
    for key in [b"ON".as_slice(), b"OFF".as_slice(), b"Locked".as_slice()] {
        if let Ok(Object::Array(arr)) = d_dict.get_mut(key) {
            arr.retain(|o| {
                o.as_reference()
                    .map(|id| !sources.contains(&id))
                    .unwrap_or(true)
            });
        }
    }
    if let Ok(Object::Array(order)) = d_dict.get_mut(b"Order") {
        prune_order_array(order, sources);
    }
}

fn prune_order_array(arr: &mut Vec<Object>, sources: &HashSet<ObjectId>) {
    let mut i = 0;
    while i < arr.len() {
        let remove_self = match &arr[i] {
            Object::Reference(id) => sources.contains(id),
            _ => false,
        };
        if remove_self {
            arr.remove(i);
            continue;
        }
        if let Object::Array(sub) = &mut arr[i] {
            prune_order_array(sub, sources);
            if sub.is_empty() {
                arr.remove(i);
                continue;
            }
        }
        i += 1;
    }
}

fn validate_ocg_exists(doc: &Document, ocg_id: ObjectId) -> Result<(), CoreError> {
    let layers = read_ocg_layers(doc);
    fn contains_layer(layers: &[OcgLayer], target: ObjectId) -> bool {
        layers
            .iter()
            .any(|l| l.object_id == target || contains_layer(&l.children, target))
    }
    if contains_layer(&layers, ocg_id) {
        Ok(())
    } else {
        Err(CoreError::InvalidOcg(format!(
            "Katman ({} {}) belgede bulunamadı.",
            ocg_id.0, ocg_id.1
        )))
    }
}

fn mutate_oc_default_dict<F>(
    tx: &mut crate::undo::DocumentTransaction<'_>,
    f: F,
) -> Result<(), CoreError>
where
    F: FnOnce(&mut Dictionary),
{
    let catalog_id = tx
        .doc()
        .trailer
        .get(b"Root")
        .ok()
        .and_then(|o| o.as_reference().ok())
        .ok_or_else(|| CoreError::InvalidOcg("Belge /Catalog nesnesi bulunamadı.".into()))?;

    let oc_props_ref = tx
        .get_object(catalog_id)?
        .as_dict()
        .ok()
        .and_then(|c| c.get(b"OCProperties").ok().cloned())
        .ok_or_else(|| CoreError::InvalidOcg("Belgede katman (/OCProperties) bulunamadı.".into()))?;

    let (mut oc_props, oc_props_id) = match oc_props_ref {
        Object::Reference(pid) => (
            tx.get_object(pid)?
                .as_dict()
                .map_err(|e| CoreError::InvalidOcg(e.to_string()))?
                .clone(),
            Some(pid),
        ),
        Object::Dictionary(d) => (d, None),
        _ => return Err(CoreError::InvalidOcg("/OCProperties geçersiz.".into())),
    };

    let (mut d_dict, d_id) = match oc_props.get(b"D") {
        Ok(Object::Reference(did)) => (
            tx.get_object(*did)?
                .as_dict()
                .map_err(|e| CoreError::InvalidOcg(e.to_string()))?
                .clone(),
            Some(*did),
        ),
        Ok(Object::Dictionary(d)) => (d.clone(), None),
        _ => {
            let mut d = Dictionary::new();
            d.set("BaseState", Object::Name(b"ON".to_vec()));
            (d, None)
        }
    };

    f(&mut d_dict);

    if let Some(did) = d_id {
        tx.set_object(did, d_dict);
    } else {
        oc_props.set("D", Object::Dictionary(d_dict));
        if let Some(pid) = oc_props_id {
            tx.set_object(pid, oc_props);
        } else {
            let cat = tx.get_object_mut(catalog_id)?;
            cat.as_dict_mut()
                .map_err(|e| CoreError::InvalidOcg(e.to_string()))?
                .set("OCProperties", Object::Dictionary(oc_props));
        }
    }

    Ok(())
}

fn append_ref_to_dict_array(dict: &mut Dictionary, key: &[u8], id: ObjectId) {
    let mut arr = match dict.get(key) {
        Ok(Object::Array(a)) => a.clone(),
        _ => Vec::new(),
    };
    if !arr
        .iter()
        .any(|o| o.as_reference().ok().is_some_and(|r| r == id))
    {
        arr.push(Object::Reference(id));
    }
    dict.set(key, Object::Array(arr));
}

fn remove_ref_from_dict_array(dict: &mut Dictionary, key: &[u8], id: ObjectId) {
    if let Ok(Object::Array(arr)) = dict.get_mut(key) {
        arr.retain(|o| o.as_reference().ok() != Some(id));
    }
}

fn collect_ref_set(doc: &Document, obj: &Object) -> HashSet<ObjectId> {
    let mut set = HashSet::new();
    if let Some(arr) = deref_array(doc, obj) {
        for item in arr {
            if let Ok(id) = item.as_reference() {
                set.insert(id);
            }
        }
    }
    set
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
