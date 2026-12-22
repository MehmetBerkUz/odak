use std::collections::BTreeSet;

use lopdf::{Dictionary, Document, Object, ObjectId, Stream};

use crate::error::OptimizePreflightError;

/// `1-3, 5` gibi sayfa aralığı dizgesini 1-tabanlı sıralı sayfa numaralarına ayrıştırır.
pub(crate) fn parse_page_range(
    spec: Option<&str>,
    total_pages: u32,
) -> Result<Vec<u32>, OptimizePreflightError> {
    if total_pages == 0 {
        return Ok(Vec::new());
    }
    let Some(raw) = spec.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok((1..=total_pages).collect());
    };

    let mut set = BTreeSet::new();
    for part in raw.split(',') {
        let piece = part.trim();
        if piece.is_empty() {
            continue;
        }
        if let Some((a, b)) = piece.split_once('-') {
            let start: u32 = a.trim().parse().map_err(|_| {
                OptimizePreflightError::InvalidInput(format!("Geçersiz sayfa aralığı: {piece}"))
            })?;
            let end: u32 = b.trim().parse().map_err(|_| {
                OptimizePreflightError::InvalidInput(format!("Geçersiz sayfa aralığı: {piece}"))
            })?;
            if start == 0 || end == 0 || start > end || end > total_pages {
                return Err(OptimizePreflightError::InvalidInput(format!(
                    "Sayfa aralığı belge sınırları dışında (1..={total_pages}): {piece}"
                )));
            }
            for p in start..=end {
                set.insert(p);
            }
        } else {
            let p: u32 = piece.parse().map_err(|_| {
                OptimizePreflightError::InvalidInput(format!("Geçersiz sayfa numarası: {piece}"))
            })?;
            if p == 0 || p > total_pages {
                return Err(OptimizePreflightError::InvalidInput(format!(
                    "Sayfa numarası belge sınırları dışında (1..={total_pages}): {p}"
                )));
            }
            set.insert(p);
        }
    }

    if set.is_empty() {
        return Err(OptimizePreflightError::InvalidInput(
            "En az bir geçerli sayfa seçilmelidir.".into(),
        ));
    }
    Ok(set.into_iter().collect())
}

pub(crate) fn obj_to_f64(obj: &Object) -> Option<f64> {
    match obj {
        Object::Real(v) => Some(*v),
        Object::Integer(v) => Some(*v as f64),
        _ => None,
    }
}

pub(crate) fn normalize_rect(rect: [f64; 4]) -> [f64; 4] {
    [
        rect[0].min(rect[2]),
        rect[1].min(rect[3]),
        rect[0].max(rect[2]),
        rect[1].max(rect[3]),
    ]
}

pub(crate) fn resolve_rect(doc: &Document, obj: &Object) -> Option<[f64; 4]> {
    let resolved = resolve_obj(doc, obj).ok()?;
    let arr = resolved.as_array().ok()?;
    if arr.len() < 4 {
        return None;
    }
    Some([
        obj_to_f64(&arr[0])?,
        obj_to_f64(&arr[1])?,
        obj_to_f64(&arr[2])?,
        obj_to_f64(&arr[3])?,
    ])
}

pub(crate) fn resolve_matrix(doc: &Document, obj: &Object) -> [f64; 6] {
    let Ok(resolved) = resolve_obj(doc, obj) else {
        return [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    };
    let Ok(arr) = resolved.as_array() else {
        return [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    };
    if arr.len() < 6 {
        return [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    }
    [
        obj_to_f64(&arr[0]).unwrap_or(1.0),
        obj_to_f64(&arr[1]).unwrap_or(0.0),
        obj_to_f64(&arr[2]).unwrap_or(0.0),
        obj_to_f64(&arr[3]).unwrap_or(1.0),
        obj_to_f64(&arr[4]).unwrap_or(0.0),
        obj_to_f64(&arr[5]).unwrap_or(0.0),
    ]
}

/// PDF dönüşüm matrisi çarpımı: `local * parent` (satır vektörü `[x y 1] * local * parent`).
pub(crate) fn mul_matrix(local: [f64; 6], parent: [f64; 6]) -> [f64; 6] {
    [
        local[0] * parent[0] + local[1] * parent[2],
        local[0] * parent[1] + local[1] * parent[3],
        local[2] * parent[0] + local[3] * parent[2],
        local[2] * parent[1] + local[3] * parent[3],
        local[4] * parent[0] + local[5] * parent[2] + parent[4],
        local[4] * parent[1] + local[5] * parent[3] + parent[5],
    ]
}

pub(crate) fn transform_point(m: [f64; 6], x: f64, y: f64) -> [f64; 2] {
    [m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]]
}

pub(crate) fn resolve_obj<'a>(
    doc: &'a Document,
    obj: &'a Object,
) -> Result<&'a Object, OptimizePreflightError> {
    let mut cur = obj;
    for _ in 0..8 {
        match cur {
            Object::Reference(id) => {
                cur = doc
                    .objects
                    .get(id)
                    .ok_or_else(|| lopdf::Error::ObjectNotFound(*id))?;
            }
            _ => return Ok(cur),
        }
    }
    Ok(cur)
}

pub(crate) fn resolve_dict<'a>(
    doc: &'a Document,
    obj: &'a Object,
) -> Result<&'a Dictionary, OptimizePreflightError> {
    let r = resolve_obj(doc, obj)?;
    match r {
        Object::Dictionary(d) => Ok(d),
        Object::Stream(s) => Ok(&s.dict),
        _ => Err(OptimizePreflightError::InvalidInput(
            "Beklenen sözlük (Dictionary) nesnesi bulunamadı.".into(),
        )),
    }
}

pub(crate) fn decode_stream_bytes(stream: &Stream) -> Result<Vec<u8>, OptimizePreflightError> {
    if stream.dict.has(b"Filter") {
        stream
            .decompressed_content()
            .or_else(|_| Ok(stream.content.clone()))
    } else {
        Ok(stream.content.clone())
    }
}

pub(crate) fn flate_compress(bytes: &[u8]) -> Result<Vec<u8>, OptimizePreflightError> {
    use flate2::write::ZlibEncoder;
    use flate2::Compression;
    use std::io::Write;
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(bytes)?;
    Ok(encoder.finish()?)
}

pub(crate) fn resolve_page_resources(doc: &Document, page_id: ObjectId) -> Option<Dictionary> {
    let mut cur_id = Some(page_id);
    for _ in 0..16 {
        let id = cur_id?;
        let Ok(page_dict) = doc.get_dictionary(id) else {
            return None;
        };
        if let Ok(res_obj) = page_dict.get(b"Resources") {
            if let Ok(res_dict) = resolve_dict(doc, res_obj) {
                return Some(res_dict.clone());
            }
        }
        cur_id = page_dict.get(b"Parent").and_then(|o| o.as_reference()).ok();
    }
    None
}

pub(crate) fn catalog_id(doc: &Document) -> Result<ObjectId, OptimizePreflightError> {
    doc.trailer
        .get(b"Root")
        .and_then(|o| o.as_reference())
        .map_err(OptimizePreflightError::from)
}
