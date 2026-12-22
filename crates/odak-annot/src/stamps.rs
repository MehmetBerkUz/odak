use chrono::Local;
use lopdf::{Dictionary, Object};
use odak_core::{encode_pdf_date, pdf_text_object, PdfSession};
use odak_fonts::FontRegistry;
use odak_tr_locale::normalize_nfc;
use serde::{Deserialize, Serialize};

use crate::appearance::{build_dynamic_stamp_appearance, build_image_stamp_appearance};
use crate::crud::{
    append_page_annot, new_nm_uuid, read_single_record, rect_array, rgb_array, set_ap_normal,
};
use crate::error::AnnotError;
use crate::model::{AnnotationRecord, DynamicStampPreset};

/// Türkçe dinamik damga ekleme isteği.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DynamicStampRequest {
    pub page_number: u32,
    pub preset: DynamicStampPreset,
    pub title_override: Option<String>,
    pub reviewer_name: Option<String>,
    pub include_datetime: bool,
    pub rect: [f32; 4],
    pub color_rgb: Option<[f32; 3]>,
    pub opacity: f32,
    pub angle_deg: f32,
    pub author: String,
    pub contents: Option<String>,
}

/// Özel yerel görsel damga ekleme isteği.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImageStampRequest {
    pub page_number: u32,
    pub image_bytes: Vec<u8>,
    pub filename: String,
    pub rect: [f32; 4],
    pub opacity: f32,
    pub angle_deg: f32,
    pub author: String,
    pub contents: Option<String>,
}

/// Sayfaya Türkçe dinamik damga ("Onaylandı", "Taslak", "İncelendi" vb.) ekler.
pub fn add_dynamic_stamp(
    session: &mut PdfSession,
    font_registry: &FontRegistry,
    req: &DynamicStampRequest,
) -> Result<AnnotationRecord, AnnotError> {
    let page_id = session.page_object_id(req.page_number)?;
    let color_rgb = req.color_rgb.unwrap_or_else(|| req.preset.default_rgb());
    let author_nfc = normalize_nfc(&req.author);
    let now_pdf = encode_pdf_date(Local::now());
    let nm = new_nm_uuid();

    let created_id = session.apply_mutation_with::<_, _, AnnotError>("Dinamik damga ekle", |tx| {
        let (ap_id, final_rect, auto_summary) = build_dynamic_stamp_appearance(
            tx,
            font_registry,
            req.preset,
            req.title_override.as_deref(),
            req.reviewer_name.as_deref(),
            req.include_datetime,
            req.rect,
            color_rgb,
            req.opacity,
            req.angle_deg,
        )?;

        let contents_nfc = normalize_nfc(
            req.contents
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(&auto_summary),
        );
        let title_label = normalize_nfc(
            req.title_override
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| req.preset.default_title_tr()),
        );

        let mut dict = Dictionary::new();
        dict.set("Type", Object::Name(b"Annot".to_vec()));
        dict.set("Subtype", Object::Name(b"Stamp".to_vec()));
        dict.set(
            "Name",
            Object::Name(req.preset.pdf_stamp_name().as_bytes().to_vec()),
        );
        dict.set("OdakStampTitle", pdf_text_object(&title_label));
        dict.set("Rect", rect_array(final_rect));
        dict.set("NM", pdf_text_object(&nm));
        dict.set("P", Object::Reference(page_id));
        dict.set("F", Object::Integer(4));
        dict.set("C", rgb_array(color_rgb));
        dict.set("CA", Object::Real(req.opacity.clamp(0.05, 1.0) as f64));
        dict.set("T", pdf_text_object(&author_nfc));
        dict.set("Subj", pdf_text_object("Damga"));
        dict.set("Contents", pdf_text_object(&contents_nfc));
        dict.set("CreationDate", pdf_text_object(&now_pdf));
        dict.set("M", pdf_text_object(&now_pdf));
        set_ap_normal(&mut dict, ap_id);

        let id = tx.add_object(dict);
        append_page_annot(tx, page_id, id)?;
        Ok(id)
    })?;

    read_single_record(&session.doc, req.page_number, created_id)
}

/// Sayfaya özel yerel görsel damga (PNG/JPEG/BMP/WebP/TIFF) ekler.
pub fn add_image_stamp(
    session: &mut PdfSession,
    req: &ImageStampRequest,
) -> Result<AnnotationRecord, AnnotError> {
    let page_id = session.page_object_id(req.page_number)?;
    let author_nfc = normalize_nfc(&req.author);
    let fname_nfc = normalize_nfc(&req.filename);
    let contents_nfc = normalize_nfc(
        req.contents
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(&fname_nfc),
    );
    let now_pdf = encode_pdf_date(Local::now());
    let nm = new_nm_uuid();

    let created_id =
        session.apply_mutation_with::<_, _, AnnotError>("Görsel damga ekle", |tx| {
            let (ap_id, final_rect) = build_image_stamp_appearance(
                tx,
                &req.image_bytes,
                req.rect,
                req.opacity,
                req.angle_deg,
            )?;

            let mut dict = Dictionary::new();
            dict.set("Type", Object::Name(b"Annot".to_vec()));
            dict.set("Subtype", Object::Name(b"Stamp".to_vec()));
            dict.set("Name", Object::Name(b"OdakImageStamp".to_vec()));
            dict.set("OdakStampTitle", pdf_text_object(&fname_nfc));
            dict.set("Rect", rect_array(final_rect));
            dict.set("NM", pdf_text_object(&nm));
            dict.set("P", Object::Reference(page_id));
            dict.set("F", Object::Integer(4));
            dict.set("CA", Object::Real(req.opacity.clamp(0.05, 1.0) as f64));
            dict.set("T", pdf_text_object(&author_nfc));
            dict.set("Subj", pdf_text_object("Görsel Damga"));
            dict.set("Contents", pdf_text_object(&contents_nfc));
            dict.set("CreationDate", pdf_text_object(&now_pdf));
            dict.set("M", pdf_text_object(&now_pdf));
            set_ap_normal(&mut dict, ap_id);

            let id = tx.add_object(dict);
            append_page_annot(tx, page_id, id)?;
            Ok(id)
        })?;

    read_single_record(&session.doc, req.page_number, created_id)
}
