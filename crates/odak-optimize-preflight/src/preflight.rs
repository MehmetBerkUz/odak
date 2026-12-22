use std::collections::{BTreeSet, HashSet};
use std::path::Path;

use chrono::Local;
use lopdf::content::Content;
use lopdf::{Dictionary, Document, Object, ObjectId};
use odak_core::{object_to_text, read_ocg_layers};
use serde::{Deserialize, Serialize};

use crate::error::OptimizePreflightError;
use crate::optimize::collect_image_effective_dpis_pub;
use crate::pdf_util::{
    catalog_id, decode_stream_bytes, resolve_dict, resolve_obj, resolve_page_resources,
    resolve_rect,
};

/// Ön Kontrol (Preflight) uyumluluk profili.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum PreflightProfile {
    #[default]
    PdfA1b,
    PdfA2b,
    PdfA2u,
    PdfA3b,
    PdfX1a,
    PdfX3,
    PdfX4,
    GeneralPrint,
}

impl PreflightProfile {
    pub fn label_tr(self) -> &'static str {
        match self {
            Self::PdfA1b => "PDF/A-1b (ISO 19005-1 Arşiv)",
            Self::PdfA2b => "PDF/A-2b (ISO 19005-2 Arşiv)",
            Self::PdfA2u => "PDF/A-2u (ISO 19005-2 Unicode)",
            Self::PdfA3b => "PDF/A-3b (ISO 19005-3 Ekli Arşiv)",
            Self::PdfX1a => "PDF/X-1a:2001 (CMYK Baskı)",
            Self::PdfX3 => "PDF/X-3:2002 (ICC Yönetimli Baskı)",
            Self::PdfX4 => "PDF/X-4 (Saydamlık + ICC Baskı)",
            Self::GeneralPrint => "Genel Baskı Hazırlık Kontrolü",
        }
    }

    pub fn is_pdf_a(self) -> bool {
        matches!(
            self,
            Self::PdfA1b | Self::PdfA2b | Self::PdfA2u | Self::PdfA3b
        )
    }

    pub fn is_pdf_x(self) -> bool {
        matches!(self, Self::PdfX1a | Self::PdfX3 | Self::PdfX4)
    }

    pub fn forbids_transparency(self) -> bool {
        matches!(self, Self::PdfA1b | Self::PdfX1a | Self::PdfX3)
    }

    pub fn forbids_ocg(self) -> bool {
        matches!(self, Self::PdfA1b | Self::PdfX1a)
    }

    pub fn requires_cmyk_only_device(self) -> bool {
        matches!(self, Self::PdfX1a)
    }
}

/// Ön kontrol bulgu şiddeti.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PreflightSeverity {
    Error,
    Warning,
    Info,
}

/// Ön kontrol bulgu kategorisi.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PreflightCategory {
    Fonts,
    Color,
    Transparency,
    Geometry,
    Resolution,
    Standards,
    Interactive,
}

/// Tek bir ön kontrol bulgusu.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreflightIssue {
    pub rule_id: String,
    pub severity: PreflightSeverity,
    pub category: PreflightCategory,
    pub title_tr: String,
    pub description_tr: String,
    pub page_numbers: Vec<u32>,
    pub fixable: bool,
    pub autofix_hint_tr: Option<String>,
}

/// Ön kontrol seçenekleri.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreflightOptions {
    pub profile: PreflightProfile,
    pub min_image_dpi: u32,
    pub require_bleed_box: bool,
}

impl Default for PreflightOptions {
    fn default() -> Self {
        Self {
            profile: PreflightProfile::PdfA1b,
            min_image_dpi: 150,
            require_bleed_box: true,
        }
    }
}

/// Belgenin ayrıntılı Ön Kontrol (Preflight) özeti.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PreflightSummary {
    pub profile: PreflightProfile,
    pub passed: bool,
    pub error_count: u32,
    pub warning_count: u32,
    pub info_count: u32,
    pub total_pages: u32,
    pub fonts_checked: u32,
    pub fonts_embedded: u32,
    pub images_checked: u32,
    pub min_image_dpi: Option<f32>,
    pub has_transparency: bool,
    pub has_cmyk_content: bool,
    pub has_rgb_content: bool,
    pub has_spot_colors: bool,
    pub has_output_intent: bool,
    pub output_intent_name: Option<String>,
    pub has_xmp_metadata: bool,
    pub has_ocg_layers: bool,
    pub has_annotations_or_forms: bool,
    pub issues: Vec<PreflightIssue>,
    pub checked_at_tr: String,
}

/// Belgeyi seçilen PDF/A, PDF/X veya genel baskı profiline göre denetler.
pub fn run_preflight_check(
    doc: &Document,
    options: &PreflightOptions,
) -> Result<PreflightSummary, OptimizePreflightError> {
    let profile = options.profile;
    let pages_map = doc.get_pages();
    let total_pages = pages_map.len() as u32;
    let mut issues: Vec<PreflightIssue> = Vec::new();

    // 1. Yazı Tipi Gömme ve ToUnicode Denetimi
    let mut checked_fonts: HashSet<ObjectId> = HashSet::new();
    let mut unembedded_pages: BTreeSet<u32> = BTreeSet::new();
    let mut missing_tounicode_pages: BTreeSet<u32> = BTreeSet::new();
    let mut unembedded_names: Vec<String> = Vec::new();
    let mut fonts_embedded = 0u32;

    for (&page_num, &page_id) in &pages_map {
        let Some(res) = resolve_page_resources(doc, page_id) else {
            continue;
        };
        collect_and_check_fonts_in_res(
            doc,
            &res,
            page_num,
            &mut checked_fonts,
            &mut fonts_embedded,
            &mut unembedded_pages,
            &mut unembedded_names,
            &mut missing_tounicode_pages,
        );
    }
    let fonts_checked = checked_fonts.len() as u32;

    if !unembedded_pages.is_empty() {
        let names = if unembedded_names.is_empty() {
            String::from("bilinmeyen yazı tipi")
        } else {
            unembedded_names.join(", ")
        };
        issues.push(PreflightIssue {
            rule_id: "FONT_NOT_EMBEDDED".into(),
            severity: PreflightSeverity::Error,
            category: PreflightCategory::Fonts,
            title_tr: "Gömülü olmayan yazı tipleri saptandı".into(),
            description_tr: format!(
                "Belgede gömülü yazı tipi akışı (/FontFile) eksik yazı tipleri bulundu: {names}. Baskı ve arşiv için tüm yazı tipleri gömülmelidir."
            ),
            page_numbers: unembedded_pages.iter().copied().collect(),
            fixable: true,
            autofix_hint_tr: Some("Otomatik Düzelt ile yerel Liberation/DejaVu yazı tipleri gömülür.".into()),
        });
    }

    if !missing_tounicode_pages.is_empty() {
        let severity = if profile == PreflightProfile::PdfA2u {
            PreflightSeverity::Error
        } else {
            PreflightSeverity::Warning
        };
        issues.push(PreflightIssue {
            rule_id: "FONT_TOUNICODE_MISSING".into(),
            severity,
            category: PreflightCategory::Fonts,
            title_tr: "Yazı tipinde ToUnicode CMap haritası eksik".into(),
            description_tr: "Bazı yazı tiplerinde Unicode karakter eşlemesi (/ToUnicode) eksik; metin kopyalama ve PDF/A-2u araması etkilenebilir.".into(),
            page_numbers: missing_tounicode_pages.iter().copied().collect(),
            fixable: true,
            autofix_hint_tr: Some("Otomatik Düzelt ToUnicode haritasını eklemeye çalışır.".into()),
        });
    }

    // 2. Renk Uzayı ve Saydamlık Analizi (sayfa akışları + Form/Image XObject'ler + ExtGState)
    let mut rgb_pages: BTreeSet<u32> = BTreeSet::new();
    let mut cmyk_pages: BTreeSet<u32> = BTreeSet::new();
    let mut spot_pages: BTreeSet<u32> = BTreeSet::new();
    let mut transp_pages: BTreeSet<u32> = BTreeSet::new();
    let mut missing_trim_pages: BTreeSet<u32> = BTreeSet::new();
    let mut missing_bleed_pages: BTreeSet<u32> = BTreeSet::new();
    let mut annot_or_widget_pages: BTreeSet<u32> = BTreeSet::new();

    for (&page_num, &page_id) in &pages_map {
        let Ok(page_dict) = doc.get_dictionary(page_id) else {
            continue;
        };

        // Sayfa kutuları
        if profile.is_pdf_x() {
            let trim = page_dict.get(b"TrimBox").ok().and_then(|o| resolve_rect(doc, o));
            if trim.is_none() {
                missing_trim_pages.insert(page_num);
            }
            if options.require_bleed_box
                && page_dict
                    .get(b"BleedBox")
                    .ok()
                    .and_then(|o| resolve_rect(doc, o))
                    .is_none()
            {
                missing_bleed_pages.insert(page_num);
            }
        }

        // Sayfa saydamlık grubu
        if let Ok(group_obj) = page_dict.get(b"Group") {
            if let Ok(group) = resolve_dict(doc, group_obj) {
                if group.get(b"S").and_then(|o| o.as_name()).ok() == Some(b"Transparency") {
                    transp_pages.insert(page_num);
                }
            }
        }

        // Sayfa ek açıklamalar / form öğeleri
        if let Ok(annots_obj) = page_dict.get(b"Annots") {
            if let Ok(arr) = resolve_obj(doc, annots_obj).and_then(|o| Ok(o.as_array()?)) {
                if !arr.is_empty() {
                    annot_or_widget_pages.insert(page_num);
                }
            }
        }

        let res = resolve_page_resources(doc, page_id).unwrap_or_default();
        let raw = doc.get_page_content(page_id);
        if !raw.is_empty() {
            if let Ok(content) = Content::decode(&raw) {
                let mut visited_forms = HashSet::new();
                scan_ops_color_and_transparency(
                    doc,
                    &content.operations,
                    &res,
                    page_num,
                    0,
                    &mut visited_forms,
                    &mut rgb_pages,
                    &mut cmyk_pages,
                    &mut spot_pages,
                    &mut transp_pages,
                );
            }
        }
    }

    let has_rgb_content = !rgb_pages.is_empty();
    let has_cmyk_content = !cmyk_pages.is_empty();
    let has_spot_colors = !spot_pages.is_empty();
    let has_transparency = !transp_pages.is_empty();

    if has_rgb_content && profile.requires_cmyk_only_device() {
        issues.push(PreflightIssue {
            rule_id: "COLOR_RGB_IN_PDFX1A".into(),
            severity: PreflightSeverity::Error,
            category: PreflightCategory::Color,
            title_tr: "PDF/X-1a belgesinde RGB renk veya RGB görsel bulunuyor".into(),
            description_tr: "PDF/X-1a yalnızca CMYK ve gri tonlama aygıt renklerini kabul eder; saptanan RGB içerikler ICC profiliyle CMYK'ye dönüştürülmelidir.".into(),
            page_numbers: rgb_pages.iter().copied().collect(),
            fixable: true,
            autofix_hint_tr: Some("Otomatik Düzelt paketli moxcms ICC motoruyla RGB içerikleri CMYK'ye dönüştürür.".into()),
        });
    } else if has_rgb_content && profile == PreflightProfile::PdfX3 {
        issues.push(PreflightIssue {
            rule_id: "COLOR_DEVICE_RGB_IN_PDFX3".into(),
            severity: PreflightSeverity::Warning,
            category: PreflightCategory::Color,
            title_tr: "Aygıta bağımlı RGB içerik tespit edildi".into(),
            description_tr: "Matbaa tutarlılığı için PDF/X-3 çıktısında renklerin CMYK'ye veya ICC profilli alanlara dönüştürülmesi önerilir.".into(),
            page_numbers: rgb_pages.iter().copied().collect(),
            fixable: true,
            autofix_hint_tr: Some("CMYK dönüşümü uygulayarak aygıt RGB bağımlılığını kaldırabilirsiniz.".into()),
        });
    }

    if has_spot_colors {
        issues.push(PreflightIssue {
            rule_id: "COLOR_SPOT_DETECTED".into(),
            severity: PreflightSeverity::Info,
            category: PreflightCategory::Color,
            title_tr: "Spot (Pantone / Separation) renk kanalı kullanılıyor".into(),
            description_tr: "Belgede özel mürekkep kanalı (/Separation veya /DeviceN) saptandı; baskı kalıplarıyla doğrulamanız önerilir.".into(),
            page_numbers: spot_pages.iter().copied().collect(),
            fixable: false,
            autofix_hint_tr: None,
        });
    }

    if has_transparency {
        let severity = if profile.forbids_transparency() {
            PreflightSeverity::Error
        } else {
            PreflightSeverity::Info
        };
        let title_tr = if profile.forbids_transparency() {
            format!("{} standardında yasaklanmış saydamlık kullanılıyor", profile.label_tr())
        } else {
            "Sayfalarda saydamlık (alpha / SMask) tespit edildi".into()
        };
        issues.push(PreflightIssue {
            rule_id: "TRANSPARENCY_USED".into(),
            severity,
            category: PreflightCategory::Transparency,
            title_tr,
            description_tr: "Yarı saydamlık (ca/CA < 1.0, /SMask veya /Group Transparency) tespit edildi; PDF/A-1b ve PDF/X-1a/3 profilleri saydamlığa izin vermez.".into(),
            page_numbers: transp_pages.iter().copied().collect(),
            fixable: profile.forbids_transparency(),
            autofix_hint_tr: if profile.forbids_transparency() {
                Some("Otomatik Düzelt görsel maskeleri beyaz zemine harmanlayıp saydamlık bayraklarını kaldırır.".into())
            } else {
                None
            },
        });
    }

    // 3. Görsel Çözünürlüğü (Etkin DPI)
    let dpi_map = collect_image_effective_dpis_pub(doc);
    let mut image_ids = HashSet::new();
    for obj in doc.objects.values() {
        if let Object::Stream(s) = obj {
            if s.dict.get(b"Subtype").and_then(|o| o.as_name()).ok() == Some(b"Image") {
                image_ids.insert(1); // yalnızca sayaç değil aşağıda döngü ile
            }
        }
    }
    let _ = image_ids;
    let images_checked = doc
        .objects
        .values()
        .filter(|o| match o {
            Object::Stream(s) => {
                s.dict.get(b"Subtype").and_then(|x| x.as_name()).ok() == Some(b"Image")
            }
            _ => false,
        })
        .count() as u32;

    let mut min_image_dpi: Option<f32> = None;
    let mut low_dpi_pages: BTreeSet<u32> = BTreeSet::new();
    let effective_min_dpi = options.min_image_dpi.max(72) as f64;
    for dpi_val in dpi_map.values() {
        let f = *dpi_val as f32;
        min_image_dpi = Some(match min_image_dpi {
            Some(prev) => prev.min(f),
            None => f,
        });
    }

    if !dpi_map.is_empty() {
        for (&page_num, &page_id) in &pages_map {
            let Some(res) = resolve_page_resources(doc, page_id) else {
                continue;
            };
            if let Ok(xobj_obj) = res.get(b"XObject") {
                if let Ok(xobjs) = resolve_dict(doc, xobj_obj) {
                    for (_, v) in xobjs.iter() {
                        if let Ok(id) = v.as_reference() {
                            if let Some(&dpi) = dpi_map.get(&id) {
                                if dpi < effective_min_dpi {
                                    low_dpi_pages.insert(page_num);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    if !low_dpi_pages.is_empty() {
        issues.push(PreflightIssue {
            rule_id: "LOW_IMAGE_DPI".into(),
            severity: PreflightSeverity::Warning,
            category: PreflightCategory::Resolution,
            title_tr: format!(
                "Düşük görsel çözünürlüğü (< {} DPI)",
                options.min_image_dpi.max(72)
            ),
            description_tr: format!(
                "Bazı yerleştirilmiş görseller {} DPI eşiğinin altında (en düşük {:.0} DPI); baskıda piksellenme görülebilir.",
                options.min_image_dpi.max(72),
                min_image_dpi.unwrap_or(0.0)
            ),
            page_numbers: low_dpi_pages.iter().copied().collect(),
            fixable: false,
            autofix_hint_tr: None,
        });
    }

    // 4. PDF/X Sayfa Kutuları (TrimBox / BleedBox)
    if profile.is_pdf_x() && (!missing_trim_pages.is_empty() || !missing_bleed_pages.is_empty()) {
        let mut pages = missing_trim_pages;
        pages.extend(missing_bleed_pages);
        issues.push(PreflightIssue {
            rule_id: "PDFX_TRIM_OR_BLEED_MISSING".into(),
            severity: PreflightSeverity::Error,
            category: PreflightCategory::Geometry,
            title_tr: "Sayfa kesim (/TrimBox) veya taşma payı (/BleedBox) kutusu eksik".into(),
            description_tr: "PDF/X baskı standartları tüm sayfalarda TrimBox ve taşma payı (BleedBox) tanımlanmasını zorunlu kılar.".into(),
            page_numbers: pages.iter().copied().collect(),
            fixable: true,
            autofix_hint_tr: Some("Otomatik Düzelt CropBox/MediaBox üzerinden 3 mm taşma payıyla TrimBox ve BleedBox oluşturur.".into()),
        });
    }

    // 5. Catalog OutputIntents, XMP Metadata, Trailer ID, OCG, Etkileşimli Formlar
    let root_id = catalog_id(doc)?;
    let root_dict = doc.get_dictionary(root_id)?;

    let (has_output_intent, output_intent_name, has_dest_icc) =
        inspect_output_intent(doc, root_dict);
    if (profile.is_pdf_a() || profile.is_pdf_x()) && (!has_output_intent || !has_dest_icc) {
        issues.push(PreflightIssue {
            rule_id: "OUTPUT_INTENT_MISSING".into(),
            severity: PreflightSeverity::Error,
            category: PreflightCategory::Standards,
            title_tr: "ICC Çıktı Amacı (/OutputIntents) eksik".into(),
            description_tr: "PDF/A ve PDF/X standartları gömülü ICC profilli bir OutputIntent sözlüğü gerektirir.".into(),
            page_numbers: vec![],
            fixable: true,
            autofix_hint_tr: Some("Otomatik Düzelt paketli sRGB veya CMYK ICC profilini OutputIntents olarak gömer.".into()),
        });
    }

    let (has_xmp_metadata, xmp_xml) = read_xmp_metadata(doc, root_dict);
    if profile.is_pdf_a() || profile.is_pdf_x() {
        let xmp_valid_for_profile = match profile {
            PreflightProfile::PdfA1b => xmp_xml.contains("pdfaid:part") && xmp_xml.contains(">1<"),
            PreflightProfile::PdfA2b => {
                xmp_xml.contains("pdfaid:part")
                    && xmp_xml.contains(">2<")
                    && xmp_xml.contains("pdfaid:conformance")
            }
            PreflightProfile::PdfA2u => {
                xmp_xml.contains("pdfaid:part")
                    && xmp_xml.contains(">2<")
                    && xmp_xml.contains(">U<")
            }
            PreflightProfile::PdfA3b => xmp_xml.contains("pdfaid:part") && xmp_xml.contains(">3<"),
            PreflightProfile::PdfX1a | PreflightProfile::PdfX3 | PreflightProfile::PdfX4 => {
                xmp_xml.contains("GTS_PDFXVersion")
            }
            PreflightProfile::GeneralPrint => true,
        };
        if !has_xmp_metadata || !xmp_valid_for_profile {
            issues.push(PreflightIssue {
                rule_id: "XMP_METADATA_MISSING_OR_MISMATCH".into(),
                severity: PreflightSeverity::Error,
                category: PreflightCategory::Standards,
                title_tr: "Standartla uyumlu XMP üstverisi (/Metadata) eksik".into(),
                description_tr: format!(
                    "{} uyumluluğu için doğru ad alanı ve sürüm etiketlerini içeren sıkıştırılmamış XMP XML üstverisi bulunamadı.",
                    profile.label_tr()
                ),
                page_numbers: vec![],
                fixable: true,
                autofix_hint_tr: Some("Otomatik Düzelt UTF-8 uyumlu standart XMP paketini /Catalog içine yazar.".into()),
            });
        }
    }

    if profile.is_pdf_a() && doc.trailer.get(b"ID").is_err() {
        issues.push(PreflightIssue {
            rule_id: "TRAILER_ID_MISSING".into(),
            severity: PreflightSeverity::Error,
            category: PreflightCategory::Standards,
            title_tr: "PDF trailer /ID tanımlayıcısı eksik".into(),
            description_tr: "PDF/A standardı dosya bütünlüğü için trailer sözlüğünde iki parçalı /ID dizisi zorunlu kılar.".into(),
            page_numbers: vec![],
            fixable: true,
            autofix_hint_tr: Some("Otomatik Düzelt benzersiz bir 128-bit UUID /ID çifti üretir.".into()),
        });
    }

    let layers = read_ocg_layers(doc);
    let has_ocg_layers = !layers.is_empty();
    if has_ocg_layers && profile.forbids_ocg() {
        issues.push(PreflightIssue {
            rule_id: "OCG_FORBIDDEN_IN_PROFILE".into(),
            severity: PreflightSeverity::Error,
            category: PreflightCategory::Standards,
            title_tr: "İsteğe bağlı katmanlar (OCG) bu standartta desteklenmiyor".into(),
            description_tr: format!(
                "{} belgede /OCProperties katmanı barındıramaz; görünür katmanlar düzleştirilmelidir.",
                profile.label_tr()
            ),
            page_numbers: vec![],
            fixable: true,
            autofix_hint_tr: Some("Otomatik Düzelt görünür katmanları sayfa içeriğine gömer ve gizli katmanları temizler.".into()),
        });
    }

    let has_acro = root_dict.has(b"AcroForm");
    let has_annotations_or_forms = has_acro || !annot_or_widget_pages.is_empty();
    if has_annotations_or_forms && profile.is_pdf_x() {
        issues.push(PreflightIssue {
            rule_id: "INTERACTIVE_ELEMENTS_IN_PDFX".into(),
            severity: PreflightSeverity::Error,
            category: PreflightCategory::Interactive,
            title_tr: "Baskı dosyasında düzleştirilmemiş açıklama veya form öğesi bulunuyor".into(),
            description_tr: "PDF/X baskı dosyalarında etkileşimli form alanları ve yazdırılmamış açıklamalar sayfa içeriğine düzleştirilmelidir.".into(),
            page_numbers: annot_or_widget_pages.iter().copied().collect(),
            fixable: true,
            autofix_hint_tr: Some("Otomatik Düzelt form ve açıklamaları sayfa içeriğine sabitler.".into()),
        });
    } else if has_acro && profile.is_pdf_a() {
        issues.push(PreflightIssue {
            rule_id: "ACROFORM_UNFLATTENED_WARNING".into(),
            severity: PreflightSeverity::Warning,
            category: PreflightCategory::Interactive,
            title_tr: "Arşiv belgesinde etkileşimli form yapısı (/AcroForm) mevcut".into(),
            description_tr: "Uzun ömürlü PDF/A arşiv tutarlılığı için form alanlarının görünümünün düzleştirilmesi önerilir.".into(),
            page_numbers: annot_or_widget_pages.iter().copied().collect(),
            fixable: true,
            autofix_hint_tr: Some("Düzleştir aracı veya Otomatik Düzelt ile sabitlenebilir.".into()),
        });
    }

    let mut error_count = 0u32;
    let mut warning_count = 0u32;
    let mut info_count = 0u32;
    for issue in &issues {
        match issue.severity {
            PreflightSeverity::Error => error_count += 1,
            PreflightSeverity::Warning => warning_count += 1,
            PreflightSeverity::Info => info_count += 1,
        }
    }

    Ok(PreflightSummary {
        profile,
        passed: error_count == 0,
        error_count,
        warning_count,
        info_count,
        total_pages,
        fonts_checked,
        fonts_embedded,
        images_checked,
        min_image_dpi,
        has_transparency,
        has_cmyk_content,
        has_rgb_content,
        has_spot_colors,
        has_output_intent,
        output_intent_name,
        has_xmp_metadata,
        has_ocg_layers,
        has_annotations_or_forms,
        issues,
        checked_at_tr: Local::now().format("%d.%m.%Y %H:%M").to_string(),
    })
}

#[allow(clippy::too_many_arguments)]
fn collect_and_check_fonts_in_res(
    doc: &Document,
    res: &Dictionary,
    page_num: u32,
    checked_fonts: &mut HashSet<ObjectId>,
    fonts_embedded: &mut u32,
    unembedded_pages: &mut BTreeSet<u32>,
    unembedded_names: &mut Vec<String>,
    missing_tounicode_pages: &mut BTreeSet<u32>,
) {
    if let Ok(font_obj) = res.get(b"Font") {
        if let Ok(fonts) = resolve_dict(doc, font_obj) {
            for (_, v) in fonts.iter() {
                if let Ok(fid) = v.as_reference() {
                    if !checked_fonts.insert(fid) {
                        continue;
                    }
                    let Ok(fdict) = doc.get_dictionary(fid) else {
                        continue;
                    };
                    let subtype = fdict.get(b"Subtype").and_then(|o| o.as_name()).ok();
                    if subtype == Some(b"Type3") {
                        *fonts_embedded += 1;
                        continue;
                    }
                    let embedded = is_font_embedded(doc, fdict);
                    if embedded {
                        *fonts_embedded += 1;
                    } else {
                        unembedded_pages.insert(page_num);
                        let fname = fdict
                            .get(b"BaseFont")
                            .and_then(|o| o.as_name())
                            .map(|b| String::from_utf8_lossy(b).into_owned())
                            .unwrap_or_else(|_| format!("Font_{}", fid.0));
                        if !unembedded_names.contains(&fname) {
                            unembedded_names.push(fname);
                        }
                    }

                    if !fdict.has(b"ToUnicode") && subtype == Some(b"Type0") {
                        missing_tounicode_pages.insert(page_num);
                    }
                }
            }
        }
    }
}

fn is_font_embedded(doc: &Document, font_dict: &Dictionary) -> bool {
    // Type0 ise DescendantFonts[0] üzerinden /FontDescriptor kontrol et
    if font_dict.get(b"Subtype").and_then(|o| o.as_name()).ok() == Some(b"Type0") {
        if let Ok(desc_arr_obj) = font_dict.get(b"DescendantFonts") {
            if let Ok(arr) = resolve_obj(doc, desc_arr_obj).and_then(|o| Ok(o.as_array()?)) {
                for item in arr {
                    if let Ok(cid_dict) = resolve_dict(doc, item) {
                        if descriptor_has_font_stream(doc, cid_dict) {
                            return true;
                        }
                    }
                }
            }
        }
        return false;
    }
    descriptor_has_font_stream(doc, font_dict)
}

fn descriptor_has_font_stream(doc: &Document, font_dict: &Dictionary) -> bool {
    let Ok(fd_obj) = font_dict.get(b"FontDescriptor") else {
        return false;
    };
    let Ok(fd) = resolve_dict(doc, fd_obj) else {
        return false;
    };
    fd.has(b"FontFile") || fd.has(b"FontFile2") || fd.has(b"FontFile3")
}

#[allow(clippy::too_many_arguments)]
fn scan_ops_color_and_transparency(
    doc: &Document,
    ops: &[lopdf::content::Operation],
    res: &Dictionary,
    page_num: u32,
    depth: usize,
    visited_forms: &mut HashSet<ObjectId>,
    rgb_pages: &mut BTreeSet<u32>,
    cmyk_pages: &mut BTreeSet<u32>,
    spot_pages: &mut BTreeSet<u32>,
    transp_pages: &mut BTreeSet<u32>,
) {
    if depth > 8 {
        return;
    }
    let mut current_cs_stroke: Option<Vec<u8>> = None;
    let mut current_cs_fill: Option<Vec<u8>> = None;

    for op in ops {
        match op.operator.as_str() {
            "RG" | "rg" => {
                rgb_pages.insert(page_num);
            }
            "K" | "k" => {
                cmyk_pages.insert(page_num);
            }
            "CS" => {
                if let Some(cs_name) = op.operands.first().and_then(|o| o.as_name().ok()) {
                    current_cs_stroke = Some(cs_name.to_vec());
                    classify_cs_name(doc, res, cs_name, page_num, rgb_pages, cmyk_pages, spot_pages);
                }
            }
            "cs" => {
                if let Some(cs_name) = op.operands.first().and_then(|o| o.as_name().ok()) {
                    current_cs_fill = Some(cs_name.to_vec());
                    classify_cs_name(doc, res, cs_name, page_num, rgb_pages, cmyk_pages, spot_pages);
                }
            }
            "SC" | "SCN" => {
                if let Some(cs) = &current_cs_stroke {
                    if cs.as_slice() == b"DeviceRGB" {
                        rgb_pages.insert(page_num);
                    } else if cs.as_slice() == b"DeviceCMYK" {
                        cmyk_pages.insert(page_num);
                    }
                }
            }
            "sc" | "scn" => {
                if let Some(cs) = &current_cs_fill {
                    if cs.as_slice() == b"DeviceRGB" {
                        rgb_pages.insert(page_num);
                    } else if cs.as_slice() == b"DeviceCMYK" {
                        cmyk_pages.insert(page_num);
                    }
                }
            }
            "gs" => {
                if let Some(gs_name) = op.operands.first().and_then(|o| o.as_name().ok()) {
                    if let Ok(gs_map_obj) = res.get(b"ExtGState") {
                        if let Ok(gs_map) = resolve_dict(doc, gs_map_obj) {
                            if let Ok(gs_obj) = gs_map.get(gs_name) {
                                if let Ok(gs) = resolve_dict(doc, gs_obj) {
                                    if extgstate_has_transparency(gs) {
                                        transp_pages.insert(page_num);
                                    }
                                }
                            }
                        }
                    }
                }
            }
            "Do" => {
                let Some(name) = op.operands.first().and_then(|o| o.as_name().ok()) else {
                    continue;
                };
                let Ok(xobj_map_obj) = res.get(b"XObject") else {
                    continue;
                };
                let Ok(xobj_map) = resolve_dict(doc, xobj_map_obj) else {
                    continue;
                };
                let Ok(oid) = xobj_map.get(name).and_then(|o| o.as_reference()) else {
                    continue;
                };
                let Ok(Object::Stream(stream)) = doc.get_object(oid) else {
                    continue;
                };
                let subtype = stream.dict.get(b"Subtype").and_then(|o| o.as_name()).ok();
                match subtype {
                    Some(b"Image") => {
                        if stream.dict.has(b"SMask") {
                            transp_pages.insert(page_num);
                        }
                        if let Ok(cs_obj) = stream.dict.get(b"ColorSpace") {
                            inspect_color_space_obj(
                                doc, cs_obj, page_num, rgb_pages, cmyk_pages, spot_pages,
                            );
                        }
                    }
                    Some(b"Form") => {
                        if let Ok(group_obj) = stream.dict.get(b"Group") {
                            if let Ok(group) = resolve_dict(doc, group_obj) {
                                if group.get(b"S").and_then(|o| o.as_name()).ok()
                                    == Some(b"Transparency")
                                {
                                    transp_pages.insert(page_num);
                                }
                            }
                        }
                        if !visited_forms.insert(oid) {
                            continue;
                        }
                        let sub_res = stream
                            .dict
                            .get(b"Resources")
                            .ok()
                            .and_then(|o| resolve_dict(doc, o).ok())
                            .cloned()
                            .unwrap_or_else(|| res.clone());
                        if let Ok(raw) = decode_stream_bytes(stream) {
                            if let Ok(sub_content) = Content::decode(&raw) {
                                scan_ops_color_and_transparency(
                                    doc,
                                    &sub_content.operations,
                                    &sub_res,
                                    page_num,
                                    depth + 1,
                                    visited_forms,
                                    rgb_pages,
                                    cmyk_pages,
                                    spot_pages,
                                    transp_pages,
                                );
                            }
                        }
                        visited_forms.remove(&oid);
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
}

fn classify_cs_name(
    doc: &Document,
    res: &Dictionary,
    cs_name: &[u8],
    page_num: u32,
    rgb_pages: &mut BTreeSet<u32>,
    cmyk_pages: &mut BTreeSet<u32>,
    spot_pages: &mut BTreeSet<u32>,
) {
    match cs_name {
        b"DeviceRGB" => {
            rgb_pages.insert(page_num);
        }
        b"DeviceCMYK" => {
            cmyk_pages.insert(page_num);
        }
        _ => {
            if let Ok(cs_map_obj) = res.get(b"ColorSpace") {
                if let Ok(cs_map) = resolve_dict(doc, cs_map_obj) {
                    if let Ok(cs_obj) = cs_map.get(cs_name) {
                        inspect_color_space_obj(
                            doc, cs_obj, page_num, rgb_pages, cmyk_pages, spot_pages,
                        );
                    }
                }
            }
        }
    }
}

fn inspect_color_space_obj(
    doc: &Document,
    cs_obj: &Object,
    page_num: u32,
    rgb_pages: &mut BTreeSet<u32>,
    cmyk_pages: &mut BTreeSet<u32>,
    spot_pages: &mut BTreeSet<u32>,
) {
    let Ok(resolved) = resolve_obj(doc, cs_obj) else {
        return;
    };
    match resolved {
        Object::Name(n) => {
            if n == b"DeviceRGB" || n == b"CalRGB" {
                rgb_pages.insert(page_num);
            } else if n == b"DeviceCMYK" {
                cmyk_pages.insert(page_num);
            }
        }
        Object::Array(arr) => {
            let Some(kind) = arr.first().and_then(|o| o.as_name().ok()) else {
                return;
            };
            match kind {
                b"Separation" | b"DeviceN" => {
                    spot_pages.insert(page_num);
                }
                b"CalRGB" => {
                    rgb_pages.insert(page_num);
                }
                b"ICCBased" => {
                    if let Some(icc_id) = arr.get(1).and_then(|o| o.as_reference().ok()) {
                        if let Ok(Object::Stream(s)) = doc.get_object(icc_id) {
                            match s.dict.get(b"N").and_then(|o| o.as_i64()).ok() {
                                Some(3) => {
                                    rgb_pages.insert(page_num);
                                }
                                Some(4) => {
                                    cmyk_pages.insert(page_num);
                                }
                                _ => {}
                            }
                        }
                    }
                }
                b"Indexed" => {
                    if let Some(base_obj) = arr.get(1) {
                        inspect_color_space_obj(
                            doc, base_obj, page_num, rgb_pages, cmyk_pages, spot_pages,
                        );
                    }
                }
                _ => {}
            }
        }
        _ => {}
    }
}

pub(crate) fn extgstate_has_transparency(gs: &Dictionary) -> bool {
    if let Ok(ca) = gs.get(b"ca") {
        if crate::pdf_util::obj_to_f64(ca).unwrap_or(1.0) < 0.999 {
            return true;
        }
    }
    if let Ok(ca) = gs.get(b"CA") {
        if crate::pdf_util::obj_to_f64(ca).unwrap_or(1.0) < 0.999 {
            return true;
        }
    }
    if let Ok(bm) = gs.get(b"BM").and_then(|o| o.as_name()) {
        if bm != b"Normal" && bm != b"Compatible" {
            return true;
        }
    }
    if let Ok(smask) = gs.get(b"SMask") {
        if smask.as_name().ok() != Some(b"None") {
            return true;
        }
    }
    false
}

fn inspect_output_intent(doc: &Document, catalog: &Dictionary) -> (bool, Option<String>, bool) {
    let Ok(intents_obj) = catalog.get(b"OutputIntents") else {
        return (false, None, false);
    };
    let Ok(arr) = resolve_obj(doc, intents_obj).and_then(|o| Ok(o.as_array()?)) else {
        return (false, None, false);
    };
    for item in arr {
        if let Ok(dict) = resolve_dict(doc, item) {
            let name = dict
                .get(b"OutputConditionIdentifier")
                .or_else(|_| dict.get(b"Info"))
                .ok()
                .and_then(object_to_text);
            let has_icc = dict
                .get(b"DestOutputProfile")
                .and_then(|o| o.as_reference())
                .ok()
                .and_then(|id| doc.get_object(id).ok())
                .map(|o| matches!(o, Object::Stream(_)))
                .unwrap_or(false);
            return (true, name, has_icc);
        }
    }
    (false, None, false)
}

fn read_xmp_metadata(doc: &Document, catalog: &Dictionary) -> (bool, String) {
    let Ok(meta_obj) = catalog.get(b"Metadata") else {
        return (false, String::new());
    };
    let Ok(meta_id) = meta_obj.as_reference() else {
        return (false, String::new());
    };
    let Ok(Object::Stream(stream)) = doc.get_object(meta_id) else {
        return (false, String::new());
    };
    let bytes = decode_stream_bytes(stream).unwrap_or_else(|_| stream.content.clone());
    (true, String::from_utf8_lossy(&bytes).into_owned())
}

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Ön kontrol (Preflight) bulgularını yazdırılabilir, kendi içinde tam UTF-8 Türkçe HTML5 raporu olarak dışa aktarır.
pub fn export_preflight_report_html(
    summary: &PreflightSummary,
    document_name: &str,
    target_path: &Path,
) -> Result<(), OptimizePreflightError> {
    let status_badge = if summary.passed {
        r#"<span class="badge ok">UYUMLU — GEÇTİ</span>"#
    } else {
        r#"<span class="badge err">UYUMSUZ — DÜZELTME GEREKLİ</span>"#
    };

    let min_dpi_text = summary
        .min_image_dpi
        .map(|d| format!("{d:.0} DPI"))
        .unwrap_or_else(|| "Görsel yok".into());

    let mut rows = String::new();
    if summary.issues.is_empty() {
        rows.push_str(
            r#"<tr><td colspan="4" class="empty">Seçilen standartla çelişen hiçbir bulgu saptanmadı.</td></tr>"#,
        );
    } else {
        for issue in &summary.issues {
            let sev_label = match issue.severity {
                PreflightSeverity::Error => r#"<span class="sev err">Hata</span>"#,
                PreflightSeverity::Warning => r#"<span class="sev warn">Uyarı</span>"#,
                PreflightSeverity::Info => r#"<span class="sev info">Bilgi</span>"#,
            };
            let pages = if issue.page_numbers.is_empty() {
                "Belge geneli".to_string()
            } else {
                issue
                    .page_numbers
                    .iter()
                    .map(|p| p.to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            let fix_note = if issue.fixable {
                "Otomatik Düzeltilebilir"
            } else {
                "Bilgilendirme"
            };
            rows.push_str(&format!(
                "<tr><td>{sev_label}</td><td><strong>{}</strong><div class=\"desc\">{}</div></td><td>{}</td><td>{}</td></tr>\n",
                escape_html(&issue.title_tr),
                escape_html(&issue.description_tr),
                escape_html(&pages),
                escape_html(fix_note),
            ));
        }
    }

    let html = format!(
        r#"<!DOCTYPE html>
<html lang="tr">
<head>
<meta charset="utf-8" />
<title>OdakPDF Ön Kontrol Raporu — {doc_title}</title>
<style>
  body {{ font-family: "Segoe UI", "Liberation Sans", sans-serif; margin: 32px; color: #1e293b; background: #f8fafc; }}
  .card {{ background: #ffffff; border: 1px solid #cbd5e1; border-radius: 10px; padding: 24px; max-width: 980px; margin: 0 auto; box-shadow: 0 2px 10px rgba(15,23,42,0.06); }}
  .header {{ display: flex; justify-content: space-between; align-items: flex-start; border-bottom: 1px solid #e2e8f0; padding-bottom: 16px; margin-bottom: 20px; }}
  h1 {{ margin: 0 0 6px; font-size: 20px; color: #0f172a; }}
  .meta {{ font-size: 13px; color: #475569; }}
  .badge {{ padding: 6px 12px; border-radius: 6px; font-size: 12px; font-weight: 700; }}
  .badge.ok {{ background: #dcfce7; color: #166534; }}
  .badge.err {{ background: #fee2e2; color: #991b1b; }}
  .grid {{ display: grid; grid-template-columns: repeat(4, minmax(0, 1fr)); gap: 12px; margin-bottom: 22px; }}
  .kpi {{ background: #f1f5f9; border-radius: 8px; padding: 12px; }}
  .kpi .k {{ font-size: 11px; color: #64748b; text-transform: uppercase; }}
  .kpi .v {{ font-size: 16px; font-weight: 700; margin-top: 4px; color: #0f172a; }}
  table {{ width: 100%; border-collapse: collapse; font-size: 13px; }}
  th {{ text-align: left; background: #f1f5f9; padding: 10px; border-bottom: 2px solid #cbd5e1; color: #334155; }}
  td {{ padding: 10px; border-bottom: 1px solid #e2e8f0; vertical-align: top; }}
  .desc {{ margin-top: 4px; color: #475569; font-size: 12px; }}
  .sev {{ display: inline-block; padding: 2px 8px; border-radius: 4px; font-size: 11px; font-weight: 700; }}
  .sev.err {{ background: #fee2e2; color: #991b1b; }}
  .sev.warn {{ background: #fef3c7; color: #92400e; }}
  .sev.info {{ background: #dbeafe; color: #1e40af; }}
  .empty {{ text-align: center; color: #166534; font-weight: 600; padding: 20px; }}
</style>
</head>
<body>
<div class="card">
  <div class="header">
    <div>
      <h1>OdakPDF Ön Kontrol (Preflight) Uyumluluk Raporu</h1>
      <div class="meta">Belge: <strong>{doc_title}</strong> &middot; Profil: <strong>{profile_label}</strong> &middot; Tarih: {checked_at}</div>
    </div>
    {status_badge}
  </div>
  <div class="grid">
    <div class="kpi"><div class="k">Sayfa / Hata</div><div class="v">{pages} sayfa &middot; {errs} hata</div></div>
    <div class="kpi"><div class="k">Yazı Tipleri</div><div class="v">{f_emb} / {f_tot} gömülü</div></div>
    <div class="kpi"><div class="k">Görsel DPI</div><div class="v">{min_dpi_text}</div></div>
    <div class="kpi"><div class="k">Çıktı Amacı</div><div class="v">{oi}</div></div>
  </div>
  <table>
    <thead>
      <tr><th style="width:90px">Düzey</th><th>Bulgu ve Açıklama</th><th style="width:130px">Sayfalar</th><th style="width:150px">Durum</th></tr>
    </thead>
    <tbody>
      {rows}
    </tbody>
  </table>
</div>
</body>
</html>"#,
        doc_title = escape_html(document_name),
        profile_label = escape_html(summary.profile.label_tr()),
        checked_at = escape_html(&summary.checked_at_tr),
        status_badge = status_badge,
        pages = summary.total_pages,
        errs = summary.error_count,
        f_emb = summary.fonts_embedded,
        f_tot = summary.fonts_checked,
        min_dpi_text = escape_html(&min_dpi_text),
        oi = escape_html(
            summary
                .output_intent_name
                .as_deref()
                .unwrap_or(if summary.has_output_intent { "Mevcut" } else { "Yok" })
        ),
        rows = rows,
    );

    if let Some(parent) = target_path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(target_path, html.as_bytes())?;
    Ok(())
}
