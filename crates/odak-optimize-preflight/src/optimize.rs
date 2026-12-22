use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Cursor;
use std::path::Path;

use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, GrayImage, RgbImage};
use lopdf::content::Content;
use lopdf::{Dictionary, Document, Object, ObjectId, SaveOptions, Stream};
use odak_core::{save_document_atomic_with_options, DocumentTransaction, PdfSession, SaveReport};
use serde::{Deserialize, Serialize};

use crate::error::OptimizePreflightError;
use crate::pdf_util::{
    decode_stream_bytes, flate_compress, mul_matrix, obj_to_f64, resolve_dict, resolve_matrix,
    resolve_obj, resolve_page_resources,
};

/// Görsel yeniden sıkıştırma yöntemi.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ImageRecompressionMode {
    #[default]
    KeepExisting,
    Jpeg,
    FlateLossless,
}

/// PDF optimizasyon ve boyut küçültme seçenekleri.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OptimizeOptions {
    pub downsample_images: bool,
    pub color_target_dpi: u32,
    pub grayscale_target_dpi: u32,
    pub monochrome_target_dpi: u32,
    pub downsample_above_dpi: u32,
    pub image_compression: ImageRecompressionMode,
    pub jpeg_quality: u8,
    pub remove_unused_fonts: bool,
    pub deduplicate_streams: bool,
    pub compress_streams: bool,
    pub remove_unused_objects: bool,
    pub remove_thumbnails: bool,
    pub remove_metadata: bool,
    pub use_object_streams: bool,
}

impl Default for OptimizeOptions {
    fn default() -> Self {
        Self {
            downsample_images: true,
            color_target_dpi: 150,
            grayscale_target_dpi: 150,
            monochrome_target_dpi: 300,
            downsample_above_dpi: 225,
            image_compression: ImageRecompressionMode::KeepExisting,
            jpeg_quality: 82,
            remove_unused_fonts: true,
            deduplicate_streams: true,
            compress_streams: true,
            remove_unused_objects: true,
            remove_thumbnails: true,
            remove_metadata: false,
            use_object_streams: true,
        }
    }
}

/// Optimizasyon sonrası boyut ve işlem raporu.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OptimizeReport {
    pub original_size_bytes: u64,
    pub optimized_size_bytes: u64,
    pub saved_bytes: i64,
    pub reduction_percent: f32,
    pub images_inspected: u32,
    pub images_downsampled: u32,
    pub images_recompressed: u32,
    pub unused_fonts_removed: u32,
    pub duplicate_streams_merged: u32,
    pub streams_compressed: u32,
    pub unused_objects_pruned: u32,
    pub thumbnails_removed: u32,
    pub object_streams_enabled: bool,
    pub warnings_tr: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RawColorKind {
    Rgb,
    Gray,
    Cmyk,
}

impl RawColorKind {
    fn channels(self) -> usize {
        match self {
            Self::Rgb => 3,
            Self::Gray => 1,
            Self::Cmyk => 4,
        }
    }
}

pub fn build_save_options(use_object_streams: bool) -> SaveOptions {
    SaveOptions::builder()
        .use_object_streams(use_object_streams)
        .use_xref_streams(use_object_streams)
        .build()
}

pub fn estimate_pdf_size_bytes(
    doc: &Document,
    save_options: Option<SaveOptions>,
) -> Result<u64, OptimizePreflightError> {
    let mut clone = doc.clone();
    let mut buf = Vec::new();
    match save_options {
        Some(opts) => clone.save_with_options(&mut buf, opts)?,
        None => clone.save_to(&mut buf)?,
    }
    Ok(buf.len() as u64)
}

/// PDF oturumu üzerinde geri alınabilir sıkıştırma ve optimizasyon uygular.
pub fn optimize_document(
    session: &mut PdfSession,
    options: &OptimizeOptions,
) -> Result<OptimizeReport, OptimizePreflightError> {
    let original_size_bytes = estimate_pdf_size_bytes(&session.doc, None)?;

    let mut report = session.apply_mutation_with(
        "PDF Optimizasyonu ve Sıkıştırma",
        |tx| optimize_in_tx(tx, options),
    )?;

    let opt_save = if options.use_object_streams {
        Some(build_save_options(true))
    } else {
        None
    };
    let optimized_size_bytes = estimate_pdf_size_bytes(&session.doc, opt_save)?;
    let saved_bytes = original_size_bytes as i64 - optimized_size_bytes as i64;
    let reduction_percent = if original_size_bytes > 0 {
        ((saved_bytes as f64 / original_size_bytes as f64) * 100.0) as f32
    } else {
        0.0
    };

    report.original_size_bytes = original_size_bytes;
    report.optimized_size_bytes = optimized_size_bytes;
    report.saved_bytes = saved_bytes;
    report.reduction_percent = reduction_percent;
    Ok(report)
}

/// Belgeyi isteğe bağlı `/ObjStm` ve XRef akışlarıyla atomik olarak diske kaydeder.
pub fn save_session_with_optimization_options(
    session: &mut PdfSession,
    target_path: Option<&Path>,
    use_object_streams: bool,
) -> Result<SaveReport, OptimizePreflightError> {
    let path_buf = match target_path {
        Some(p) => p.to_path_buf(),
        None => session
            .path
            .clone()
            .ok_or(odak_core::CoreError::NoSavePath)?,
    };
    let opts = build_save_options(use_object_streams);
    let report = save_document_atomic_with_options(&mut session.doc, &path_buf, Some(opts))?;
    session.path = Some(path_buf);
    session.dirty = false;
    Ok(report)
}

pub(crate) fn optimize_in_tx(
    tx: &mut DocumentTransaction<'_>,
    options: &OptimizeOptions,
) -> Result<OptimizeReport, OptimizePreflightError> {
    let mut report = OptimizeReport {
        original_size_bytes: 0,
        optimized_size_bytes: 0,
        saved_bytes: 0,
        reduction_percent: 0.0,
        images_inspected: 0,
        images_downsampled: 0,
        images_recompressed: 0,
        unused_fonts_removed: 0,
        duplicate_streams_merged: 0,
        streams_compressed: 0,
        unused_objects_pruned: 0,
        thumbnails_removed: 0,
        object_streams_enabled: options.use_object_streams,
        warnings_tr: Vec::new(),
    };

    if options.remove_thumbnails {
        report.thumbnails_removed = remove_page_thumbnails_in_tx(tx)?;
    }

    if options.remove_metadata {
        strip_nonessential_metadata_in_tx(tx)?;
    }

    // Görselleri analiz et ve gerekirse alt örnekle / yeniden sıkıştır
    if options.downsample_images || options.image_compression != ImageRecompressionMode::KeepExisting
    {
        optimize_images_in_tx(tx, options, &mut report)?;
    }

    // Sayfalarda veya form/açıklama görünümlerinde kullanılmayan yazı tiplerini kaldır
    if options.remove_unused_fonts {
        report.unused_fonts_removed = prune_unused_fonts_in_tx(tx)?;
    }

    // Tekrarlanan akış nesnelerini (görsel, ICC, font akışı vb.) tekilleştir
    if options.deduplicate_streams {
        report.duplicate_streams_merged = deduplicate_streams_in_tx(tx)?;
    }

    // Sıkıştırılmamış akışlara FlateDecode uygula (XMP /Metadata hariç)
    if options.compress_streams {
        report.streams_compressed = compress_unfiltered_streams_in_tx(tx)?;
    }

    // Erişilemeyen nesneleri geri alınabilir şekilde temizle
    if options.remove_unused_objects {
        report.unused_objects_pruned = prune_unreachable_objects_in_tx(tx);
    }

    Ok(report)
}

fn remove_page_thumbnails_in_tx(
    tx: &mut DocumentTransaction<'_>,
) -> Result<u32, OptimizePreflightError> {
    let page_ids: Vec<ObjectId> = tx.doc().get_pages().values().copied().collect();
    let mut removed = 0u32;
    for page_id in page_ids {
        let has_thumb = tx
            .doc()
            .get_dictionary(page_id)
            .map(|d| d.has(b"Thumb"))
            .unwrap_or(false);
        if has_thumb {
            if let Ok(obj) = tx.get_object_mut(page_id) {
                if let Ok(dict) = obj.as_dict_mut() {
                    dict.remove(b"Thumb");
                    removed += 1;
                }
            }
        }
    }
    Ok(removed)
}

fn strip_nonessential_metadata_in_tx(
    tx: &mut DocumentTransaction<'_>,
) -> Result<(), OptimizePreflightError> {
    if let Ok(root_id) = tx.doc().trailer.get(b"Root").and_then(|o| o.as_reference()) {
        if let Ok(root_obj) = tx.get_object_mut(root_id) {
            if let Ok(dict) = root_obj.as_dict_mut() {
                dict.remove(b"Metadata");
                dict.remove(b"PieceInfo");
            }
        }
    }
    let page_ids: Vec<ObjectId> = tx.doc().get_pages().values().copied().collect();
    for page_id in page_ids {
        let has_extra = tx
            .doc()
            .get_dictionary(page_id)
            .map(|d| d.has(b"Metadata") || d.has(b"PieceInfo"))
            .unwrap_or(false);
        if has_extra {
            if let Ok(obj) = tx.get_object_mut(page_id) {
                if let Ok(dict) = obj.as_dict_mut() {
                    dict.remove(b"Metadata");
                    dict.remove(b"PieceInfo");
                }
            }
        }
    }
    Ok(())
}

pub(crate) fn collect_image_effective_dpis_pub(doc: &Document) -> HashMap<ObjectId, f64> {
    collect_image_effective_dpis(doc)
}

/// Sayfalar genelindeki her görsel XObject ID'sinin maksimum etkin DPI değerini hesaplar.
fn collect_image_effective_dpis(doc: &Document) -> HashMap<ObjectId, f64> {
    let mut max_dpi: HashMap<ObjectId, f64> = HashMap::new();
    let page_ids: Vec<ObjectId> = doc.get_pages().values().copied().collect();

    for page_id in page_ids {
        let Some(resources) = resolve_page_resources(doc, page_id) else {
            continue;
        };
        let raw_content = doc.get_page_content(page_id);
        let Ok(content) = Content::decode(&raw_content) else {
            continue;
        };
        let mut visited_forms = HashSet::new();
        walk_ops_for_image_dpi(
            doc,
            &content.operations,
            &resources,
            [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            0,
            &mut visited_forms,
            &mut max_dpi,
        );
    }

    max_dpi
}

fn walk_ops_for_image_dpi(
    doc: &Document,
    ops: &[lopdf::content::Operation],
    resources: &Dictionary,
    initial_ctm: [f64; 6],
    depth: usize,
    visited_forms: &mut HashSet<ObjectId>,
    max_dpi: &mut HashMap<ObjectId, f64>,
) {
    if depth > 8 {
        return;
    }
    let mut stack: Vec<[f64; 6]> = Vec::new();
    let mut ctm = initial_ctm;

    for op in ops {
        match op.operator.as_str() {
            "q" => stack.push(ctm),
            "Q" => {
                if let Some(prev) = stack.pop() {
                    ctm = prev;
                }
            }
            "cm" if op.operands.len() >= 6 => {
                let m = [
                    obj_to_f64(&op.operands[0]).unwrap_or(1.0),
                    obj_to_f64(&op.operands[1]).unwrap_or(0.0),
                    obj_to_f64(&op.operands[2]).unwrap_or(0.0),
                    obj_to_f64(&op.operands[3]).unwrap_or(1.0),
                    obj_to_f64(&op.operands[4]).unwrap_or(0.0),
                    obj_to_f64(&op.operands[5]).unwrap_or(0.0),
                ];
                ctm = mul_matrix(m, ctm);
            }
            "Do" if !op.operands.is_empty() => {
                let Ok(name) = op.operands[0].as_name() else {
                    continue;
                };
                let Ok(xobj_map_obj) = resources.get(b"XObject") else {
                    continue;
                };
                let Ok(xobj_map) = resolve_dict(doc, xobj_map_obj) else {
                    continue;
                };
                let Ok(target_ref_obj) = xobj_map.get(name) else {
                    continue;
                };
                let Ok(xobj_id) = target_ref_obj.as_reference() else {
                    continue;
                };
                let Ok(Object::Stream(stream)) = doc.get_object(xobj_id) else {
                    continue;
                };
                let subtype = stream
                    .dict
                    .get(b"Subtype")
                    .and_then(|o| o.as_name())
                    .ok();

                match subtype {
                    Some(b"Image") => {
                        let pw = stream
                            .dict
                            .get(b"Width")
                            .and_then(|o| o.as_i64())
                            .unwrap_or(0) as f64;
                        let ph = stream
                            .dict
                            .get(b"Height")
                            .and_then(|o| o.as_i64())
                            .unwrap_or(0) as f64;
                        if pw > 0.0 && ph > 0.0 {
                            let w_pt = ctm[0].hypot(ctm[1]).max(1.0);
                            let h_pt = ctm[2].hypot(ctm[3]).max(1.0);
                            let dpi_x = pw / (w_pt / 72.0);
                            let dpi_y = ph / (h_pt / 72.0);
                            let dpi = dpi_x.max(dpi_y);
                            let entry = max_dpi.entry(xobj_id).or_insert(0.0);
                            if dpi > *entry {
                                *entry = dpi;
                            }
                        }
                    }
                    Some(b"Form") => {
                        if !visited_forms.insert(xobj_id) {
                            continue;
                        }
                        let form_matrix = stream
                            .dict
                            .get(b"Matrix")
                            .map(|m| resolve_matrix(doc, m))
                            .unwrap_or([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
                        let sub_ctm = mul_matrix(form_matrix, ctm);
                        let sub_res = stream
                            .dict
                            .get(b"Resources")
                            .ok()
                            .and_then(|o| resolve_dict(doc, o).ok())
                            .cloned()
                            .unwrap_or_else(|| resources.clone());
                        if let Ok(raw) = decode_stream_bytes(stream) {
                            if let Ok(sub_content) = Content::decode(&raw) {
                                walk_ops_for_image_dpi(
                                    doc,
                                    &sub_content.operations,
                                    &sub_res,
                                    sub_ctm,
                                    depth + 1,
                                    visited_forms,
                                    max_dpi,
                                );
                            }
                        }
                        visited_forms.remove(&xobj_id);
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
}

fn detect_stream_color_kind(doc: &Document, dict: &Dictionary) -> Option<RawColorKind> {
    let cs = dict.get(b"ColorSpace").ok()?;
    let resolved = resolve_obj(doc, cs).ok()?;
    match resolved {
        Object::Name(n) => match n.as_slice() {
            b"DeviceRGB" | b"CalRGB" => Some(RawColorKind::Rgb),
            b"DeviceGray" | b"CalGray" => Some(RawColorKind::Gray),
            b"DeviceCMYK" => Some(RawColorKind::Cmyk),
            _ => None,
        },
        Object::Array(arr) => {
            let first = arr.first().and_then(|o| o.as_name().ok())?;
            if first == b"ICCBased" && arr.len() >= 2 {
                let icc_id = arr[1].as_reference().ok()?;
                let Ok(Object::Stream(icc_stream)) = doc.get_object(icc_id) else {
                    return None;
                };
                match icc_stream.dict.get(b"N").and_then(|o| o.as_i64()).ok() {
                    Some(1) => Some(RawColorKind::Gray),
                    Some(3) => Some(RawColorKind::Rgb),
                    Some(4) => Some(RawColorKind::Cmyk),
                    _ => None,
                }
            } else if first == b"CalRGB" {
                Some(RawColorKind::Rgb)
            } else if first == b"CalGray" {
                Some(RawColorKind::Gray)
            } else {
                None
            }
        }
        _ => None,
    }
}

fn extract_filter_names(doc: &Document, dict: &Dictionary) -> Vec<Vec<u8>> {
    let Ok(f) = dict.get(b"Filter") else {
        return Vec::new();
    };
    let Ok(resolved) = resolve_obj(doc, f) else {
        return Vec::new();
    };
    match resolved {
        Object::Name(n) => vec![n.clone()],
        Object::Array(arr) => arr
            .iter()
            .filter_map(|o| o.as_name().ok().map(|b| b.to_vec()))
            .collect(),
        _ => Vec::new(),
    }
}

#[derive(Debug)]
enum DecodedImage {
    Rgb { w: u32, h: u32, data: Vec<u8> },
    Gray { w: u32, h: u32, data: Vec<u8> },
    Cmyk { w: u32, h: u32, data: Vec<u8> },
}

impl DecodedImage {
    fn dims(&self) -> (u32, u32) {
        match self {
            Self::Rgb { w, h, .. } | Self::Gray { w, h, .. } | Self::Cmyk { w, h, .. } => (*w, *h),
        }
    }

    fn resize(&self, nw: u32, nh: u32) -> Result<Self, OptimizePreflightError> {
        match self {
            Self::Rgb { w, h, data } => {
                let img = RgbImage::from_raw(*w, *h, data.clone()).ok_or_else(|| {
                    OptimizePreflightError::InvalidInput("RGB görsel tamponu geçersiz.".into())
                })?;
                let resized = image::imageops::resize(&img, nw, nh, FilterType::Lanczos3);
                Ok(Self::Rgb {
                    w: nw,
                    h: nh,
                    data: resized.into_raw(),
                })
            }
            Self::Gray { w, h, data } => {
                let img = GrayImage::from_raw(*w, *h, data.clone()).ok_or_else(|| {
                    OptimizePreflightError::InvalidInput("Gri ton görsel tamponu geçersiz.".into())
                })?;
                let resized = image::imageops::resize(&img, nw, nh, FilterType::Lanczos3);
                Ok(Self::Gray {
                    w: nw,
                    h: nh,
                    data: resized.into_raw(),
                })
            }
            Self::Cmyk { w, h, data } => {
                // Her CMYK kanalını ayrı GrayImage olarak ölçekle (alfa ön-çarpımı hatasını önler)
                let pixel_count = (*w as usize) * (*h as usize);
                if data.len() != pixel_count * 4 {
                    return Err(OptimizePreflightError::InvalidInput(
                        "CMYK görsel tampon uzunluğu geçersiz.".into(),
                    ));
                }
                let mut resized_planes: Vec<Vec<u8>> = Vec::with_capacity(4);
                for ch in 0..4 {
                    let mut plane = Vec::with_capacity(pixel_count);
                    for p in 0..pixel_count {
                        plane.push(data[p * 4 + ch]);
                    }
                    let img = GrayImage::from_raw(*w, *h, plane).ok_or_else(|| {
                        OptimizePreflightError::InvalidInput("CMYK kanalı oluşturulamadı.".into())
                    })?;
                    let scaled = image::imageops::resize(&img, nw, nh, FilterType::Lanczos3);
                    resized_planes.push(scaled.into_raw());
                }
                let out_pixels = (nw as usize) * (nh as usize);
                let mut out = vec![0u8; out_pixels * 4];
                for p in 0..out_pixels {
                    out[p * 4] = resized_planes[0][p];
                    out[p * 4 + 1] = resized_planes[1][p];
                    out[p * 4 + 2] = resized_planes[2][p];
                    out[p * 4 + 3] = resized_planes[3][p];
                }
                Ok(Self::Cmyk {
                    w: nw,
                    h: nh,
                    data: out,
                })
            }
        }
    }
}

fn decode_image_xobject(
    doc: &Document,
    stream: &Stream,
) -> Result<Option<(DecodedImage, bool)>, OptimizePreflightError> {
    if stream
        .dict
        .get(b"ImageMask")
        .and_then(|o| o.as_bool())
        .unwrap_or(false)
    {
        return Ok(None);
    }
    let bpc = stream
        .dict
        .get(b"BitsPerComponent")
        .and_then(|o| o.as_i64())
        .unwrap_or(8);
    if bpc != 8 {
        return Ok(None);
    }
    let w = stream
        .dict
        .get(b"Width")
        .and_then(|o| o.as_i64())
        .unwrap_or(0);
    let h = stream
        .dict
        .get(b"Height")
        .and_then(|o| o.as_i64())
        .unwrap_or(0);
    if w <= 0 || h <= 0 {
        return Ok(None);
    }
    let (w, h) = (w as u32, h as u32);
    let filters = extract_filter_names(doc, &stream.dict);
    let color_kind = detect_stream_color_kind(doc, &stream.dict);

    let is_jpeg = filters.last().map(|f| f.as_slice() == b"DCTDecode").unwrap_or(false);
    if is_jpeg {
        // CMYK JPEG'lerde color_kind == Cmyk ise image/zune-jpeg Adobe dönüştürme riskine karşı atla
        if color_kind == Some(RawColorKind::Cmyk) {
            return Ok(None);
        }
        let jpeg_bytes = if filters.len() == 2 && filters[0] == b"FlateDecode" {
            let mut copy = stream.clone();
            copy.dict.set("Filter", Object::Name(b"FlateDecode".to_vec()));
            decode_stream_bytes(&copy)?
        } else {
            stream.content.clone()
        };
        let Ok(dyn_img) = image::load_from_memory(&jpeg_bytes) else {
            return Ok(None);
        };
        let decoded = match color_kind {
            Some(RawColorKind::Gray) => DecodedImage::Gray {
                w: dyn_img.width(),
                h: dyn_img.height(),
                data: dyn_img.to_luma8().into_raw(),
            },
            _ => match dyn_img {
                DynamicImage::ImageLuma8(g) => DecodedImage::Gray {
                    w: g.width(),
                    h: g.height(),
                    data: g.into_raw(),
                },
                other => DecodedImage::Rgb {
                    w: other.width(),
                    h: other.height(),
                    data: other.to_rgb8().into_raw(),
                },
            },
        };
        return Ok(Some((decoded, true)));
    }

    let only_flate_or_none = filters.is_empty()
        || (filters.len() == 1
            && (filters[0] == b"FlateDecode"
                || filters[0] == b"ASCIIHexDecode"
                || filters[0] == b"ASCII85Decode"));
    if !only_flate_or_none {
        return Ok(None);
    }
    let Some(kind) = color_kind else {
        return Ok(None);
    };
    let expected = (w as usize) * (h as usize) * kind.channels();
    let raw = decode_stream_bytes(stream)?;
    if raw.len() != expected {
        return Ok(None);
    }
    let img = match kind {
        RawColorKind::Rgb => DecodedImage::Rgb { w, h, data: raw },
        RawColorKind::Gray => DecodedImage::Gray { w, h, data: raw },
        RawColorKind::Cmyk => DecodedImage::Cmyk { w, h, data: raw },
    };
    Ok(Some((img, false)))
}

fn encode_image_for_pdf(
    decoded: &DecodedImage,
    mode: ImageRecompressionMode,
    was_jpeg: bool,
    jpeg_quality: u8,
) -> Result<(Vec<u8>, &'static str), OptimizePreflightError> {
    let quality = jpeg_quality.clamp(30, 100);
    let use_jpeg = match decoded {
        DecodedImage::Cmyk { .. } => false,
        DecodedImage::Rgb { .. } | DecodedImage::Gray { .. } => match mode {
            ImageRecompressionMode::KeepExisting => was_jpeg,
            ImageRecompressionMode::Jpeg => true,
            ImageRecompressionMode::FlateLossless => false,
        },
    };

    if use_jpeg {
        let mut out = Vec::new();
        let (w, h) = decoded.dims();
        let mut enc = JpegEncoder::new_with_quality(Cursor::new(&mut out), quality);
        match decoded {
            DecodedImage::Rgb { data, .. } => {
                enc.encode(data, w, h, image::ExtendedColorType::Rgb8)?;
            }
            DecodedImage::Gray { data, .. } => {
                enc.encode(data, w, h, image::ExtendedColorType::L8)?;
            }
            DecodedImage::Cmyk { .. } => unreachable!(),
        }
        Ok((out, "DCTDecode"))
    } else {
        let raw = match decoded {
            DecodedImage::Rgb { data, .. }
            | DecodedImage::Gray { data, .. }
            | DecodedImage::Cmyk { data, .. } => data,
        };
        Ok((flate_compress(raw)?, "FlateDecode"))
    }
}

fn downsample_smask_if_needed(
    tx: &mut DocumentTransaction<'_>,
    smask_id: ObjectId,
    nw: u32,
    nh: u32,
) -> Result<(), OptimizePreflightError> {
    let (mw, mh, data) = {
        let Object::Stream(s) = tx.doc().get_object(smask_id)? else {
            return Ok(());
        };
        let mw = s.dict.get(b"Width").and_then(|o| o.as_i64()).unwrap_or(0) as u32;
        let mh = s.dict.get(b"Height").and_then(|o| o.as_i64()).unwrap_or(0) as u32;
        if mw == 0 || mh == 0 || (mw == nw && mh == nh) {
            return Ok(());
        }
        let raw = decode_stream_bytes(s)?;
        if raw.len() != (mw as usize) * (mh as usize) {
            return Ok(());
        }
        (mw, mh, raw)
    };

    let Some(img) = GrayImage::from_raw(mw, mh, data) else {
        return Ok(());
    };
    let scaled = image::imageops::resize(&img, nw, nh, FilterType::Lanczos3);
    let compressed = flate_compress(&scaled.into_raw())?;

    let mut new_dict = match tx.doc().get_object(smask_id)? {
        Object::Stream(s) => s.dict.clone(),
        _ => return Ok(()),
    };
    new_dict.set("Width", Object::Integer(nw as i64));
    new_dict.set("Height", Object::Integer(nh as i64));
    new_dict.set("BitsPerComponent", Object::Integer(8));
    new_dict.set("Filter", Object::Name(b"FlateDecode".to_vec()));
    new_dict.remove(b"DecodeParms");
    new_dict.set("Length", Object::Integer(compressed.len() as i64));
    tx.set_object(smask_id, Stream::new(new_dict, compressed));
    Ok(())
}

fn optimize_images_in_tx(
    tx: &mut DocumentTransaction<'_>,
    options: &OptimizeOptions,
    report: &mut OptimizeReport,
) -> Result<(), OptimizePreflightError> {
    let dpi_map = collect_image_effective_dpis(tx.doc());

    // SMask alpha maske akışları yalnızca ana görselle birlikte kayıpsız FlateDecode olarak boyutlandırılmalıdır
    let smask_ids: HashSet<ObjectId> = tx
        .doc()
        .objects
        .values()
        .filter_map(|obj| match obj {
            Object::Stream(s)
                if s.dict.get(b"Subtype").and_then(|o| o.as_name()).ok() == Some(b"Image") =>
            {
                s.dict.get(b"SMask").and_then(|o| o.as_reference()).ok()
            }
            _ => None,
        })
        .collect();

    // Tüm ana Image XObject nesnelerini topla
    let image_ids: Vec<ObjectId> = tx
        .doc()
        .objects
        .iter()
        .filter_map(|(id, obj)| match obj {
            Object::Stream(s)
                if !smask_ids.contains(id)
                    && s.dict.get(b"Subtype").and_then(|o| o.as_name()).ok() == Some(b"Image") =>
            {
                Some(*id)
            }
            _ => None,
        })
        .collect();

    for img_id in image_ids {
        report.images_inspected += 1;

        let (decoded, was_jpeg, smask_id, orig_len, orig_dict) = {
            let Object::Stream(stream) = tx.doc().get_object(img_id)? else {
                continue;
            };
            let smask = stream.dict.get(b"SMask").and_then(|o| o.as_reference()).ok();
            let orig_len = stream.content.len();
            let orig_dict = stream.dict.clone();
            match decode_image_xobject(tx.doc(), stream)? {
                Some((dec, jpeg)) => (dec, jpeg, smask, orig_len, orig_dict),
                None => continue,
            }
        };

        let (orig_w, orig_h) = decoded.dims();
        let target_dpi = match decoded {
            DecodedImage::Gray { .. } => options.grayscale_target_dpi.max(36) as f64,
            DecodedImage::Rgb { .. } | DecodedImage::Cmyk { .. } => {
                options.color_target_dpi.max(36) as f64
            }
        };
        let threshold_dpi = (options.downsample_above_dpi as f64).max(target_dpi);

        let mut did_downsample = false;
        let final_img = if options.downsample_images {
            if let Some(&eff_dpi) = dpi_map.get(&img_id) {
                if eff_dpi > threshold_dpi {
                    let scale = (target_dpi / eff_dpi).clamp(0.05, 1.0);
                    let nw = ((orig_w as f64) * scale).round().max(1.0) as u32;
                    let nh = ((orig_h as f64) * scale).round().max(1.0) as u32;
                    if nw < orig_w && nh < orig_h {
                        did_downsample = true;
                        decoded.resize(nw, nh)?
                    } else {
                        decoded
                    }
                } else {
                    decoded
                }
            } else {
                decoded
            }
        } else {
            decoded
        };

        let (new_w, new_h) = final_img.dims();
        let want_recompress = options.image_compression != ImageRecompressionMode::KeepExisting;
        if !did_downsample && !want_recompress {
            continue;
        }

        let (new_bytes, filter_name) =
            encode_image_for_pdf(&final_img, options.image_compression, was_jpeg, options.jpeg_quality)?;

        // Alt örnekleme yapılmadıysa yalnızca boyut gerçekten küçüldüyse değiştir
        if !did_downsample && new_bytes.len() >= orig_len {
            continue;
        }

        let mut new_dict = orig_dict;
        new_dict.set("Width", Object::Integer(new_w as i64));
        new_dict.set("Height", Object::Integer(new_h as i64));
        new_dict.set("BitsPerComponent", Object::Integer(8));
        new_dict.set("Filter", Object::Name(filter_name.as_bytes().to_vec()));
        new_dict.remove(b"DecodeParms");
        new_dict.set("Length", Object::Integer(new_bytes.len() as i64));
        tx.set_object(img_id, Stream::new(new_dict, new_bytes));

        if did_downsample {
            report.images_downsampled += 1;
            if let Some(sm_id) = smask_id {
                downsample_smask_if_needed(tx, sm_id, new_w, new_h)?;
            }
        } else {
            report.images_recompressed += 1;
        }
    }

    Ok(())
}

#[derive(Debug, Clone, Hash, PartialEq, Eq)]
enum ResourceContainerTarget {
    Indirect(ObjectId),
    PageInline(ObjectId),
}

fn collect_used_fonts_from_ops(
    doc: &Document,
    ops: &[lopdf::content::Operation],
    res_dict: &Dictionary,
    container_target: &ResourceContainerTarget,
    used_by_target: &mut HashMap<ResourceContainerTarget, HashSet<Vec<u8>>>,
    visited_forms: &mut HashSet<ObjectId>,
) {
    for op in ops {
        if op.operator == "Tf" {
            if let Some(name) = op.operands.first().and_then(|o| o.as_name().ok()) {
                used_by_target
                    .entry(container_target.clone())
                    .or_default()
                    .insert(name.to_vec());
            }
        } else if op.operator == "Do" {
            let Some(name) = op.operands.first().and_then(|o| o.as_name().ok()) else {
                continue;
            };
            let Ok(xobj_map_obj) = res_dict.get(b"XObject") else {
                continue;
            };
            let Ok(xobj_map) = resolve_dict(doc, xobj_map_obj) else {
                continue;
            };
            let Ok(target_id) = xobj_map.get(name).and_then(|o| o.as_reference()) else {
                continue;
            };
            if !visited_forms.insert(target_id) {
                continue;
            }
            if let Ok(Object::Stream(form)) = doc.get_object(target_id) {
                if form.dict.get(b"Subtype").and_then(|o| o.as_name()).ok() == Some(b"Form") {
                    let (form_target, form_res) = match form.dict.get(b"Resources") {
                        Ok(Object::Reference(res_id)) => match doc.get_dictionary(*res_id) {
                            Ok(d) => (ResourceContainerTarget::Indirect(*res_id), d.clone()),
                            Err(_) => (container_target.clone(), res_dict.clone()),
                        },
                        Ok(Object::Dictionary(d)) => {
                            (ResourceContainerTarget::Indirect(target_id), d.clone())
                        }
                        _ => (container_target.clone(), res_dict.clone()),
                    };
                    if let Ok(raw) = decode_stream_bytes(form) {
                        if let Ok(sub_content) = Content::decode(&raw) {
                            collect_used_fonts_from_ops(
                                doc,
                                &sub_content.operations,
                                &form_res,
                                &form_target,
                                used_by_target,
                                visited_forms,
                            );
                        }
                    }
                }
            }
            visited_forms.remove(&target_id);
        }
    }
}

fn collect_annot_ap_form_ids(doc: &Document) -> Vec<ObjectId> {
    let mut ids = Vec::new();
    for page_id in doc.get_pages().values().copied() {
        let Ok(page_dict) = doc.get_dictionary(page_id) else {
            continue;
        };
        let Ok(annots_obj) = page_dict.get(b"Annots") else {
            continue;
        };
        let Ok(annots) = resolve_obj(doc, annots_obj).and_then(|o| Ok(o.as_array()?)) else {
            continue;
        };
        for annot_ref in annots {
            let Ok(annot_dict) = resolve_dict(doc, annot_ref) else {
                continue;
            };
            let Ok(ap_obj) = annot_dict.get(b"AP") else {
                continue;
            };
            let Ok(ap_dict) = resolve_dict(doc, ap_obj) else {
                continue;
            };
            if let Ok(n_obj) = ap_dict.get(b"N") {
                match resolve_obj(doc, n_obj) {
                    Ok(Object::Stream(_)) => {
                        if let Ok(id) = n_obj.as_reference() {
                            ids.push(id);
                        }
                    }
                    Ok(Object::Dictionary(state_dict)) => {
                        for (_, v) in state_dict.iter() {
                            if let Ok(id) = v.as_reference() {
                                ids.push(id);
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    ids
}

fn prune_unused_fonts_in_tx(
    tx: &mut DocumentTransaction<'_>,
) -> Result<u32, OptimizePreflightError> {
    let mut used_by_target: HashMap<ResourceContainerTarget, HashSet<Vec<u8>>> = HashMap::new();
    let mut page_targets: Vec<(ResourceContainerTarget, Dictionary)> = Vec::new();

    // AcroForm /DR /Font koruma
    let mut protected_font_ids: HashSet<ObjectId> = HashSet::new();
    if let Ok(root_id) = tx.doc().trailer.get(b"Root").and_then(|o| o.as_reference()) {
        if let Ok(root) = tx.doc().get_dictionary(root_id) {
            if let Ok(acro_obj) = root.get(b"AcroForm") {
                if let Ok(acro) = resolve_dict(tx.doc(), acro_obj) {
                    if let Ok(dr_obj) = acro.get(b"DR") {
                        if let Ok(dr) = resolve_dict(tx.doc(), dr_obj) {
                            if let Ok(fonts_obj) = dr.get(b"Font") {
                                if let Ok(fonts) = resolve_dict(tx.doc(), fonts_obj) {
                                    for (_, v) in fonts.iter() {
                                        if let Ok(fid) = v.as_reference() {
                                            protected_font_ids.insert(fid);
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    let page_ids: Vec<ObjectId> = tx.doc().get_pages().values().copied().collect();
    for page_id in &page_ids {
        let mut cur = Some(*page_id);
        let mut found = None;
        for _ in 0..16 {
            let Some(cid) = cur else {
                break;
            };
            let Ok(cdict) = tx.doc().get_dictionary(cid) else {
                break;
            };
            match cdict.get(b"Resources") {
                Ok(Object::Reference(res_id)) => {
                    if let Ok(d) = tx.doc().get_dictionary(*res_id) {
                        found = Some((ResourceContainerTarget::Indirect(*res_id), d.clone()));
                        break;
                    }
                }
                Ok(Object::Dictionary(d)) => {
                    found = Some((ResourceContainerTarget::PageInline(cid), d.clone()));
                    break;
                }
                _ => {}
            }
            cur = cdict.get(b"Parent").ok().and_then(|o| o.as_reference().ok());
        }
        let Some((target, res_dict)) = found else {
            continue;
        };
        page_targets.push((target.clone(), res_dict.clone()));
        let mut visited_forms = HashSet::new();
        let raw = tx.doc().get_page_content(*page_id);
        if !raw.is_empty() {
            if let Ok(content) = Content::decode(&raw) {
                collect_used_fonts_from_ops(
                    tx.doc(),
                    &content.operations,
                    &res_dict,
                    &target,
                    &mut used_by_target,
                    &mut visited_forms,
                );
            }
        }
    }

    // Açıklama ve form /AP akışlarında kullanılan yazı tiplerini de koru
    for ap_id in collect_annot_ap_form_ids(tx.doc()) {
        if let Ok(Object::Stream(ap_stream)) = tx.doc().get_object(ap_id) {
            if let Ok(res_obj) = ap_stream.dict.get(b"Resources") {
                if let Ok(res_dict) = resolve_dict(tx.doc(), res_obj) {
                    let target = match res_obj.as_reference() {
                        Ok(rid) => ResourceContainerTarget::Indirect(rid),
                        Err(_) => ResourceContainerTarget::Indirect(ap_id),
                    };
                    page_targets.push((target.clone(), res_dict.clone()));
                    if let Ok(raw) = decode_stream_bytes(ap_stream) {
                        if let Ok(content) = Content::decode(&raw) {
                            let mut visited = HashSet::new();
                            collect_used_fonts_from_ops(
                                tx.doc(),
                                &content.operations,
                                res_dict,
                                &target,
                                &mut used_by_target,
                                &mut visited,
                            );
                        }
                    }
                }
            }
        }
    }

    // Aynı dolaylı /Font sözlüğünü (Object::Reference(fid)) paylaşan tüm hedeflerin kullandığı adları birleştir
    let mut used_by_font_dict_id: HashMap<ObjectId, HashSet<Vec<u8>>> = HashMap::new();
    for (target, res_dict) in &page_targets {
        if let Ok(Object::Reference(fid)) = res_dict.get(b"Font") {
            let entry = used_by_font_dict_id.entry(*fid).or_default();
            if let Some(names) = used_by_target.get(target) {
                entry.extend(names.iter().cloned());
            }
        }
    }

    let mut removed_count = 0u32;
    let mut processed_targets = HashSet::new();
    let mut processed_font_dict_ids = HashSet::new();
    for (target, _) in page_targets {
        if !processed_targets.insert(target.clone()) {
            continue;
        }
        let used_set = used_by_target.get(&target).cloned().unwrap_or_default();
        removed_count += prune_font_dict_on_target_in_tx(
            tx,
            &target,
            &used_set,
            &used_by_font_dict_id,
            &mut processed_font_dict_ids,
            &protected_font_ids,
        )?;
    }

    Ok(removed_count)
}

fn prune_font_dict_on_target_in_tx(
    tx: &mut DocumentTransaction<'_>,
    target: &ResourceContainerTarget,
    used_names: &HashSet<Vec<u8>>,
    used_by_font_dict_id: &HashMap<ObjectId, HashSet<Vec<u8>>>,
    processed_font_dict_ids: &mut HashSet<ObjectId>,
    protected_font_ids: &HashSet<ObjectId>,
) -> Result<u32, OptimizePreflightError> {
    let font_entry = {
        let res_dict = match target {
            ResourceContainerTarget::Indirect(id) => match tx.doc().get_object(*id) {
                Ok(Object::Dictionary(d)) => d,
                Ok(Object::Stream(s)) => {
                    match s.dict.get(b"Resources").ok().and_then(|o| o.as_dict().ok()) {
                        Some(d) => d,
                        None => return Ok(0),
                    }
                }
                _ => return Ok(0),
            },
            ResourceContainerTarget::PageInline(page_id) => {
                let Ok(page) = tx.doc().get_dictionary(*page_id) else {
                    return Ok(0);
                };
                match page.get(b"Resources") {
                    Ok(Object::Dictionary(d)) => d,
                    Ok(Object::Reference(rid)) => match tx.doc().get_dictionary(*rid) {
                        Ok(d) => d,
                        Err(_) => return Ok(0),
                    },
                    _ => return Ok(0),
                }
            }
        };
        match res_dict.get(b"Font") {
            Ok(Object::Reference(fid)) => Some((*fid, None)),
            Ok(Object::Dictionary(d)) => Some((ObjectId::default(), Some(d.clone()))),
            _ => None,
        }
    };

    let Some((font_dict_id, inline_font_dict)) = font_entry else {
        return Ok(0);
    };

    if let Some(mut font_dict) = inline_font_dict {
        let keys_to_remove: Vec<Vec<u8>> = font_dict
            .iter()
            .filter_map(|(k, v)| {
                let is_protected = v
                    .as_reference()
                    .map(|id| protected_font_ids.contains(&id))
                    .unwrap_or(false);
                if !used_names.contains(k.as_slice()) && !is_protected {
                    Some(k.clone())
                } else {
                    None
                }
            })
            .collect();
        if keys_to_remove.is_empty() {
            return Ok(0);
        }
        let count = keys_to_remove.len() as u32;
        for k in keys_to_remove {
            font_dict.remove(&k);
        }
        match target {
            ResourceContainerTarget::Indirect(id) => {
                if let Ok(obj) = tx.get_object_mut(*id) {
                    if let Ok(d) = obj.as_dict_mut() {
                        d.set("Font", Object::Dictionary(font_dict));
                    } else if let Object::Stream(s) = obj {
                        if let Ok(Object::Dictionary(res)) = s.dict.get_mut(b"Resources") {
                            res.set("Font", Object::Dictionary(font_dict));
                        }
                    }
                }
            }
            ResourceContainerTarget::PageInline(page_id) => {
                if let Ok(obj) = tx.get_object_mut(*page_id) {
                    if let Ok(page_dict) = obj.as_dict_mut() {
                        if let Ok(Object::Dictionary(res)) = page_dict.get_mut(b"Resources") {
                            res.set("Font", Object::Dictionary(font_dict));
                        }
                    }
                }
            }
        }
        Ok(count)
    } else {
        if !processed_font_dict_ids.insert(font_dict_id) {
            return Ok(0);
        }
        let union_used = used_by_font_dict_id
            .get(&font_dict_id)
            .unwrap_or(used_names);
        let keys_to_remove: Vec<Vec<u8>> = {
            let Ok(font_dict) = tx.doc().get_dictionary(font_dict_id) else {
                return Ok(0);
            };
            font_dict
                .iter()
                .filter_map(|(k, v)| {
                    let is_protected = v
                        .as_reference()
                        .map(|id| protected_font_ids.contains(&id))
                        .unwrap_or(false);
                    if !union_used.contains(k.as_slice()) && !is_protected {
                        Some(k.clone())
                    } else {
                        None
                    }
                })
                .collect()
        };
        if keys_to_remove.is_empty() {
            return Ok(0);
        }
        let count = keys_to_remove.len() as u32;
        if let Ok(obj) = tx.get_object_mut(font_dict_id) {
            if let Ok(d) = obj.as_dict_mut() {
                for k in keys_to_remove {
                    d.remove(&k);
                }
            }
        }
        Ok(count)
    }
}

fn canonical_dict_signature(dict: &Dictionary) -> String {
    let mut map: BTreeMap<String, String> = BTreeMap::new();
    for (k, v) in dict.iter() {
        if k == b"Length" {
            continue;
        }
        let key_str = String::from_utf8_lossy(k).into_owned();
        map.insert(key_str, format!("{v:?}"));
    }
    let mut sig = String::new();
    for (k, v) in map {
        sig.push_str(&k);
        sig.push('=');
        sig.push_str(&v);
        sig.push(';');
    }
    sig
}

fn rewrite_references_in_object(obj: &mut Object, remap: &HashMap<ObjectId, ObjectId>) -> bool {
    match obj {
        Object::Reference(id) => {
            if let Some(canon) = remap.get(id) {
                *id = *canon;
                true
            } else {
                false
            }
        }
        Object::Array(arr) => {
            let mut changed = false;
            for item in arr.iter_mut() {
                changed |= rewrite_references_in_object(item, remap);
            }
            changed
        }
        Object::Dictionary(dict) => rewrite_references_in_dict(dict, remap),
        Object::Stream(stream) => rewrite_references_in_dict(&mut stream.dict, remap),
        _ => false,
    }
}

fn rewrite_references_in_dict(
    dict: &mut Dictionary,
    remap: &HashMap<ObjectId, ObjectId>,
) -> bool {
    let mut changed = false;
    for (_, val) in dict.iter_mut() {
        changed |= rewrite_references_in_object(val, remap);
    }
    changed
}

fn deduplicate_streams_in_tx(tx: &mut DocumentTransaction<'_>) -> Result<u32, OptimizePreflightError> {
    // Sayfa /Contents akışlarını birleştirmekten kaçın (ayrı sayfa düzenlemelerinde etkileşimi önler)
    let mut page_content_ids: HashSet<ObjectId> = HashSet::new();
    for page_id in tx.doc().get_pages().values().copied() {
        if let Ok(page) = tx.doc().get_dictionary(page_id) {
            if let Ok(contents) = page.get(b"Contents") {
                match contents {
                    Object::Reference(cid) => {
                        page_content_ids.insert(*cid);
                    }
                    Object::Array(arr) => {
                        for item in arr {
                            if let Ok(cid) = item.as_reference() {
                                page_content_ids.insert(cid);
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    let mut seen: HashMap<(String, Vec<u8>), ObjectId> = HashMap::new();
    let mut remap: HashMap<ObjectId, ObjectId> = HashMap::new();

    let sorted_ids: Vec<ObjectId> = {
        let mut keys: Vec<ObjectId> = tx.doc().objects.keys().copied().collect();
        keys.sort();
        keys
    };

    for id in sorted_ids {
        if page_content_ids.contains(&id) {
            continue;
        }
        let Ok(Object::Stream(stream)) = tx.doc().get_object(id) else {
            continue;
        };
        if stream.content.is_empty() {
            continue;
        }
        let obj_type = stream.dict.get(b"Type").and_then(|o| o.as_name()).ok();
        if matches!(obj_type, Some(b"XRef") | Some(b"ObjStm")) {
            continue;
        }
        let key = (canonical_dict_signature(&stream.dict), stream.content.clone());
        if let Some(&canonical_id) = seen.get(&key) {
            remap.insert(id, canonical_id);
        } else {
            seen.insert(key, id);
        }
    }

    if remap.is_empty() {
        return Ok(0);
    }

    let merged_count = remap.len() as u32;
    let all_ids: Vec<ObjectId> = tx.doc().objects.keys().copied().collect();
    for id in all_ids {
        let needs_rewrite = tx
            .doc()
            .objects
            .get(&id)
            .map(|o| object_mentions_any(o, &remap))
            .unwrap_or(false);
        if needs_rewrite {
            if let Ok(mut cloned) = tx.get_object(id).cloned() {
                if rewrite_references_in_object(&mut cloned, &remap) {
                    tx.set_object(id, cloned);
                }
            }
        }
    }

    let dup_ids: Vec<ObjectId> = remap.keys().copied().collect();
    for dup in dup_ids {
        tx.remove_object(dup);
    }

    Ok(merged_count)
}

fn object_mentions_any(obj: &Object, remap: &HashMap<ObjectId, ObjectId>) -> bool {
    match obj {
        Object::Reference(id) => remap.contains_key(id),
        Object::Array(arr) => arr.iter().any(|o| object_mentions_any(o, remap)),
        Object::Dictionary(d) => d.iter().any(|(_, v)| object_mentions_any(v, remap)),
        Object::Stream(s) => s.dict.iter().any(|(_, v)| object_mentions_any(v, remap)),
        _ => false,
    }
}

fn compress_unfiltered_streams_in_tx(
    tx: &mut DocumentTransaction<'_>,
) -> Result<u32, OptimizePreflightError> {
    let stream_ids: Vec<ObjectId> = tx
        .doc()
        .objects
        .iter()
        .filter_map(|(id, obj)| match obj {
            Object::Stream(s) if !s.dict.has(b"Filter") && s.content.len() > 32 => {
                // XMP /Metadata akışı PDF/A gereği sıkıştırılmamış düz XML kalmalıdır
                let is_metadata = s.dict.get(b"Type").and_then(|o| o.as_name()).ok()
                    == Some(b"Metadata")
                    || s.dict.get(b"Subtype").and_then(|o| o.as_name()).ok() == Some(b"XML");
                let is_xref = matches!(
                    s.dict.get(b"Type").and_then(|o| o.as_name()).ok(),
                    Some(b"XRef") | Some(b"ObjStm")
                );
                if is_metadata || is_xref {
                    None
                } else {
                    Some(*id)
                }
            }
            _ => None,
        })
        .collect();

    let mut compressed_count = 0u32;
    for id in stream_ids {
        let Ok(Object::Stream(stream)) = tx.doc().get_object(id) else {
            continue;
        };
        let compressed = flate_compress(&stream.content)?;
        if compressed.len() + 2 < stream.content.len() {
            let mut new_dict = stream.dict.clone();
            new_dict.set("Filter", Object::Name(b"FlateDecode".to_vec()));
            new_dict.set("Length", Object::Integer(compressed.len() as i64));
            tx.set_object(id, Stream::new(new_dict, compressed));
            compressed_count += 1;
        }
    }
    Ok(compressed_count)
}

fn collect_refs_from_obj(obj: &Object, queue: &mut Vec<ObjectId>) {
    match obj {
        Object::Reference(id) => queue.push(*id),
        Object::Array(arr) => {
            for item in arr {
                collect_refs_from_obj(item, queue);
            }
        }
        Object::Dictionary(dict) => {
            for (_, val) in dict.iter() {
                collect_refs_from_obj(val, queue);
            }
        }
        Object::Stream(stream) => {
            for (_, val) in stream.dict.iter() {
                collect_refs_from_obj(val, queue);
            }
        }
        _ => {}
    }
}

pub(crate) fn prune_unreachable_objects_in_tx(tx: &mut DocumentTransaction<'_>) -> u32 {
    let mut visited: HashSet<ObjectId> = HashSet::new();
    let mut queue: Vec<ObjectId> = Vec::new();

    for (_, val) in tx.doc().trailer.iter() {
        collect_refs_from_obj(val, &mut queue);
    }

    while let Some(id) = queue.pop() {
        if !visited.insert(id) {
            continue;
        }
        if let Some(obj) = tx.doc().objects.get(&id) {
            collect_refs_from_obj(obj, &mut queue);
        }
    }

    let unreachable: Vec<ObjectId> = tx
        .doc()
        .objects
        .keys()
        .filter(|id| !visited.contains(id))
        .copied()
        .collect();
    let count = unreachable.len() as u32;
    for id in unreachable {
        tx.remove_object(id);
    }
    count
}
