use lopdf::content::Operation;
use lopdf::{Dictionary, Object, ObjectId};
use odak_core::{CoreError, DocumentTransaction, PdfSession};
use serde::{Deserialize, Serialize};

use crate::cloner::{decode_page_ops_in_tx, flatten_pages_tree_in_tx, write_page_ops_in_tx};
use crate::error::PagesError;

/// Standart veya özel sayfa boyutu tanımı (PDF noktası, 1 pt = 1/72 inç).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum StandardPageSize {
    A4,
    A3,
    A5,
    Letter,
    Legal,
    MatchCurrent,
    Custom { width_pt: f32, height_pt: f32 },
}

/// Hedef sayfa yönü.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[derive(Default)]
pub enum PageOrientation {
    Portrait,
    Landscape,
    #[default]
    Preserve,
}


impl StandardPageSize {
    /// Geçerli sayfa boyutlarına ve yön seçimine göre `(genişlik_pt, yükseklik_pt)` değerlerini hesaplar.
    pub fn resolve_dimensions(
        &self,
        current_w: f32,
        current_h: f32,
        orientation: PageOrientation,
    ) -> (f32, f32) {
        let (base_w, base_h) = match *self {
            Self::A4 => (595.28, 841.89),
            Self::A3 => (841.89, 1190.55),
            Self::A5 => (419.53, 595.28),
            Self::Letter => (612.0, 792.0),
            Self::Legal => (612.0, 1008.0),
            Self::MatchCurrent => (current_w.max(36.0), current_h.max(36.0)),
            Self::Custom {
                width_pt,
                height_pt,
            } => (width_pt.max(36.0), height_pt.max(36.0)),
        };

        if matches!(self, Self::MatchCurrent) && orientation == PageOrientation::Preserve {
            return (base_w, base_h);
        }

        let min_d = base_w.min(base_h);
        let max_d = base_w.max(base_h);
        match orientation {
            PageOrientation::Portrait => (min_d, max_d),
            PageOrientation::Landscape => (max_d, min_d),
            PageOrientation::Preserve => {
                if current_w > current_h {
                    (max_d, min_d)
                } else {
                    (min_d, max_d)
                }
            }
        }
    }
}

/// Sayfa aralığı süzgeci (sayfa kırpma, boyutlandırma ve Bates için).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[derive(Default)]
pub enum PageRangeFilter {
    #[default]
    All,
    Even,
    Odd,
    Range { start: u32, end: u32 },
    Specific { pages: Vec<u32> },
}


impl PageRangeFilter {
    pub fn matches(&self, page_num: u32) -> bool {
        match self {
            Self::All => true,
            Self::Even => page_num.is_multiple_of(2),
            Self::Odd => page_num % 2 == 1,
            Self::Range { start, end } => page_num >= *start && page_num <= *end,
            Self::Specific { pages } => pages.contains(&page_num),
        }
    }
}

/// Sayfa kırpma ölçütü (kenar boşluklarından kırpma veya doğrudan PDF kutusu).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum CropSpec {
    Margins {
        top_pt: f32,
        bottom_pt: f32,
        left_pt: f32,
        right_pt: f32,
    },
    ExplicitBox {
        box_pt: [f32; 4],
    },
}

/// Seçilen sayfalara kenar boşluğu kırpması uygular (`/CropBox` ve isteğe bağlı `/MediaBox`).
pub fn crop_pages(
    session: &mut PdfSession,
    spec: &CropSpec,
    range: &PageRangeFilter,
    update_media_box: bool,
) -> Result<u32, PagesError> {
    let geoms = session.all_page_geometries();
    let mut targets: Vec<(ObjectId, [f32; 4])> = Vec::new();

    for geom in &geoms {
        if !range.matches(geom.page_number) {
            continue;
        }
        let pid = session.page_object_id(geom.page_number)?;
        let new_box = match *spec {
            CropSpec::Margins {
                top_pt,
                bottom_pt,
                left_pt,
                right_pt,
            } => {
                let base = geom.crop_box;
                let x0 = base[0] + left_pt.max(0.0);
                let y0 = base[1] + bottom_pt.max(0.0);
                let x1 = base[2] - right_pt.max(0.0);
                let y1 = base[3] - top_pt.max(0.0);
                clamp_crop_box([x0, y0, x1, y1], geom.media_box, update_media_box)?
            }
            CropSpec::ExplicitBox { box_pt } => {
                clamp_crop_box(box_pt, geom.media_box, update_media_box)?
            }
        };
        targets.push((pid, new_box));
    }

    if targets.is_empty() {
        return Err(PagesError::InvalidRange(
            "Kırpma uygulanacak sayfa bulunamadı.".into(),
        ));
    }

    let affected = targets.len() as u32;
    session.apply_mutation_with::<_, _, PagesError>("Sayfaları kırp", |tx| {
        flatten_pages_tree_in_tx(tx)?;
        for (pid, crop) in &targets {
            let mut dict = tx
                .doc()
                .get_dictionary(*pid)
                .map_err(CoreError::from)?
                .clone();
            let arr = Object::Array(crop.iter().map(|&v| Object::Real(v as f64)).collect());
            dict.set("CropBox", arr.clone());
            if update_media_box {
                dict.set("MediaBox", arr.clone());
                if dict.has(b"TrimBox") {
                    dict.set("TrimBox", arr);
                }
            }
            tx.set_object(*pid, dict);
        }
        Ok(())
    })?;

    Ok(affected)
}

fn clamp_crop_box(
    raw: [f32; 4],
    media_box: [f32; 4],
    allow_outside_media: bool,
) -> Result<[f32; 4], PagesError> {
    let mut x0 = raw[0].min(raw[2]);
    let mut x1 = raw[0].max(raw[2]);
    let mut y0 = raw[1].min(raw[3]);
    let mut y1 = raw[1].max(raw[3]);

    if !allow_outside_media {
        let mx0 = media_box[0].min(media_box[2]);
        let mx1 = media_box[0].max(media_box[2]);
        let my0 = media_box[1].min(media_box[3]);
        let my1 = media_box[1].max(media_box[3]);
        x0 = x0.clamp(mx0, mx1);
        x1 = x1.clamp(mx0, mx1);
        y0 = y0.clamp(my0, my1);
        y1 = y1.clamp(my0, my1);
    }

    if (x1 - x0) < 36.0 || (y1 - y0) < 36.0 {
        return Err(PagesError::InvalidRange(
            "Kırpılan sayfa alanı en az 36 x 36 pt olmalıdır.".into(),
        ));
    }
    Ok([x0, y0, x1, y1])
}

/// Karışık boyutlu sayfaları tekdüze standart/özel sayfa boyutuna getirir ve
/// `scale_content == true` ise içerik akışları ile açıklama koordinatlarını orantılı ölçekler.
pub fn resize_pages(
    session: &mut PdfSession,
    target_size: StandardPageSize,
    orientation: PageOrientation,
    scale_content: bool,
    range: &PageRangeFilter,
) -> Result<u32, PagesError> {
    let geoms = session.all_page_geometries();
    let mut plans = Vec::new();

    for geom in &geoms {
        if !range.matches(geom.page_number) {
            continue;
        }
        let pid = session.page_object_id(geom.page_number)?;
        let (target_w, target_h) =
            target_size.resolve_dimensions(geom.width_pt, geom.height_pt, orientation);
        plans.push((pid, geom.clone(), target_w, target_h));
    }

    if plans.is_empty() {
        return Err(PagesError::InvalidRange(
            "Yeniden boyutlandırılacak sayfa bulunamadı.".into(),
        ));
    }

    let affected = plans.len() as u32;
    session.apply_mutation_with::<_, _, PagesError>("Sayfa boyutlarını ayarla", |tx| {
        flatten_pages_tree_in_tx(tx)?;

        for (pid, geom, target_w, target_h) in &plans {
            let src = geom.crop_box;
            let raw_w = (src[2] - src[0]).abs().max(1.0);
            let raw_h = (src[3] - src[1]).abs().max(1.0);
            let rot = geom.rotation.rem_euclid(360);

            // Döndürmesi 90/270 ise kutunun ham PDF genişlik/yüksekliği dönmüştür
            let (raw_tw, raw_th) = if rot == 90 || rot == 270 {
                (*target_h, *target_w)
            } else {
                (*target_w, *target_h)
            };

            if scale_content {
                let scale = (raw_tw / raw_w).min(raw_th / raw_h);
                let tx_off = (raw_tw - raw_w * scale) * 0.5 - src[0].min(src[2]) * scale;
                let ty_off = (raw_th - raw_h * scale) * 0.5 - src[1].min(src[3]) * scale;

                let existing_ops = decode_page_ops_in_tx(tx, *pid)?;
                if !existing_ops.is_empty() {
                    let mut wrapped = Vec::with_capacity(existing_ops.len() + 3);
                    wrapped.push(Operation::new("q", vec![]));
                    wrapped.push(Operation::new(
                        "cm",
                        vec![
                            Object::Real(scale as f64),
                            0.into(),
                            0.into(),
                            Object::Real(scale as f64),
                            Object::Real(tx_off as f64),
                            Object::Real(ty_off as f64),
                        ],
                    ));
                    wrapped.extend(existing_ops);
                    wrapped.push(Operation::new("Q", vec![]));
                    write_page_ops_in_tx(tx, *pid, &wrapped)?;
                }

                scale_page_annotations_in_tx(tx, *pid, scale, tx_off, ty_off)?;
            }

            let new_box = Object::Array(vec![
                Object::Real(0.0),
                Object::Real(0.0),
                Object::Real(raw_tw as f64),
                Object::Real(raw_th as f64),
            ]);
            let mut p_dict = tx
                .doc()
                .get_dictionary(*pid)
                .map_err(CoreError::from)?
                .clone();
            p_dict.set("MediaBox", new_box.clone());
            p_dict.set("CropBox", new_box.clone());
            if p_dict.has(b"TrimBox") {
                p_dict.set("TrimBox", new_box.clone());
            }
            if p_dict.has(b"BleedBox") {
                p_dict.set("BleedBox", new_box);
            }
            tx.set_object(*pid, p_dict);
        }
        Ok(())
    })?;

    Ok(affected)
}

fn scale_page_annotations_in_tx(
    tx: &mut DocumentTransaction<'_>,
    page_id: ObjectId,
    scale: f32,
    tx_off: f32,
    ty_off: f32,
) -> Result<(), PagesError> {
    let annots_obj = tx
        .doc()
        .get_dictionary(page_id)
        .ok()
        .and_then(|d| d.get(b"Annots").ok().cloned());

    let Some(annots_val) = annots_obj else {
        return Ok(());
    };

    let (arr, arr_ref_id) = match annots_val {
        Object::Array(a) => (a, None),
        Object::Reference(aid) => {
            let a = tx
                .doc()
                .get_object(aid)
                .ok()
                .and_then(|o| o.as_array().ok())
                .cloned()
                .unwrap_or_default();
            (a, Some(aid))
        }
        _ => return Ok(()),
    };

    let mut modified_inline = false;
    let mut new_arr = arr.clone();

    for (idx, item) in arr.iter().enumerate() {
        match item {
            Object::Reference(annot_id) => {
                if let Ok(dict) = tx.doc().get_dictionary(*annot_id) {
                    let mut updated = dict.clone();
                    if transform_annot_dict_coords(&mut updated, scale, tx_off, ty_off) {
                        tx.set_object(*annot_id, updated);
                    }
                }
            }
            Object::Dictionary(d) => {
                let mut updated = d.clone();
                if transform_annot_dict_coords(&mut updated, scale, tx_off, ty_off) {
                    new_arr[idx] = Object::Dictionary(updated);
                    modified_inline = true;
                }
            }
            _ => {}
        }
    }

    if modified_inline {
        if let Some(aid) = arr_ref_id {
            tx.set_object(aid, Object::Array(new_arr));
        } else {
            let mut p_dict = tx
                .doc()
                .get_dictionary(page_id)
                .map_err(CoreError::from)?
                .clone();
            p_dict.set("Annots", Object::Array(new_arr));
            tx.set_object(page_id, p_dict);
        }
    }

    Ok(())
}

fn transform_annot_dict_coords(
    dict: &mut Dictionary,
    scale: f32,
    tx_off: f32,
    ty_off: f32,
) -> bool {
    let mut changed = false;

    if let Ok(Object::Array(rect_arr)) = dict.get(b"Rect") {
        if rect_arr.len() >= 4 {
            if let (Some(x0), Some(y0), Some(x1), Some(y1)) = (
                num_f32(&rect_arr[0]),
                num_f32(&rect_arr[1]),
                num_f32(&rect_arr[2]),
                num_f32(&rect_arr[3]),
            ) {
                let nx0 = x0 * scale + tx_off;
                let ny0 = y0 * scale + ty_off;
                let nx1 = x1 * scale + tx_off;
                let ny1 = y1 * scale + ty_off;
                dict.set(
                    "Rect",
                    Object::Array(vec![
                        Object::Real(nx0.min(nx1) as f64),
                        Object::Real(ny0.min(ny1) as f64),
                        Object::Real(nx0.max(nx1) as f64),
                        Object::Real(ny0.max(ny1) as f64),
                    ]),
                );
                changed = true;
            }
        }
    }

    if let Ok(Object::Array(qp)) = dict.get(b"QuadPoints") {
        if qp.len() >= 2 && qp.len() % 2 == 0 {
            let mut new_qp = Vec::with_capacity(qp.len());
            let mut valid = true;
            for pair in qp.as_chunks::<2>().0 {
                if let (Some(x), Some(y)) = (num_f32(&pair[0]), num_f32(&pair[1])) {
                    new_qp.push(Object::Real((x * scale + tx_off) as f64));
                    new_qp.push(Object::Real((y * scale + ty_off) as f64));
                } else {
                    valid = false;
                    break;
                }
            }
            if valid {
                dict.set("QuadPoints", Object::Array(new_qp));
                changed = true;
            }
        }
    }

    changed
}

fn num_f32(o: &Object) -> Option<f32> {
    match o {
        Object::Real(v) => Some(*v as f32),
        Object::Integer(v) => Some(*v as f32),
        _ => None,
    }
}
