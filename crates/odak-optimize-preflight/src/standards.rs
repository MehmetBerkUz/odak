use std::collections::{HashMap, HashSet};
use std::path::Path;

use chrono::Utc;
use lopdf::content::{Content, Operation};
use lopdf::{Dictionary, Document, Object, ObjectId, SaveOptions, Stream, StringFormat};
use odak_core::{
    encode_pdf_date, object_to_text, pdf_text_object, save_document_atomic_with_options,
    DocumentTransaction, PdfSession,
};
use odak_fonts::FontRegistry;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::OptimizePreflightError;
use crate::flatten::{flatten_in_tx, FlattenOptions};
use crate::icc::{
    load_icc_bytes, set_output_intent_in_tx, ColorRenderingIntent, RgbToCmykConverter,
    DEFAULT_SRGB_FILENAME,
};
use crate::optimize::prune_unreachable_objects_in_tx;
use crate::pdf_util::{
    catalog_id, decode_stream_bytes, flate_compress, obj_to_f64, resolve_dict, resolve_obj,
    resolve_page_resources, resolve_rect,
};
use crate::preflight::{
    run_preflight_check, PreflightOptions, PreflightProfile, PreflightSummary,
};

/// Arşivlik PDF/A uyumluluk düzeyi.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum PdfAConformance {
    #[default]
    PdfA1b,
    PdfA2b,
    PdfA2u,
    PdfA3b,
}

impl PdfAConformance {
    pub fn part(self) -> &'static str {
        match self {
            Self::PdfA1b => "1",
            Self::PdfA2b | Self::PdfA2u => "2",
            Self::PdfA3b => "3",
        }
    }

    pub fn conformance_code(self) -> &'static str {
        match self {
            Self::PdfA1b | Self::PdfA2b | Self::PdfA3b => "B",
            Self::PdfA2u => "U",
        }
    }

    pub fn pdf_version(self) -> &'static str {
        match self {
            Self::PdfA1b => "1.4",
            Self::PdfA2b | Self::PdfA2u | Self::PdfA3b => "1.7",
        }
    }

    pub fn preflight_profile(self) -> PreflightProfile {
        match self {
            Self::PdfA1b => PreflightProfile::PdfA1b,
            Self::PdfA2b => PreflightProfile::PdfA2b,
            Self::PdfA2u => PreflightProfile::PdfA2u,
            Self::PdfA3b => PreflightProfile::PdfA3b,
        }
    }
}

/// PDF/A dönüştürme seçenekleri.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PdfAConvertOptions {
    pub conformance: PdfAConformance,
    pub flatten_annotations: bool,
    pub flatten_form_fields: bool,
    pub flatten_ocg_layers: bool,
    pub embed_standard_fonts: bool,
    pub custom_srgb_icc_path: Option<String>,
}

impl Default for PdfAConvertOptions {
    fn default() -> Self {
        Self {
            conformance: PdfAConformance::PdfA1b,
            flatten_annotations: false,
            flatten_form_fields: true,
            flatten_ocg_layers: true,
            embed_standard_fonts: true,
            custom_srgb_icc_path: None,
        }
    }
}

/// Baskı için PDF/X uyumluluk düzeyi.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum PdfXConformance {
    #[default]
    PdfX1a,
    PdfX3,
    PdfX4,
}

impl PdfXConformance {
    pub fn gts_version(self) -> &'static str {
        match self {
            Self::PdfX1a => "PDF/X-1a:2001",
            Self::PdfX3 => "PDF/X-3:2002",
            Self::PdfX4 => "PDF/X-4",
        }
    }

    pub fn pdf_version(self) -> &'static str {
        match self {
            Self::PdfX1a => "1.3",
            Self::PdfX3 => "1.4",
            Self::PdfX4 => "1.6",
        }
    }

    pub fn preflight_profile(self) -> PreflightProfile {
        match self {
            Self::PdfX1a => PreflightProfile::PdfX1a,
            Self::PdfX3 => PreflightProfile::PdfX3,
            Self::PdfX4 => PreflightProfile::PdfX4,
        }
    }
}

/// PDF/X (CMYK baskı) dönüştürme seçenekleri.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PdfXConvertOptions {
    pub conformance: PdfXConformance,
    pub rendering_intent: ColorRenderingIntent,
    pub convert_rgb_to_cmyk: bool,
    pub flatten_transparency: bool,
    pub flatten_annotations_and_forms: bool,
    pub bleed_mm: f32,
    pub output_condition_id: String,
    pub custom_cmyk_icc_path: Option<String>,
}

impl Default for PdfXConvertOptions {
    fn default() -> Self {
        Self {
            conformance: PdfXConformance::PdfX1a,
            rendering_intent: ColorRenderingIntent::Perceptual,
            convert_rgb_to_cmyk: true,
            flatten_transparency: true,
            flatten_annotations_and_forms: true,
            bleed_mm: 3.0,
            output_condition_id: "FOGRA39".to_string(),
            custom_cmyk_icc_path: None,
        }
    }
}

/// PDF/A, PDF/X veya Ön Kontrol Otomatik Düzeltme sonucu raporu.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StandardConversionReport {
    pub standard_label_tr: String,
    pub output_path: Option<String>,
    pub bytes_written: Option<u64>,
    pub fonts_embedded: u32,
    pub images_converted_to_cmyk: u32,
    pub vector_streams_converted_to_cmyk: u32,
    pub transparency_items_flattened: u32,
    pub trim_bleed_pages_updated: u32,
    pub actions_applied_tr: Vec<String>,
    pub preflight_after: PreflightSummary,
}

/// Belgeyi PDF/A-1b/2b/2u/3b standardına dönüştürür; isteğe bağlı olarak hedef dosyaya atomik kaydeder.
pub fn convert_to_pdf_a(
    session: &mut PdfSession,
    font_registry: &FontRegistry,
    options: &PdfAConvertOptions,
    save_to_path: Option<&Path>,
) -> Result<StandardConversionReport, OptimizePreflightError> {
    let (srgb_bytes, _) = load_icc_bytes(
        options.custom_srgb_icc_path.as_deref().map(Path::new),
        DEFAULT_SRGB_FILENAME,
    )?;

    let (fonts_embedded, transp_flattened, actions) = session.apply_mutation_with(
        format!("{} Dönüştürme", options.conformance.preflight_profile().label_tr()),
        |tx| {
            let mut actions: Vec<String> = Vec::new();
            let mut embedded_count = 0u32;
            let mut transp_count = 0u32;

            // 1. Gerekli düzleştirme (PDF/A-1b OCG yasaklar; form/açıklama isteğe bağlı)
            let must_flatten_ocg =
                options.flatten_ocg_layers || options.conformance == PdfAConformance::PdfA1b;
            if options.flatten_annotations || options.flatten_form_fields || must_flatten_ocg {
                let flat_opts = FlattenOptions {
                    flatten_annotations: options.flatten_annotations,
                    flatten_stamps: options.flatten_annotations,
                    flatten_form_fields: options.flatten_form_fields,
                    flatten_ocg_layers: must_flatten_ocg,
                    preserve_links: true,
                    page_range: None,
                };
                let flat_rep = flatten_in_tx(tx, font_registry, &flat_opts)?;
                if flat_rep.pages_modified > 0
                    || flat_rep.acroform_removed
                    || flat_rep.ocproperties_removed
                {
                    actions.push(format!(
                        "Etkileşimli öğeler/katmanlar düzleştirildi ({} sayfa).",
                        flat_rep.pages_modified
                    ));
                }
            }

            // 2. PDF/A-1b için saydamlık düzleştirme (/SMask beyaz zemine harmanlanır, ca/CA=1.0, /Group kaldırılır)
            if options.conformance == PdfAConformance::PdfA1b {
                transp_count = flatten_transparency_in_tx(tx)?;
                if transp_count > 0 {
                    actions.push(format!(
                        "PDF/A-1b uyumluluğu için {transp_count} saydamlık nesnesi düzleştirildi."
                    ));
                }
            }

            // 3. Gömülü olmayan Standard-14 yazı tiplerini yerel TrueType ile göm
            if options.embed_standard_fonts {
                embedded_count = embed_unembedded_fonts_in_tx(tx, font_registry)?;
                if embedded_count > 0 {
                    actions.push(format!(
                        "{embedded_count} gömülmemiş yazı tipi yerel Unicode TTF ile gömüldü."
                    ));
                }
            }

            // 4. /OutputIntents (sRGB IEC61966-2.1, /S /GTS_PDFA1)
            set_output_intent_in_tx(
                tx,
                "GTS_PDFA1",
                "sRGB IEC61966-2.1",
                "sRGB IEC61966-2.1",
                "http://www.color.org",
                "sRGB IEC61966-2.1 (OdakPDF)",
                &srgb_bytes,
                3,
                "DeviceRGB",
            )?;
            actions.push("sRGB IEC61966-2.1 ICC profili /OutputIntents olarak gömüldü.".into());

            // 5. Trailer /ID, /Info ve sıkıştırılmamış XMP /Metadata
            ensure_trailer_id_in_tx(tx);
            let title = read_doc_title(tx.doc());
            let author = read_doc_author(tx.doc());
            let iso_now = Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string();
            update_info_dict_in_tx(tx, &title, &author, None)?;

            let xmp = build_pdfa_xmp_packet(options.conformance, &title, &author, &iso_now);
            set_xmp_metadata_in_tx(tx, &xmp)?;
            actions.push(format!(
                "PDF/A-{}{} uyumlu UTF-8 XMP üstverisi eklendi.",
                options.conformance.part(),
                options.conformance.conformance_code()
            ));

            // 6. JS / OpenAction temizliği ve erişilemeyen nesnelerin budanması
            strip_javascript_actions_in_tx(tx)?;
            prune_unreachable_objects_in_tx(tx);

            Ok::<(u32, u32, Vec<String>), OptimizePreflightError>((
                embedded_count,
                transp_count,
                actions,
            ))
        },
    )?;

    session.doc.version = options.conformance.pdf_version().to_string();

    let (output_path, bytes_written) = if let Some(path) = save_to_path {
        let save_opts = SaveOptions::builder()
            .use_object_streams(options.conformance != PdfAConformance::PdfA1b)
            .use_xref_streams(options.conformance != PdfAConformance::PdfA1b)
            .build();
        let saved = save_document_atomic_with_options(&mut session.doc, path, Some(save_opts))?;
        (
            Some(saved.path.to_string_lossy().into_owned()),
            Some(saved.bytes_written),
        )
    } else {
        (None, None)
    };

    let preflight_after = run_preflight_check(
        &session.doc,
        &PreflightOptions {
            profile: options.conformance.preflight_profile(),
            min_image_dpi: 150,
            require_bleed_box: false,
        },
    )?;

    Ok(StandardConversionReport {
        standard_label_tr: options.conformance.preflight_profile().label_tr().to_string(),
        output_path,
        bytes_written,
        fonts_embedded,
        images_converted_to_cmyk: 0,
        vector_streams_converted_to_cmyk: 0,
        transparency_items_flattened: transp_flattened,
        trim_bleed_pages_updated: 0,
        actions_applied_tr: actions,
        preflight_after,
    })
}

/// Belgeyi baskıya hazır PDF/X-1a/3/4 standardına (CMYK + TrimBox/BleedBox + ICC OutputIntent) dönüştürür.
pub fn convert_to_pdf_x(
    session: &mut PdfSession,
    font_registry: &FontRegistry,
    options: &PdfXConvertOptions,
    save_to_path: Option<&Path>,
) -> Result<StandardConversionReport, OptimizePreflightError> {
    let converter = RgbToCmykConverter::new(
        None,
        options.custom_cmyk_icc_path.as_deref().map(Path::new),
        options.rendering_intent,
    )?;

    let must_cmyk = options.convert_rgb_to_cmyk || options.conformance == PdfXConformance::PdfX1a;
    let must_flatten_transp =
        options.flatten_transparency || options.conformance != PdfXConformance::PdfX4;
    let must_flatten_ocg = options.conformance == PdfXConformance::PdfX1a;

    let (fonts_embedded, imgs_cmyk, vecs_cmyk, transp_flattened, boxes_updated, actions) = session
        .apply_mutation_with(
            format!("{} Baskı Dönüştürme", options.conformance.gts_version()),
            |tx| {
                let mut actions: Vec<String> = Vec::new();

                // 1. Açıklama, damga, form ve (PDF/X-1a için) OCG katman düzleştirme
                if options.flatten_annotations_and_forms || must_flatten_ocg {
                    let flat_opts = FlattenOptions {
                        flatten_annotations: options.flatten_annotations_and_forms,
                        flatten_stamps: options.flatten_annotations_and_forms,
                        flatten_form_fields: options.flatten_annotations_and_forms,
                        flatten_ocg_layers: must_flatten_ocg,
                        preserve_links: false,
                        page_range: None,
                    };
                    let flat_rep = flatten_in_tx(tx, font_registry, &flat_opts)?;
                    if flat_rep.pages_modified > 0
                        || flat_rep.acroform_removed
                        || flat_rep.ocproperties_removed
                    {
                        actions.push(format!(
                            "Baskı tutarlılığı için açıklama/form/katmanlar düzleştirildi ({} sayfa).",
                            flat_rep.pages_modified
                        ));
                    }
                }

                // 2. Saydamlık düzleştirme (PDF/X-1a ve PDF/X-3 zorunlu; CMYK dönüşümünden önce yapılır)
                let transp_count = if must_flatten_transp {
                    let c = flatten_transparency_in_tx(tx)?;
                    if c > 0 {
                        actions.push(format!("{c} saydamlık ögesi beyaz zeminle düzleştirildi."));
                    }
                    c
                } else {
                    0
                };

                // 3. ICC tabanlı RGB -> CMYK renk dönüşümü (görseller + içerik/form vektör akışları)
                let (imgs_conv, vecs_conv) = if must_cmyk {
                    let imgs = convert_all_rgb_images_to_cmyk_in_tx(tx, &converter)?;
                    let vecs = convert_all_streams_rgb_to_cmyk_in_tx(tx, &converter)?;
                    if imgs > 0 || vecs > 0 {
                        actions.push(format!(
                            "moxcms ICC motoruyla {imgs} görsel ve {vecs} içerik akışı CMYK uzayına çevrildi."
                        ));
                    }
                    (imgs, vecs)
                } else {
                    (0, 0)
                };

                // 4. Yazı tipi gömme
                let embedded_count = embed_unembedded_fonts_in_tx(tx, font_registry)?;
                if embedded_count > 0 {
                    actions.push(format!(
                        "{embedded_count} gömülmemiş yazı tipi yerel Unicode TTF ile gömüldü."
                    ));
                }

                // 5. TrimBox / BleedBox tanımlama
                let boxes = ensure_trim_and_bleed_boxes_in_tx(tx, options.bleed_mm)?;
                if boxes > 0 {
                    actions.push(format!(
                        "{boxes} sayfada TrimBox ve {:.1} mm BleedBox ayarlandı.",
                        options.bleed_mm.max(0.0)
                    ));
                }

                // 6. CMYK /OutputIntents (/S /GTS_PDFX)
                let oc_id = if options.output_condition_id.trim().is_empty() {
                    "FOGRA39"
                } else {
                    options.output_condition_id.trim()
                };
                set_output_intent_in_tx(
                    tx,
                    "GTS_PDFX",
                    oc_id,
                    converter.cmyk_profile_name(),
                    "http://www.color.org",
                    &format!("{} (OdakPDF)", converter.cmyk_profile_name()),
                    converter.cmyk_profile_bytes(),
                    4,
                    "DeviceCMYK",
                )?;
                actions.push(format!(
                    "CMYK ICC profili ({oc_id}) /OutputIntents olarak gömüldü."
                ));

                // 7. Trailer /ID, /Info (/GTS_PDFXVersion, /Trapped /False) ve XMP /Metadata
                ensure_trailer_id_in_tx(tx);
                let title = read_doc_title(tx.doc());
                let author = read_doc_author(tx.doc());
                let iso_now = Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string();
                update_info_dict_in_tx(
                    tx,
                    &title,
                    &author,
                    Some(options.conformance.gts_version()),
                )?;

                let xmp = build_pdfx_xmp_packet(options.conformance, &title, &author, &iso_now);
                set_xmp_metadata_in_tx(tx, &xmp)?;
                actions.push(format!(
                    "{} uyumlu XMP üstverisi eklendi.",
                    options.conformance.gts_version()
                ));

                strip_javascript_actions_in_tx(tx)?;
                prune_unreachable_objects_in_tx(tx);

                Ok::<(u32, u32, u32, u32, u32, Vec<String>), OptimizePreflightError>((
                    embedded_count,
                    imgs_conv,
                    vecs_conv,
                    transp_count,
                    boxes,
                    actions,
                ))
            },
        )?;

    session.doc.version = options.conformance.pdf_version().to_string();

    let (output_path, bytes_written) = if let Some(path) = save_to_path {
        let save_opts = SaveOptions::builder()
            .use_object_streams(options.conformance == PdfXConformance::PdfX4)
            .use_xref_streams(options.conformance == PdfXConformance::PdfX4)
            .build();
        let saved = save_document_atomic_with_options(&mut session.doc, path, Some(save_opts))?;
        (
            Some(saved.path.to_string_lossy().into_owned()),
            Some(saved.bytes_written),
        )
    } else {
        (None, None)
    };

    let preflight_after = run_preflight_check(
        &session.doc,
        &PreflightOptions {
            profile: options.conformance.preflight_profile(),
            min_image_dpi: 150,
            require_bleed_box: true,
        },
    )?;

    Ok(StandardConversionReport {
        standard_label_tr: options.conformance.preflight_profile().label_tr().to_string(),
        output_path,
        bytes_written,
        fonts_embedded,
        images_converted_to_cmyk: imgs_cmyk,
        vector_streams_converted_to_cmyk: vecs_cmyk,
        transparency_items_flattened: transp_flattened,
        trim_bleed_pages_updated: boxes_updated,
        actions_applied_tr: actions,
        preflight_after,
    })
}

/// Seçilen Ön Kontrol profilindeki otomatik düzeltilebilir tüm sorunları giderir ve yeniden denetler.
pub fn apply_preflight_autofix(
    session: &mut PdfSession,
    font_registry: &FontRegistry,
    profile: PreflightProfile,
) -> Result<StandardConversionReport, OptimizePreflightError> {
    match profile {
        PreflightProfile::PdfA1b => convert_to_pdf_a(
            session,
            font_registry,
            &PdfAConvertOptions {
                conformance: PdfAConformance::PdfA1b,
                ..PdfAConvertOptions::default()
            },
            None,
        ),
        PreflightProfile::PdfA2b => convert_to_pdf_a(
            session,
            font_registry,
            &PdfAConvertOptions {
                conformance: PdfAConformance::PdfA2b,
                ..PdfAConvertOptions::default()
            },
            None,
        ),
        PreflightProfile::PdfA2u => convert_to_pdf_a(
            session,
            font_registry,
            &PdfAConvertOptions {
                conformance: PdfAConformance::PdfA2u,
                ..PdfAConvertOptions::default()
            },
            None,
        ),
        PreflightProfile::PdfA3b => convert_to_pdf_a(
            session,
            font_registry,
            &PdfAConvertOptions {
                conformance: PdfAConformance::PdfA3b,
                ..PdfAConvertOptions::default()
            },
            None,
        ),
        PreflightProfile::PdfX1a => convert_to_pdf_x(
            session,
            font_registry,
            &PdfXConvertOptions {
                conformance: PdfXConformance::PdfX1a,
                ..PdfXConvertOptions::default()
            },
            None,
        ),
        PreflightProfile::PdfX3 => convert_to_pdf_x(
            session,
            font_registry,
            &PdfXConvertOptions {
                conformance: PdfXConformance::PdfX3,
                ..PdfXConvertOptions::default()
            },
            None,
        ),
        PreflightProfile::PdfX4 => convert_to_pdf_x(
            session,
            font_registry,
            &PdfXConvertOptions {
                conformance: PdfXConformance::PdfX4,
                convert_rgb_to_cmyk: false,
                flatten_transparency: false,
                ..PdfXConvertOptions::default()
            },
            None,
        ),
        PreflightProfile::GeneralPrint => {
            let (fonts_embedded, boxes_updated, actions) =
                session.apply_mutation_with("Genel Baskı Otomatik Düzeltme", |tx| {
                    let mut actions = Vec::new();
                    let fe = embed_unembedded_fonts_in_tx(tx, font_registry)?;
                    if fe > 0 {
                        actions.push(format!("{fe} yazı tipi gömüldü."));
                    }
                    let bu = ensure_trim_and_bleed_boxes_in_tx(tx, 3.0)?;
                    if bu > 0 {
                        actions.push(format!("{bu} sayfada TrimBox/BleedBox tanımlandı."));
                    }
                    Ok::<(u32, u32, Vec<String>), OptimizePreflightError>((fe, bu, actions))
                })?;
            let preflight_after = run_preflight_check(
                &session.doc,
                &PreflightOptions {
                    profile: PreflightProfile::GeneralPrint,
                    min_image_dpi: 150,
                    require_bleed_box: false,
                },
            )?;
            Ok(StandardConversionReport {
                standard_label_tr: profile.label_tr().to_string(),
                output_path: None,
                bytes_written: None,
                fonts_embedded,
                images_converted_to_cmyk: 0,
                vector_streams_converted_to_cmyk: 0,
                transparency_items_flattened: 0,
                trim_bleed_pages_updated: boxes_updated,
                actions_applied_tr: actions,
                preflight_after,
            })
        }
    }
}

/// Saydamlık nesnelerini (Image /SMask beyaz zemine harmanlama, ExtGState ca/CA=1.0 BM=Normal SMask=None,
/// Page ve Form /Group /S /Transparency temizliği) kaldırır.
fn flatten_transparency_in_tx(
    tx: &mut DocumentTransaction<'_>,
) -> Result<u32, OptimizePreflightError> {
    let mut flattened = 0u32;

    // 1. Sayfa /Group /S /Transparency kaldır
    let page_ids: Vec<ObjectId> = tx.doc().get_pages().values().copied().collect();
    for page_id in page_ids {
        let has_transp_group = tx
            .doc()
            .get_dictionary(page_id)
            .ok()
            .and_then(|d| d.get(b"Group").ok())
            .and_then(|o| resolve_dict(tx.doc(), o).ok())
            .and_then(|g| g.get(b"S").and_then(|o| o.as_name()).ok())
            == Some(b"Transparency");
        if has_transp_group {
            if let Ok(obj) = tx.get_object_mut(page_id) {
                if let Ok(d) = obj.as_dict_mut() {
                    d.remove(b"Group");
                    flattened += 1;
                }
            }
        }
    }

    // 2. Tüm dolaylı nesneleri tara: Image /SMask, Form /Group, ExtGState sözlükleri
    let all_ids: Vec<ObjectId> = tx.doc().objects.keys().copied().collect();
    for id in all_ids {
        let obj_clone = match tx.doc().objects.get(&id) {
            Some(o) => o.clone(),
            None => continue,
        };
        match obj_clone {
            Object::Stream(mut stream) => {
                let subtype = stream.dict.get(b"Subtype").and_then(|o| o.as_name()).ok();
                if subtype == Some(b"Image") && stream.dict.has(b"SMask") {
                    if let Some(blended) = composite_image_smask_over_white(tx.doc(), &stream)? {
                        tx.set_object(id, Object::Stream(blended));
                    } else {
                        stream.dict.remove(b"SMask");
                        tx.set_object(id, Object::Stream(stream));
                    }
                    flattened += 1;
                } else if subtype == Some(b"Form") {
                    let mut changed = false;
                    if let Ok(group_obj) = stream.dict.get(b"Group") {
                        if resolve_dict(tx.doc(), group_obj)
                            .ok()
                            .and_then(|g| g.get(b"S").and_then(|o| o.as_name()).ok())
                            == Some(b"Transparency")
                        {
                            stream.dict.remove(b"Group");
                            changed = true;
                            flattened += 1;
                        }
                    }
                    if let Ok(Object::Dictionary(res)) = stream.dict.get_mut(b"Resources") {
                        let c = sanitize_inline_extgstate_in_resources(res);
                        if c > 0 {
                            changed = true;
                            flattened += c;
                        }
                    }
                    if changed {
                        tx.set_object(id, Object::Stream(stream));
                    }
                }
            }
            Object::Dictionary(mut dict) => {
                let mut changed = false;
                let is_extgstate = dict.get(b"Type").and_then(|o| o.as_name()).ok()
                    == Some(b"ExtGState")
                    || dict.has(b"ca")
                    || dict.has(b"CA");
                if is_extgstate && sanitize_extgstate_dict(&mut dict) {
                    changed = true;
                    flattened += 1;
                }
                if dict.has(b"ExtGState") {
                    let c = sanitize_inline_extgstate_in_resources(&mut dict);
                    if c > 0 {
                        changed = true;
                        flattened += c;
                    }
                }
                if let Ok(Object::Dictionary(res)) = dict.get_mut(b"Resources") {
                    let c = sanitize_inline_extgstate_in_resources(res);
                    if c > 0 {
                        changed = true;
                        flattened += c;
                    }
                }
                if changed {
                    tx.set_object(id, Object::Dictionary(dict));
                }
            }
            _ => {}
        }
    }

    Ok(flattened)
}

fn sanitize_extgstate_dict(gs: &mut Dictionary) -> bool {
    let mut changed = false;
    if let Ok(ca) = gs.get(b"ca") {
        if obj_to_f64(ca).unwrap_or(1.0) < 0.999 {
            gs.set("ca", Object::Real(1.0));
            changed = true;
        }
    }
    if let Ok(ca) = gs.get(b"CA") {
        if obj_to_f64(ca).unwrap_or(1.0) < 0.999 {
            gs.set("CA", Object::Real(1.0));
            changed = true;
        }
    }
    if let Ok(bm) = gs.get(b"BM").and_then(|o| o.as_name()) {
        if bm != b"Normal" && bm != b"Compatible" {
            gs.set("BM", Object::Name(b"Normal".to_vec()));
            changed = true;
        }
    }
    if let Ok(smask) = gs.get(b"SMask") {
        if smask.as_name().ok() != Some(b"None") {
            gs.set("SMask", Object::Name(b"None".to_vec()));
            changed = true;
        }
    }
    changed
}

fn sanitize_inline_extgstate_in_resources(res: &mut Dictionary) -> u32 {
    let mut count = 0u32;
    if let Ok(Object::Dictionary(gs_map)) = res.get_mut(b"ExtGState") {
        for (_, val) in gs_map.iter_mut() {
            if let Object::Dictionary(gs) = val {
                if sanitize_extgstate_dict(gs) {
                    count += 1;
                }
            }
        }
    }
    count
}

fn composite_image_smask_over_white(
    doc: &Document,
    stream: &Stream,
) -> Result<Option<Stream>, OptimizePreflightError> {
    let Ok(smask_id) = stream.dict.get(b"SMask").and_then(|o| o.as_reference()) else {
        return Ok(None);
    };
    let Ok(Object::Stream(smask_stream)) = doc.get_object(smask_id) else {
        return Ok(None);
    };
    let w = stream.dict.get(b"Width").and_then(|o| o.as_i64()).unwrap_or(0) as usize;
    let h = stream.dict.get(b"Height").and_then(|o| o.as_i64()).unwrap_or(0) as usize;
    if w == 0 || h == 0 {
        return Ok(None);
    }
    let alpha = decode_stream_bytes(smask_stream)?;
    if alpha.len() != w * h {
        return Ok(None);
    }

    let raw_rgb = match stream
        .dict
        .get(b"Filter")
        .and_then(|o| o.as_name())
        .ok()
    {
        Some(b"DCTDecode") => {
            let Ok(img) = image::load_from_memory(&stream.content) else {
                return Ok(None);
            };
            img.to_rgb8().into_raw()
        }
        _ => decode_stream_bytes(stream)?,
    };

    let channels = if raw_rgb.len() == w * h * 3 {
        3
    } else if raw_rgb.len() == w * h {
        1
    } else {
        return Ok(None);
    };

    let mut out = vec![0u8; raw_rgb.len()];
    for i in 0..(w * h) {
        let a = alpha[i] as f32 / 255.0;
        let inv = 1.0 - a;
        for c in 0..channels {
            let fg = raw_rgb[i * channels + c] as f32;
            let blended = (fg * a + 255.0 * inv).round().clamp(0.0, 255.0) as u8;
            out[i * channels + c] = blended;
        }
    }

    let compressed = flate_compress(&out)?;
    let mut dict = stream.dict.clone();
    dict.remove(b"SMask");
    dict.remove(b"DecodeParms");
    dict.set("BitsPerComponent", Object::Integer(8));
    dict.set("Filter", Object::Name(b"FlateDecode".to_vec()));
    dict.set("Length", Object::Integer(compressed.len() as i64));
    Ok(Some(Stream::new(dict, compressed)))
}

/// Belgedeki tüm RGB görsel XObject'leri `moxcms` ICC profiliyle DeviceCMYK'ye dönüştürür.
fn convert_all_rgb_images_to_cmyk_in_tx(
    tx: &mut DocumentTransaction<'_>,
    converter: &RgbToCmykConverter,
) -> Result<u32, OptimizePreflightError> {
    let image_ids: Vec<ObjectId> = tx
        .doc()
        .objects
        .iter()
        .filter_map(|(id, obj)| match obj {
            Object::Stream(s)
                if s.dict.get(b"Subtype").and_then(|o| o.as_name()).ok() == Some(b"Image") =>
            {
                Some(*id)
            }
            _ => None,
        })
        .collect();

    let mut converted = 0u32;
    for img_id in image_ids {
        let (is_rgb, w, h, rgb_bytes, orig_dict) = {
            let Ok(Object::Stream(s)) = tx.doc().get_object(img_id) else {
                continue;
            };
            if s.dict.get(b"ImageMask").and_then(|o| o.as_bool()).unwrap_or(false) {
                continue;
            }
            let cs_is_rgb = is_colorspace_rgb(tx.doc(), s.dict.get(b"ColorSpace").ok());
            if !cs_is_rgb {
                continue;
            }
            let w = s.dict.get(b"Width").and_then(|o| o.as_i64()).unwrap_or(0) as usize;
            let h = s.dict.get(b"Height").and_then(|o| o.as_i64()).unwrap_or(0) as usize;
            if w == 0 || h == 0 {
                continue;
            }
            let is_jpeg = s
                .dict
                .get(b"Filter")
                .and_then(|o| o.as_name())
                .ok()
                == Some(b"DCTDecode");
            let rgb = if is_jpeg {
                match image::load_from_memory(&s.content) {
                    Ok(img) => img.to_rgb8().into_raw(),
                    Err(_) => continue,
                }
            } else {
                let raw = decode_stream_bytes(s)?;
                if raw.len() != w * h * 3 {
                    continue;
                }
                raw
            };
            (true, w, h, rgb, s.dict.clone())
        };

        if !is_rgb || rgb_bytes.len() != w * h * 3 {
            continue;
        }
        let cmyk_bytes = converter.rgb8_slice_to_cmyk8(&rgb_bytes)?;
        let compressed = flate_compress(&cmyk_bytes)?;
        let mut new_dict = orig_dict;
        new_dict.set("ColorSpace", Object::Name(b"DeviceCMYK".to_vec()));
        new_dict.set("BitsPerComponent", Object::Integer(8));
        new_dict.set("Filter", Object::Name(b"FlateDecode".to_vec()));
        new_dict.remove(b"DecodeParms");
        new_dict.remove(b"Decode");
        new_dict.set("Length", Object::Integer(compressed.len() as i64));
        tx.set_object(img_id, Stream::new(new_dict, compressed));
        converted += 1;
    }

    Ok(converted)
}

fn is_colorspace_rgb(doc: &Document, cs: Option<&Object>) -> bool {
    let Some(obj) = cs else {
        return false;
    };
    let Ok(resolved) = resolve_obj(doc, obj) else {
        return false;
    };
    match resolved {
        Object::Name(n) => n == b"DeviceRGB" || n == b"CalRGB",
        Object::Array(arr) => match arr.first().and_then(|o| o.as_name().ok()) {
            Some(b"CalRGB") => true,
            Some(b"ICCBased") => arr
                .get(1)
                .and_then(|o| o.as_reference().ok())
                .and_then(|id| doc.get_object(id).ok())
                .and_then(|o| o.as_stream().ok())
                .and_then(|s| s.dict.get(b"N").and_then(|n| n.as_i64()).ok())
                == Some(3),
            _ => false,
        },
        _ => false,
    }
}

/// Sayfa içerik akışlarındaki ve Form XObject akışlarındaki `RG`, `rg`, `CS/SC(N)` RGB operatörlerini
/// `moxcms` ICC dönüştürücüyle `K` / `k` (DeviceCMYK) operatörlerine çevirir.
fn convert_all_streams_rgb_to_cmyk_in_tx(
    tx: &mut DocumentTransaction<'_>,
    converter: &RgbToCmykConverter,
) -> Result<u32, OptimizePreflightError> {
    let mut converted_streams = 0u32;

    // 1. Sayfa içerik akışları
    let page_ids: Vec<ObjectId> = tx.doc().get_pages().values().copied().collect();
    for page_id in page_ids {
        let raw = tx.doc().get_page_content(page_id);
        if raw.is_empty() {
            continue;
        }
        let Ok(content) = Content::decode(&raw) else {
            continue;
        };
        let res = resolve_page_resources(tx.doc(), page_id).unwrap_or_default();
        let (new_ops, changed) =
            rewrite_ops_rgb_to_cmyk(tx.doc(), &res, &content.operations, converter)?;
        if changed {
            let encoded = Content { operations: new_ops }.encode().map_err(|e| {
                OptimizePreflightError::StandardConversion(format!("CMYK akış hatası: {e}"))
            })?;
            let compressed = flate_compress(&encoded)?;
            let mut sdict = Dictionary::new();
            sdict.set("Filter", Object::Name(b"FlateDecode".to_vec()));
            let stream_id = tx.add_object(Stream::new(sdict, compressed));
            if let Ok(obj) = tx.get_object_mut(page_id) {
                if let Ok(page_dict) = obj.as_dict_mut() {
                    page_dict.set("Contents", Object::Reference(stream_id));
                }
            }
            converted_streams += 1;
        }
    }

    // 2. Form XObject akışları
    let form_ids: Vec<ObjectId> = tx
        .doc()
        .objects
        .iter()
        .filter_map(|(id, obj)| match obj {
            Object::Stream(s)
                if s.dict.get(b"Subtype").and_then(|o| o.as_name()).ok() == Some(b"Form") =>
            {
                Some(*id)
            }
            _ => None,
        })
        .collect();

    for fid in form_ids {
        let (raw, orig_dict, form_res) = match tx.doc().get_object(fid) {
            Ok(Object::Stream(s)) => {
                let r = s
                    .dict
                    .get(b"Resources")
                    .ok()
                    .and_then(|o| resolve_dict(tx.doc(), o).ok())
                    .cloned()
                    .unwrap_or_default();
                (decode_stream_bytes(s)?, s.dict.clone(), r)
            }
            _ => continue,
        };
        let Ok(content) = Content::decode(&raw) else {
            continue;
        };
        let (new_ops, changed) =
            rewrite_ops_rgb_to_cmyk(tx.doc(), &form_res, &content.operations, converter)?;
        if changed {
            let encoded = Content { operations: new_ops }.encode().map_err(|e| {
                OptimizePreflightError::StandardConversion(format!("Form CMYK akış hatası: {e}"))
            })?;
            let compressed = flate_compress(&encoded)?;
            let mut new_dict = orig_dict;
            new_dict.set("Filter", Object::Name(b"FlateDecode".to_vec()));
            new_dict.remove(b"DecodeParms");
            tx.set_object(fid, Stream::new(new_dict, compressed));
            converted_streams += 1;
        }
    }

    Ok(converted_streams)
}

fn named_cs_is_rgb(doc: &Document, res: &Dictionary, cs_name: &[u8]) -> bool {
    if cs_name == b"DeviceRGB" || cs_name == b"CalRGB" {
        return true;
    }
    res.get(b"ColorSpace")
        .ok()
        .and_then(|o| resolve_dict(doc, o).ok())
        .and_then(|cs_map| cs_map.get(cs_name).ok())
        .map(|entry| is_colorspace_rgb(doc, Some(entry)))
        .unwrap_or(false)
}

fn rewrite_ops_rgb_to_cmyk(
    doc: &Document,
    res: &Dictionary,
    ops: &[Operation],
    converter: &RgbToCmykConverter,
) -> Result<(Vec<Operation>, bool), OptimizePreflightError> {
    let mut out = Vec::with_capacity(ops.len());
    let mut changed = false;
    let mut stroke_is_rgb = false;
    let mut fill_is_rgb = false;

    for op in ops {
        match op.operator.as_str() {
            "RG" if op.operands.len() == 3 => {
                let r = obj_to_f64(&op.operands[0]).unwrap_or(0.0) as f32;
                let g = obj_to_f64(&op.operands[1]).unwrap_or(0.0) as f32;
                let b = obj_to_f64(&op.operands[2]).unwrap_or(0.0) as f32;
                let cmyk = converter.rgb_f32_to_cmyk_f32(r, g, b)?;
                out.push(Operation::new(
                    "K",
                    vec![
                        Object::Real(cmyk[0] as f64),
                        Object::Real(cmyk[1] as f64),
                        Object::Real(cmyk[2] as f64),
                        Object::Real(cmyk[3] as f64),
                    ],
                ));
                stroke_is_rgb = false;
                changed = true;
            }
            "rg" if op.operands.len() == 3 => {
                let r = obj_to_f64(&op.operands[0]).unwrap_or(0.0) as f32;
                let g = obj_to_f64(&op.operands[1]).unwrap_or(0.0) as f32;
                let b = obj_to_f64(&op.operands[2]).unwrap_or(0.0) as f32;
                let cmyk = converter.rgb_f32_to_cmyk_f32(r, g, b)?;
                out.push(Operation::new(
                    "k",
                    vec![
                        Object::Real(cmyk[0] as f64),
                        Object::Real(cmyk[1] as f64),
                        Object::Real(cmyk[2] as f64),
                        Object::Real(cmyk[3] as f64),
                    ],
                ));
                fill_is_rgb = false;
                changed = true;
            }
            "CS" => {
                if let Some(cs_name) = op.operands.first().and_then(|o| o.as_name().ok()) {
                    if named_cs_is_rgb(doc, res, cs_name) {
                        out.push(Operation::new(
                            "CS",
                            vec![Object::Name(b"DeviceCMYK".to_vec())],
                        ));
                        stroke_is_rgb = true;
                        changed = true;
                    } else {
                        stroke_is_rgb = false;
                        out.push(op.clone());
                    }
                } else {
                    out.push(op.clone());
                }
            }
            "cs" => {
                if let Some(cs_name) = op.operands.first().and_then(|o| o.as_name().ok()) {
                    if named_cs_is_rgb(doc, res, cs_name) {
                        out.push(Operation::new(
                            "cs",
                            vec![Object::Name(b"DeviceCMYK".to_vec())],
                        ));
                        fill_is_rgb = true;
                        changed = true;
                    } else {
                        fill_is_rgb = false;
                        out.push(op.clone());
                    }
                } else {
                    out.push(op.clone());
                }
            }
            "SC" | "SCN" if stroke_is_rgb && op.operands.len() == 3 => {
                let r = obj_to_f64(&op.operands[0]).unwrap_or(0.0) as f32;
                let g = obj_to_f64(&op.operands[1]).unwrap_or(0.0) as f32;
                let b = obj_to_f64(&op.operands[2]).unwrap_or(0.0) as f32;
                let cmyk = converter.rgb_f32_to_cmyk_f32(r, g, b)?;
                out.push(Operation::new(
                    op.operator.as_str(),
                    vec![
                        Object::Real(cmyk[0] as f64),
                        Object::Real(cmyk[1] as f64),
                        Object::Real(cmyk[2] as f64),
                        Object::Real(cmyk[3] as f64),
                    ],
                ));
                changed = true;
            }
            "sc" | "scn" if fill_is_rgb && op.operands.len() == 3 => {
                let r = obj_to_f64(&op.operands[0]).unwrap_or(0.0) as f32;
                let g = obj_to_f64(&op.operands[1]).unwrap_or(0.0) as f32;
                let b = obj_to_f64(&op.operands[2]).unwrap_or(0.0) as f32;
                let cmyk = converter.rgb_f32_to_cmyk_f32(r, g, b)?;
                out.push(Operation::new(
                    op.operator.as_str(),
                    vec![
                        Object::Real(cmyk[0] as f64),
                        Object::Real(cmyk[1] as f64),
                        Object::Real(cmyk[2] as f64),
                        Object::Real(cmyk[3] as f64),
                    ],
                ));
                changed = true;
            }
            _ => out.push(op.clone()),
        }
    }

    Ok((out, changed))
}

/// Gömülü olmayan Type1/TrueType (özellikle Standard-14 Helvetica/Times/Courier) yazı tiplerini
/// paketlenmiş Liberation TrueType dosyası + FontDescriptor + WinAnsi Widths + ToUnicode ile gömer.
fn embed_unembedded_fonts_in_tx(
    tx: &mut DocumentTransaction<'_>,
    font_registry: &FontRegistry,
) -> Result<u32, OptimizePreflightError> {
    let mut font_ids_to_fix: HashSet<ObjectId> = HashSet::new();
    for page_id in tx.doc().get_pages().values().copied() {
        let Some(res) = resolve_page_resources(tx.doc(), page_id) else {
            continue;
        };
        if let Ok(fonts_obj) = res.get(b"Font") {
            if let Ok(fonts) = resolve_dict(tx.doc(), fonts_obj) {
                for (_, v) in fonts.iter() {
                    if let Ok(fid) = v.as_reference() {
                        font_ids_to_fix.insert(fid);
                    }
                }
            }
        }
    }

    type EmbeddedFontStreamCache = HashMap<(String, bool, bool), (ObjectId, Vec<u8>, u32)>;
    let mut embedded_stream_cache: EmbeddedFontStreamCache = HashMap::new();
    let mut count = 0u32;

    for fid in font_ids_to_fix {
        let fdict = match tx.doc().get_dictionary(fid) {
            Ok(d) => d.clone(),
            Err(_) => continue,
        };
        let subtype = fdict.get(b"Subtype").and_then(|o| o.as_name()).ok();
        if matches!(subtype, Some(b"Type0") | Some(b"Type3")) {
            continue;
        }
        let already_embedded = fdict
            .get(b"FontDescriptor")
            .ok()
            .and_then(|o| resolve_dict(tx.doc(), o).ok())
            .map(|fd| fd.has(b"FontFile") || fd.has(b"FontFile2") || fd.has(b"FontFile3"))
            .unwrap_or(false);
        if already_embedded {
            continue;
        }

        let base_font = fdict
            .get(b"BaseFont")
            .and_then(|o| o.as_name())
            .map(|b| String::from_utf8_lossy(b).into_owned())
            .unwrap_or_else(|_| "Helvetica".to_string());

        let (family, bold, italic) = map_standard14_to_liberation(&base_font);
        let cache_key = (family.to_string(), bold, italic);

        let (font_file_id, ttf_bytes, face_index) =
            if let Some(cached) = embedded_stream_cache.get(&cache_key) {
                cached.clone()
            } else {
                let resolved = font_registry
                    .resolve_for_text(
                        family,
                        bold,
                        italic,
                        "ABCÇDEFGĞHIİJKLMNOÖPRSŞTUÜVYZabcçdefgğhıijklmnoöprsştuüvyz0123456789",
                    )
                    .map_err(|e| OptimizePreflightError::Font(e.to_string()))?;
                let compressed = flate_compress(&resolved.ttf_bytes)?;
                let mut ff_dict = Dictionary::new();
                ff_dict.set("Length1", Object::Integer(resolved.ttf_bytes.len() as i64));
                ff_dict.set("Filter", Object::Name(b"FlateDecode".to_vec()));
                let ff_id = tx.add_object(Stream::new(ff_dict, compressed));
                let entry = (ff_id, resolved.ttf_bytes.to_vec(), resolved.face_index);
                embedded_stream_cache.insert(cache_key, entry.clone());
                entry
            };

        let (widths, bbox, ascent, descent, cap_height) =
            extract_winansi_metrics(&ttf_bytes, face_index);

        let mut fd = Dictionary::new();
        fd.set("Type", Object::Name(b"FontDescriptor".to_vec()));
        fd.set("FontName", Object::Name(base_font.as_bytes().to_vec()));
        fd.set("Flags", Object::Integer(32));
        fd.set(
            "FontBBox",
            Object::Array(bbox.iter().map(|&v| Object::Integer(v)).collect()),
        );
        fd.set("ItalicAngle", Object::Integer(if italic { -12 } else { 0 }));
        fd.set("Ascent", Object::Integer(ascent));
        fd.set("Descent", Object::Integer(descent));
        fd.set("CapHeight", Object::Integer(cap_height));
        fd.set("StemV", Object::Integer(if bold { 120 } else { 80 }));
        fd.set("FontFile2", Object::Reference(font_file_id));
        let fd_id = tx.add_object(fd);

        let to_unicode_id = build_winansi_tounicode_in_tx(tx)?;

        let mut updated = fdict;
        updated.set("Type", Object::Name(b"Font".to_vec()));
        updated.set("Subtype", Object::Name(b"TrueType".to_vec()));
        updated.set("BaseFont", Object::Name(base_font.as_bytes().to_vec()));
        updated.set("FirstChar", Object::Integer(32));
        updated.set("LastChar", Object::Integer(255));
        updated.set(
            "Widths",
            Object::Array(widths.into_iter().map(Object::Integer).collect()),
        );
        if !updated.has(b"Encoding") {
            updated.set("Encoding", Object::Name(b"WinAnsiEncoding".to_vec()));
        }
        updated.set("FontDescriptor", Object::Reference(fd_id));
        updated.set("ToUnicode", Object::Reference(to_unicode_id));
        tx.set_object(fid, Object::Dictionary(updated));
        count += 1;
    }

    Ok(count)
}

fn map_standard14_to_liberation(base_font: &str) -> (&'static str, bool, bool) {
    let lower = base_font.to_ascii_lowercase();
    let bold = lower.contains("bold");
    let italic = lower.contains("italic") || lower.contains("oblique");
    if lower.contains("times") || lower.contains("serif") {
        ("Liberation Serif", bold, italic)
    } else if lower.contains("courier") || lower.contains("mono") {
        ("Liberation Mono", bold, italic)
    } else {
        ("Liberation Sans", bold, italic)
    }
}

fn extract_winansi_metrics(
    ttf_bytes: &[u8],
    face_index: u32,
) -> (Vec<i64>, [i64; 4], i64, i64, i64) {
    let Ok(face) = ttf_parser::Face::parse(ttf_bytes, face_index) else {
        return (vec![550; 224], [-200, -250, 1100, 950], 800, -200, 700);
    };
    let upem = face.units_per_em().max(1) as f64;
    let scale = 1000.0 / upem;
    let mut widths = Vec::with_capacity(224);
    for code in 32u8..=255u8 {
        let ch = winansi_byte_to_char(code);
        let w = face
            .glyph_index(ch)
            .and_then(|gid| face.glyph_hor_advance(gid))
            .map(|adv| ((adv as f64) * scale).round() as i64)
            .unwrap_or(550);
        widths.push(w);
    }
    let gb = face.global_bounding_box();
    let bbox = [
        (gb.x_min as f64 * scale).round() as i64,
        (gb.y_min as f64 * scale).round() as i64,
        (gb.x_max as f64 * scale).round() as i64,
        (gb.y_max as f64 * scale).round() as i64,
    ];
    let ascent = (face.ascender() as f64 * scale).round() as i64;
    let descent = (face.descender() as f64 * scale).round() as i64;
    let cap_height = (face.capital_height().unwrap_or(face.ascender()) as f64 * scale).round() as i64;
    (widths, bbox, ascent, descent, cap_height)
}

fn winansi_byte_to_char(b: u8) -> char {
    match b {
        0x80 => '\u{20AC}',
        0x82 => '\u{201A}',
        0x83 => '\u{0192}',
        0x84 => '\u{201E}',
        0x85 => '\u{2026}',
        0x86 => '\u{2020}',
        0x87 => '\u{2021}',
        0x88 => '\u{02C6}',
        0x89 => '\u{2030}',
        0x8A => '\u{0160}',
        0x8B => '\u{2039}',
        0x8C => '\u{0152}',
        0x8E => '\u{017D}',
        0x91 => '\u{2018}',
        0x92 => '\u{2019}',
        0x93 => '\u{201C}',
        0x94 => '\u{201D}',
        0x95 => '\u{2022}',
        0x96 => '\u{2013}',
        0x97 => '\u{2014}',
        0x98 => '\u{02DC}',
        0x99 => '\u{2122}',
        0x9A => '\u{0161}',
        0x9B => '\u{203A}',
        0x9C => '\u{0153}',
        0x9E => '\u{017E}',
        0x9F => '\u{0178}',
        other => other as char,
    }
}

fn build_winansi_tounicode_in_tx(
    tx: &mut DocumentTransaction<'_>,
) -> Result<ObjectId, OptimizePreflightError> {
    let mut cmap = String::from(
        "/CIDInit /ProcSet findresource begin\n\
         12 dict begin\n\
         begincmap\n\
         /CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n\
         /CMapName /OdakWinAnsiToUnicode def\n\
         /CMapType 2 def\n\
         1 begincodespacerange\n\
         <20> <FF>\n\
         endcodespacerange\n",
    );
    let codes: Vec<u8> = (32u8..=255u8).collect();
    for chunk in codes.chunks(90) {
        cmap.push_str(&format!("{} beginbfchar\n", chunk.len()));
        for &b in chunk {
            let u = winansi_byte_to_char(b) as u32;
            cmap.push_str(&format!("<{b:02X}> <{u:04X}>\n"));
        }
        cmap.push_str("endbfchar\n");
    }
    cmap.push_str("endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n");
    let compressed = flate_compress(cmap.as_bytes())?;
    let mut dict = Dictionary::new();
    dict.set("Filter", Object::Name(b"FlateDecode".to_vec()));
    Ok(tx.add_object(Stream::new(dict, compressed)))
}

fn ensure_trim_and_bleed_boxes_in_tx(
    tx: &mut DocumentTransaction<'_>,
    bleed_mm: f32,
) -> Result<u32, OptimizePreflightError> {
    let bleed_pt = (bleed_mm.clamp(0.0, 25.0) as f64) * 72.0 / 25.4;
    let page_ids: Vec<ObjectId> = tx.doc().get_pages().values().copied().collect();
    let mut updated = 0u32;

    for page_id in page_ids {
        let (has_trim, has_bleed, media, crop) = {
            let page = tx.doc().get_dictionary(page_id)?;
            let media = page
                .get(b"MediaBox")
                .ok()
                .and_then(|o| resolve_rect(tx.doc(), o))
                .unwrap_or([0.0, 0.0, 595.28, 841.89]);
            let crop = page
                .get(b"CropBox")
                .ok()
                .and_then(|o| resolve_rect(tx.doc(), o))
                .unwrap_or(media);
            (page.has(b"TrimBox"), page.has(b"BleedBox"), media, crop)
        };

        if !has_trim || !has_bleed {
            let trim = crop;
            let bleed = [
                (trim[0] - bleed_pt).max(media[0]),
                (trim[1] - bleed_pt).max(media[1]),
                (trim[2] + bleed_pt).min(media[2]),
                (trim[3] + bleed_pt).min(media[3]),
            ];
            let expanded_media = if bleed_pt > 0.0
                && (trim[0] - bleed_pt < media[0]
                    || trim[1] - bleed_pt < media[1]
                    || trim[2] + bleed_pt > media[2]
                    || trim[3] + bleed_pt > media[3])
            {
                Some([
                    trim[0] - bleed_pt,
                    trim[1] - bleed_pt,
                    trim[2] + bleed_pt,
                    trim[3] + bleed_pt,
                ])
            } else {
                None
            };

            if let Ok(obj) = tx.get_object_mut(page_id) {
                if let Ok(page_dict) = obj.as_dict_mut() {
                    if let Some(em) = expanded_media {
                        page_dict.set("MediaBox", rect_to_pdf_array(em));
                        page_dict.set("BleedBox", rect_to_pdf_array(em));
                    } else if !has_bleed {
                        page_dict.set("BleedBox", rect_to_pdf_array(bleed));
                    }
                    if !has_trim {
                        page_dict.set("TrimBox", rect_to_pdf_array(trim));
                    }
                }
            }
            updated += 1;
        }
    }
    Ok(updated)
}

fn rect_to_pdf_array(r: [f64; 4]) -> Object {
    Object::Array(vec![
        Object::Real(r[0]),
        Object::Real(r[1]),
        Object::Real(r[2]),
        Object::Real(r[3]),
    ])
}

fn ensure_trailer_id_in_tx(tx: &mut DocumentTransaction<'_>) {
    if tx.doc().trailer.get(b"ID").is_err() {
        let id_bytes = Uuid::new_v4().as_bytes().to_vec();
        let entry = Object::String(id_bytes.clone(), StringFormat::Hexadecimal);
        let entry2 = Object::String(id_bytes, StringFormat::Hexadecimal);
        tx.trailer_mut().set("ID", Object::Array(vec![entry, entry2]));
    }
}

fn read_doc_title(doc: &Document) -> String {
    doc.trailer
        .get(b"Info")
        .ok()
        .and_then(|o| resolve_dict(doc, o).ok())
        .and_then(|d| d.get(b"Title").ok())
        .and_then(object_to_text)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "OdakPDF Belgesi".to_string())
}

fn read_doc_author(doc: &Document) -> String {
    doc.trailer
        .get(b"Info")
        .ok()
        .and_then(|o| resolve_dict(doc, o).ok())
        .and_then(|d| d.get(b"Author").ok())
        .and_then(object_to_text)
        .unwrap_or_default()
}

fn update_info_dict_in_tx(
    tx: &mut DocumentTransaction<'_>,
    title: &str,
    author: &str,
    gts_pdfx_version: Option<&str>,
) -> Result<(), OptimizePreflightError> {
    let now_pdf = encode_pdf_date(chrono::Local::now());
    let info_id = tx.doc().trailer.get(b"Info").and_then(|o| o.as_reference()).ok();
    let mut dict = info_id
        .and_then(|id| tx.doc().get_dictionary(id).ok().cloned())
        .unwrap_or_default();

    dict.set("Title", pdf_text_object(title));
    if !author.is_empty() {
        dict.set("Author", pdf_text_object(author));
    }
    dict.set("Producer", pdf_text_object("OdakPDF"));
    dict.set("Creator", pdf_text_object("OdakPDF"));
    dict.set(
        "ModDate",
        Object::String(now_pdf.as_bytes().to_vec(), StringFormat::Literal),
    );
    if !dict.has(b"CreationDate") {
        dict.set(
            "CreationDate",
            Object::String(now_pdf.as_bytes().to_vec(), StringFormat::Literal),
        );
    }
    if let Some(pdfx_ver) = gts_pdfx_version {
        dict.set("GTS_PDFXVersion", pdf_text_object(pdfx_ver));
        if pdfx_ver.starts_with("PDF/X-1a") {
            dict.set("GTS_PDFXConformance", pdf_text_object("PDF/X-1a:2001"));
        }
        dict.set("Trapped", Object::Name(b"False".to_vec()));
    }

    if let Some(id) = info_id {
        tx.set_object(id, Object::Dictionary(dict));
    } else {
        let new_id = tx.add_object(dict);
        tx.trailer_mut().set("Info", Object::Reference(new_id));
    }
    Ok(())
}

fn set_xmp_metadata_in_tx(
    tx: &mut DocumentTransaction<'_>,
    xmp_xml: &str,
) -> Result<(), OptimizePreflightError> {
    let bytes = xmp_xml.as_bytes().to_vec();
    let mut dict = Dictionary::new();
    dict.set("Type", Object::Name(b"Metadata".to_vec()));
    dict.set("Subtype", Object::Name(b"XML".to_vec()));
    dict.set("Length", Object::Integer(bytes.len() as i64));
    // PDF/A gereği XMP akışı sıkıştırılmamış düz UTF-8 XML olmalıdır
    let meta_id = tx.add_object(Stream::new(dict, bytes));
    let root_id = catalog_id(tx.doc())?;
    if let Ok(obj) = tx.get_object_mut(root_id) {
        if let Ok(catalog) = obj.as_dict_mut() {
            catalog.set("Metadata", Object::Reference(meta_id));
        }
    }
    Ok(())
}

fn strip_javascript_actions_in_tx(
    tx: &mut DocumentTransaction<'_>,
) -> Result<(), OptimizePreflightError> {
    let root_id = catalog_id(tx.doc())?;
    if let Ok(obj) = tx.get_object_mut(root_id) {
        if let Ok(catalog) = obj.as_dict_mut() {
            catalog.remove(b"AA");
            catalog.remove(b"OpenAction");
        }
    }
    Ok(())
}

fn escape_xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn build_pdfa_xmp_packet(
    conformance: PdfAConformance,
    title: &str,
    author: &str,
    iso_date: &str,
) -> String {
    let part = conformance.part();
    let conf = conformance.conformance_code();
    let doc_id = format!("uuid:{}", Uuid::new_v4());
    let inst_id = format!("uuid:{}", Uuid::new_v4());
    let creator_block = if author.trim().is_empty() {
        String::new()
    } else {
        format!(
            "<dc:creator><rdf:Seq><rdf:li>{}</rdf:li></rdf:Seq></dc:creator>",
            escape_xml(author)
        )
    };
    format!(
        r#"<?xpacket begin="&#xFEFF;" id="W5M0MpCehiHzreSzNTczkc9d"?>
<x:xmpmeta xmlns:x="adobe:ns:meta/">
  <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
    <rdf:Description rdf:about=""
      xmlns:pdfaid="http://www.aiim.org/pdfa/ns/id/"
      xmlns:dc="http://purl.org/dc/elements/1.1/"
      xmlns:xmp="http://ns.adobe.com/xap/1.0/"
      xmlns:xmpMM="http://ns.adobe.com/xap/1.0/mm/"
      xmlns:pdf="http://ns.adobe.com/pdf/1.3/">
      <pdfaid:part>{part}</pdfaid:part>
      <pdfaid:conformance>{conf}</pdfaid:conformance>
      <dc:format>application/pdf</dc:format>
      <dc:title><rdf:Alt><rdf:li xml:lang="x-default">{title}</rdf:li></rdf:Alt></dc:title>
      {creator_block}
      <xmp:CreatorTool>OdakPDF</xmp:CreatorTool>
      <xmp:CreateDate>{iso_date}</xmp:CreateDate>
      <xmp:ModifyDate>{iso_date}</xmp:ModifyDate>
      <xmpMM:DocumentID>{doc_id}</xmpMM:DocumentID>
      <xmpMM:InstanceID>{inst_id}</xmpMM:InstanceID>
      <pdf:Producer>OdakPDF</pdf:Producer>
    </rdf:Description>
  </rdf:RDF>
</x:xmpmeta>
<?xpacket end="w"?>"#,
        part = part,
        conf = conf,
        title = escape_xml(title),
        creator_block = creator_block,
        iso_date = iso_date,
        doc_id = doc_id,
        inst_id = inst_id,
    )
}

fn build_pdfx_xmp_packet(
    conformance: PdfXConformance,
    title: &str,
    author: &str,
    iso_date: &str,
) -> String {
    let gts = conformance.gts_version();
    let doc_id = format!("uuid:{}", Uuid::new_v4());
    let inst_id = format!("uuid:{}", Uuid::new_v4());
    let creator_block = if author.trim().is_empty() {
        String::new()
    } else {
        format!(
            "<dc:creator><rdf:Seq><rdf:li>{}</rdf:li></rdf:Seq></dc:creator>",
            escape_xml(author)
        )
    };
    format!(
        r#"<?xpacket begin="&#xFEFF;" id="W5M0MpCehiHzreSzNTczkc9d"?>
<x:xmpmeta xmlns:x="adobe:ns:meta/">
  <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
    <rdf:Description rdf:about=""
      xmlns:pdfxid="http://www.npes.org/pdfx/ns/id/"
      xmlns:pdfx="http://ns.adobe.com/pdfx/1.3/"
      xmlns:dc="http://purl.org/dc/elements/1.1/"
      xmlns:xmp="http://ns.adobe.com/xap/1.0/"
      xmlns:xmpMM="http://ns.adobe.com/xap/1.0/mm/"
      xmlns:pdf="http://ns.adobe.com/pdf/1.3/">
      <pdfxid:GTS_PDFXVersion>{gts}</pdfxid:GTS_PDFXVersion>
      <pdfx:GTS_PDFXVersion>{gts}</pdfx:GTS_PDFXVersion>
      <dc:format>application/pdf</dc:format>
      <dc:title><rdf:Alt><rdf:li xml:lang="x-default">{title}</rdf:li></rdf:Alt></dc:title>
      {creator_block}
      <xmp:CreatorTool>OdakPDF</xmp:CreatorTool>
      <xmp:CreateDate>{iso_date}</xmp:CreateDate>
      <xmp:ModifyDate>{iso_date}</xmp:ModifyDate>
      <xmpMM:DocumentID>{doc_id}</xmpMM:DocumentID>
      <xmpMM:InstanceID>{inst_id}</xmpMM:InstanceID>
      <pdf:Producer>OdakPDF</pdf:Producer>
      <pdf:Trapped>False</pdf:Trapped>
    </rdf:Description>
  </rdf:RDF>
</x:xmpmeta>
<?xpacket end="w"?>"#,
        gts = escape_xml(gts),
        title = escape_xml(title),
        creator_block = creator_block,
        iso_date = iso_date,
        doc_id = doc_id,
        inst_id = inst_id,
    )
}
