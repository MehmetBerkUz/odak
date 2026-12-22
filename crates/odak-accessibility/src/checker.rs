use std::collections::BTreeSet;
use std::path::Path;

use chrono::Local;
use lopdf::{Dictionary, Document, Object, ObjectId};
use odak_convert_ocr::xml_util::xml_escape_text;
use odak_core::{object_to_text, pdf_text_object, PdfSession};
use odak_forms::list_form_fields;
use odak_stream_editor::parse_page_editable_model;

use crate::error::AccessibilityError;
use crate::model::{
    AccessibilityCategory, AccessibilityIssue, AccessibilityReport, AccessibilitySeverity,
    AutoTagOptions, StructRole, StructTagNode,
};
use crate::struct_tree::{apply_accessibility_meta_in_tx, auto_tag_in_tx, read_structure_tree};

#[derive(Default)]
struct TreeStats {
    total_tags: u32,
    figures_count: u32,
    figures_missing_alt: u32,
    figure_missing_pages: BTreeSet<u32>,
    headings_count: u32,
    heading_levels: Vec<(u8, u32)>,
    tables_count: u32,
    tables_without_headers: u32,
    table_pages: BTreeSet<u32>,
}

fn collect_tree_stats(nodes: &[StructTagNode], stats: &mut TreeStats) {
    for n in nodes {
        stats.total_tags += 1;
        match n.role {
            StructRole::Figure => {
                stats.figures_count += 1;
                let has_alt = n
                    .alt_text
                    .as_deref()
                    .map(|s| !s.trim().is_empty())
                    .unwrap_or(false);
                if !has_alt {
                    stats.figures_missing_alt += 1;
                    if let Some(p) = n.page_number {
                        stats.figure_missing_pages.insert(p);
                    }
                }
            }
            StructRole::H1 => {
                stats.headings_count += 1;
                stats.heading_levels.push((1, n.page_number.unwrap_or(1)));
            }
            StructRole::H2 => {
                stats.headings_count += 1;
                stats.heading_levels.push((2, n.page_number.unwrap_or(1)));
            }
            StructRole::H3 => {
                stats.headings_count += 1;
                stats.heading_levels.push((3, n.page_number.unwrap_or(1)));
            }
            StructRole::H4 => {
                stats.headings_count += 1;
                stats.heading_levels.push((4, n.page_number.unwrap_or(1)));
            }
            StructRole::Table => {
                stats.tables_count += 1;
                if let Some(p) = n.page_number {
                    stats.table_pages.insert(p);
                }
                if !subtree_contains_role(&n.children, StructRole::TH) {
                    stats.tables_without_headers += 1;
                }
            }
            _ => {}
        }
        collect_tree_stats(&n.children, stats);
    }
}

fn subtree_contains_role(nodes: &[StructTagNode], role: StructRole) -> bool {
    for n in nodes {
        if n.role == role || subtree_contains_role(&n.children, role) {
            return true;
        }
    }
    false
}

fn has_pdf_ua_xmp(doc: &Document) -> bool {
    let Ok(root_id) = doc.trailer.get(b"Root").and_then(|o| o.as_reference()) else {
        return false;
    };
    let Ok(cat) = doc.get_dictionary(root_id) else {
        return false;
    };
    let Ok(meta_id) = cat.get(b"Metadata").and_then(|o| o.as_reference()) else {
        return false;
    };
    let Ok(stream) = doc.get_object(meta_id).and_then(|o| o.as_stream()) else {
        return false;
    };
    let raw = stream
        .decompressed_content()
        .unwrap_or_else(|_| stream.content.clone());
    let text = String::from_utf8_lossy(&raw);
    text.contains("pdfuaid:part") && text.contains("1")
}

fn resolve_page_resources_ref(doc: &Document, page_id: ObjectId) -> Option<&Dictionary> {
    let mut cur = Some(page_id);
    for _ in 0..16 {
        let id = cur?;
        let d = doc.get_dictionary(id).ok()?;
        match d.get(b"Resources") {
            Ok(Object::Reference(rid)) => return doc.get_dictionary(*rid).ok(),
            Ok(Object::Dictionary(rd)) => return Some(rd),
            _ => {}
        }
        cur = d.get(b"Parent").ok().and_then(|o| o.as_reference().ok());
    }
    None
}

fn check_fonts_tounicode(doc: &Document) -> (usize, Vec<u32>) {
    let mut missing_pages = BTreeSet::new();
    let mut checked = 0usize;
    for (&page_num, &page_id) in &doc.get_pages() {
        let Some(res) = resolve_page_resources_ref(doc, page_id) else {
            continue;
        };
        let font_dict = match res.get(b"Font") {
            Ok(Object::Reference(id)) => doc.get_dictionary(*id).ok(),
            Ok(Object::Dictionary(d)) => Some(d),
            _ => None,
        };
        let Some(fonts) = font_dict else {
            continue;
        };
        for (_, fobj) in fonts.iter() {
            let Ok(fid) = fobj.as_reference() else {
                continue;
            };
            let Ok(fd) = doc.get_dictionary(fid) else {
                continue;
            };
            checked += 1;
            let has_tu = fd.has(b"ToUnicode");
            let subtype = fd.get(b"Subtype").and_then(|o| o.as_name()).unwrap_or(b"");
            if subtype == b"Type0" && !has_tu {
                missing_pages.insert(page_num);
            }
        }
    }
    (checked, missing_pages.into_iter().collect())
}

/// Belgeyi 10 temel PDF/UA-1 (ISO 14289-1) erişilebilirlik kuralına göre denetler.
pub fn check_pdf_ua_compliance(doc: &Document) -> AccessibilityReport {
    let mut issues: Vec<AccessibilityIssue> = Vec::new();

    let root_dict = doc
        .trailer
        .get(b"Root")
        .and_then(|o| o.as_reference())
        .ok()
        .and_then(|id| doc.get_dictionary(id).ok());

    let doc_title = doc
        .trailer
        .get(b"Info")
        .and_then(|o| o.as_reference())
        .ok()
        .and_then(|id| doc.get_dictionary(id).ok())
        .and_then(|d| d.get(b"Title").ok())
        .and_then(object_to_text)
        .filter(|s| !s.trim().is_empty());

    let display_doc_title = root_dict
        .and_then(|c| c.get(b"ViewerPreferences").ok())
        .and_then(|vp| match vp {
            Object::Reference(id) => doc.get_dictionary(*id).ok(),
            Object::Dictionary(d) => Some(d),
            _ => None,
        })
        .and_then(|d| d.get(b"DisplayDocTitle").ok())
        .and_then(|o| o.as_bool().ok())
        .unwrap_or(false);

    let document_lang = root_dict
        .and_then(|c| c.get(b"Lang").ok())
        .and_then(object_to_text)
        .filter(|s| !s.trim().is_empty());

    let marked_tagged = root_dict
        .and_then(|c| c.get(b"MarkInfo").ok())
        .and_then(|mi| match mi {
            Object::Reference(id) => doc.get_dictionary(*id).ok(),
            Object::Dictionary(d) => Some(d),
            _ => None,
        })
        .and_then(|d| d.get(b"Marked").ok())
        .and_then(|o| o.as_bool().ok())
        .unwrap_or(false);

    let tree = read_structure_tree(doc);
    let has_struct_tree = !tree.is_empty();
    let pdf_ua_xmp = has_pdf_ua_xmp(doc);

    let mut stats = TreeStats::default();
    collect_tree_stats(&tree, &mut stats);

    // 1. UA-META-01: Başlık & DisplayDocTitle
    if doc_title.is_some() && display_doc_title {
        issues.push(AccessibilityIssue {
            rule_id: "UA-META-01".into(),
            clause_pdf_ua: "ISO 14289-1 §7.1".into(),
            severity: AccessibilitySeverity::Pass,
            category: AccessibilityCategory::DocumentMeta,
            title_tr: "Belge başlığı ve pencere başlık ayarı mevcut".into(),
            description_tr: format!(
                "Belge başlığı ('{}') tanımlı ve DisplayDocTitle etkin.",
                doc_title.as_deref().unwrap_or("")
            ),
            page_numbers: vec![],
            fixable: false,
            fix_hint_tr: None,
        });
    } else {
        issues.push(AccessibilityIssue {
            rule_id: "UA-META-01".into(),
            clause_pdf_ua: "ISO 14289-1 §7.1".into(),
            severity: AccessibilitySeverity::Error,
            category: AccessibilityCategory::DocumentMeta,
            title_tr: "Belge başlığı veya DisplayDocTitle eksik".into(),
            description_tr: "Ekran okuyucuların belgeyi tanıtabilmesi için /Info /Title ve /ViewerPreferences /DisplayDocTitle = true olmalıdır.".into(),
            page_numbers: vec![],
            fixable: true,
            fix_hint_tr: Some("Otomatik düzeltme ile varsayılan başlık ve DisplayDocTitle ekleyin.".into()),
        });
    }

    // 2. UA-LANG-01: Belge doğal dili (/Lang)
    if let Some(lang) = &document_lang {
        issues.push(AccessibilityIssue {
            rule_id: "UA-LANG-01".into(),
            clause_pdf_ua: "ISO 14289-1 §7.2".into(),
            severity: AccessibilitySeverity::Pass,
            category: AccessibilityCategory::Language,
            title_tr: "Belge doğal dili tanımlı".into(),
            description_tr: format!("Katalog /Lang değeri: '{lang}'."),
            page_numbers: vec![],
            fixable: false,
            fix_hint_tr: None,
        });
    } else {
        issues.push(AccessibilityIssue {
            rule_id: "UA-LANG-01".into(),
            clause_pdf_ua: "ISO 14289-1 §7.2".into(),
            severity: AccessibilitySeverity::Error,
            category: AccessibilityCategory::Language,
            title_tr: "Belge doğal dili (/Lang) tanımlanmamış".into(),
            description_tr: "Türkçe veya İngilizce sesli okuma telaffuzu için /Catalog /Lang (örn. tr-TR) zorunludur.".into(),
            page_numbers: vec![],
            fixable: true,
            fix_hint_tr: Some("Belge dilini tr-TR olarak ayarlayın.".into()),
        });
    }

    // 3. UA-TAG-01: Yapı ağacı (/StructTreeRoot & /MarkInfo /Marked)
    if marked_tagged && has_struct_tree {
        issues.push(AccessibilityIssue {
            rule_id: "UA-TAG-01".into(),
            clause_pdf_ua: "ISO 14289-1 §7.1".into(),
            severity: AccessibilitySeverity::Pass,
            category: AccessibilityCategory::StructureTree,
            title_tr: "Belge etiketli ve yapı ağacı (/StructTreeRoot) mevcut".into(),
            description_tr: format!("Toplam {} yapı etiketi düğümü doğrulandı.", stats.total_tags),
            page_numbers: vec![],
            fixable: false,
            fix_hint_tr: None,
        });
    } else {
        issues.push(AccessibilityIssue {
            rule_id: "UA-TAG-01".into(),
            clause_pdf_ua: "ISO 14289-1 §7.1".into(),
            severity: AccessibilitySeverity::Error,
            category: AccessibilityCategory::StructureTree,
            title_tr: "Belge etiketlenmemiş (StructTreeRoot veya Marked eksik)".into(),
            description_tr: "Erişilebilir okuma sırası için /MarkInfo /Marked = true ve /StructTreeRoot ağacı gereklidir.".into(),
            page_numbers: vec![],
            fixable: true,
            fix_hint_tr: Some("Otomatik Etiketle ile belge yapısını oluşturun.".into()),
        });
    }

    // 4. UA-XMP-01: PDF/UA XMP tanımlayıcısı
    if pdf_ua_xmp {
        issues.push(AccessibilityIssue {
            rule_id: "UA-XMP-01".into(),
            clause_pdf_ua: "ISO 14289-1 §5".into(),
            severity: AccessibilitySeverity::Pass,
            category: AccessibilityCategory::DocumentMeta,
            title_tr: "PDF/UA-1 XMP tanımlayıcısı mevcut".into(),
            description_tr: "pdfuaid:part = 1 üstverisi belgede tanımlı.".into(),
            page_numbers: vec![],
            fixable: false,
            fix_hint_tr: None,
        });
    } else {
        issues.push(AccessibilityIssue {
            rule_id: "UA-XMP-01".into(),
            clause_pdf_ua: "ISO 14289-1 §5".into(),
            severity: AccessibilitySeverity::Warning,
            category: AccessibilityCategory::DocumentMeta,
            title_tr: "PDF/UA-1 XMP tanımlayıcısı eksik".into(),
            description_tr: "Standart doğrulayıcıların belgeyi PDF/UA-1 olarak tanıması için XMP pdfuaid:part=1 eklenmesi önerilir.".into(),
            page_numbers: vec![],
            fixable: true,
            fix_hint_tr: Some("Otomatik düzeltme ile XMP akışı yazın.".into()),
        });
    }

    // 5. UA-HEAD-01: Başlık hiyerarşisi
    let mut skipped_level_pages = BTreeSet::new();
    let mut prev_lvl = 0u8;
    for &(lvl, pg) in &stats.heading_levels {
        if prev_lvl > 0 && lvl > prev_lvl + 1 {
            skipped_level_pages.insert(pg);
        }
        prev_lvl = lvl;
    }
    if !skipped_level_pages.is_empty() {
        issues.push(AccessibilityIssue {
            rule_id: "UA-HEAD-01".into(),
            clause_pdf_ua: "ISO 14289-1 §7.4.2".into(),
            severity: AccessibilitySeverity::Warning,
            category: AccessibilityCategory::Headings,
            title_tr: "Başlık düzeylerinde atlama saptandı".into(),
            description_tr: "Örn. H1 ardından H2 yerine doğrudan H3 kullanılmış.".into(),
            page_numbers: skipped_level_pages.into_iter().collect(),
            fixable: false,
            fix_hint_tr: Some("Yapı Etiketleri panelinden başlık rollerini sırayla düzenleyin.".into()),
        });
    } else {
        issues.push(AccessibilityIssue {
            rule_id: "UA-HEAD-01".into(),
            clause_pdf_ua: "ISO 14289-1 §7.4.2".into(),
            severity: AccessibilitySeverity::Pass,
            category: AccessibilityCategory::Headings,
            title_tr: "Başlık hiyerarşisi tutarlı".into(),
            description_tr: format!("{} başlık etiketi incelendi.", stats.headings_count),
            page_numbers: vec![],
            fixable: false,
            fix_hint_tr: None,
        });
    }

    // 6. UA-ALT-01: Görseller için alternatif metin (/Alt)
    if stats.figures_missing_alt > 0 {
        issues.push(AccessibilityIssue {
            rule_id: "UA-ALT-01".into(),
            clause_pdf_ua: "ISO 14289-1 §7.3".into(),
            severity: AccessibilitySeverity::Error,
            category: AccessibilityCategory::ImagesAltText,
            title_tr: "Alternatif metni (/Alt) eksik görseller var".into(),
            description_tr: format!(
                "{} /Figure etiketinde açıklayıcı /Alt metni bulunmuyor.",
                stats.figures_missing_alt
            ),
            page_numbers: stats.figure_missing_pages.into_iter().collect(),
            fixable: false,
            fix_hint_tr: Some("Yapı Etiketleri panelinde görseli seçip Alternatif Metin ekleyin.".into()),
        });
    } else {
        issues.push(AccessibilityIssue {
            rule_id: "UA-ALT-01".into(),
            clause_pdf_ua: "ISO 14289-1 §7.3".into(),
            severity: AccessibilitySeverity::Pass,
            category: AccessibilityCategory::ImagesAltText,
            title_tr: "Tüm etiketli görseller alternatif metne sahip".into(),
            description_tr: format!("{} görsel etiketi denetlendi.", stats.figures_count),
            page_numbers: vec![],
            fixable: false,
            fix_hint_tr: None,
        });
    }

    // 7. UA-TBL-01: Tablo başlık hücreleri (/TH)
    if stats.tables_without_headers > 0 {
        issues.push(AccessibilityIssue {
            rule_id: "UA-TBL-01".into(),
            clause_pdf_ua: "ISO 14289-1 §7.5".into(),
            severity: AccessibilitySeverity::Warning,
            category: AccessibilityCategory::Tables,
            title_tr: "Başlık hücresi (/TH) olmayan tablo bulundu".into(),
            description_tr: format!("{} tablo etiketinde /TH başlık hücresi eksik.", stats.tables_without_headers),
            page_numbers: stats.table_pages.into_iter().collect(),
            fixable: false,
            fix_hint_tr: Some("Tablo başlık satırındaki hücrelere TH rolü atayın.".into()),
        });
    } else {
        issues.push(AccessibilityIssue {
            rule_id: "UA-TBL-01".into(),
            clause_pdf_ua: "ISO 14289-1 §7.5".into(),
            severity: AccessibilitySeverity::Pass,
            category: AccessibilityCategory::Tables,
            title_tr: "Tablo başlık yapısı uyumlu".into(),
            description_tr: format!("{} tablo etiketi kontrol edildi.", stats.tables_count),
            page_numbers: vec![],
            fixable: false,
            fix_hint_tr: None,
        });
    }

    // 8. UA-FORM-01: Form alanları (/TU açıklama ipucu)
    let forms = list_form_fields(doc);
    let forms_count = forms.len() as u32;
    let mut form_missing_pages = BTreeSet::new();
    let mut forms_missing_tooltip = 0u32;
    for f in &forms {
        if f.tooltip.trim().is_empty() {
            forms_missing_tooltip += 1;
            form_missing_pages.insert(f.page_number);
        }
    }
    if forms_missing_tooltip > 0 {
        issues.push(AccessibilityIssue {
            rule_id: "UA-FORM-01".into(),
            clause_pdf_ua: "ISO 14289-1 §7.18".into(),
            severity: AccessibilitySeverity::Error,
            category: AccessibilityCategory::Forms,
            title_tr: "Açıklama ipucu (/TU) eksik form alanları".into(),
            description_tr: format!(
                "{forms_count} form alanından {forms_missing_tooltip} tanesinde ekran okuyucu ipucu (/TU) yok."
            ),
            page_numbers: form_missing_pages.into_iter().collect(),
            fixable: true,
            fix_hint_tr: Some("Otomatik düzeltme ile alan adından /TU açıklaması üretin.".into()),
        });
    } else {
        issues.push(AccessibilityIssue {
            rule_id: "UA-FORM-01".into(),
            clause_pdf_ua: "ISO 14289-1 §7.18".into(),
            severity: AccessibilitySeverity::Pass,
            category: AccessibilityCategory::Forms,
            title_tr: "Form alan açıklamaları (/TU) eksiksiz".into(),
            description_tr: format!("{forms_count} form alanı denetlendi."),
            page_numbers: vec![],
            fixable: false,
            fix_hint_tr: None,
        });
    }

    // 9. UA-LINK-01: Köprü açıklamaları (/Contents)
    let mut links_missing_pages = BTreeSet::new();
    let mut links_missing_cnt = 0u32;
    for &page_num in doc.get_pages().keys() {
        if let Ok(model) = parse_page_editable_model(doc, page_num) {
            for link in model.hyperlinks {
                if let Ok(d) = doc.get_dictionary(link.annot_id) {
                    let has_contents = d
                        .get(b"Contents")
                        .ok()
                        .and_then(object_to_text)
                        .map(|s| !s.trim().is_empty())
                        .unwrap_or(false);
                    if !has_contents {
                        links_missing_cnt += 1;
                        links_missing_pages.insert(page_num);
                    }
                }
            }
        }
    }
    if links_missing_cnt > 0 {
        issues.push(AccessibilityIssue {
            rule_id: "UA-LINK-01".into(),
            clause_pdf_ua: "ISO 14289-1 §7.18.5".into(),
            severity: AccessibilitySeverity::Warning,
            category: AccessibilityCategory::Links,
            title_tr: "Açıklaması (/Contents) eksik köprüler var".into(),
            description_tr: format!("{links_missing_cnt} köprüde ekran okuyucu açıklaması bulunmuyor."),
            page_numbers: links_missing_pages.into_iter().collect(),
            fixable: true,
            fix_hint_tr: Some("Otomatik düzeltme ile köprü hedefinden açıklama üretin.".into()),
        });
    } else {
        issues.push(AccessibilityIssue {
            rule_id: "UA-LINK-01".into(),
            clause_pdf_ua: "ISO 14289-1 §7.18.5".into(),
            severity: AccessibilitySeverity::Pass,
            category: AccessibilityCategory::Links,
            title_tr: "Tüm köprü açıklamaları uygun".into(),
            description_tr: "Eksik köprü açıklaması saptanmadı.".into(),
            page_numbers: vec![],
            fixable: false,
            fix_hint_tr: None,
        });
    }

    // 10. UA-FONT-01: Unicode ToUnicode eşlemesi
    let (fonts_checked, missing_tu_pages) = check_fonts_tounicode(doc);
    if !missing_tu_pages.is_empty() {
        issues.push(AccessibilityIssue {
            rule_id: "UA-FONT-01".into(),
            clause_pdf_ua: "ISO 14289-1 §7.21.7".into(),
            severity: AccessibilitySeverity::Warning,
            category: AccessibilityCategory::FontsUnicode,
            title_tr: "ToUnicode eşlemesi eksik bileşik yazı tipleri".into(),
            description_tr: "Bazı Type0 yazı tiplerinde Türkçe karakterlerin doğru okunması için /ToUnicode CMap tablosu eksik.".into(),
            page_numbers: missing_tu_pages,
            fixable: false,
            fix_hint_tr: Some("Metinleri OdakPDF düzenleyiciyle Unicode yazı tipinde yeniden kaydedin.".into()),
        });
    } else {
        issues.push(AccessibilityIssue {
            rule_id: "UA-FONT-01".into(),
            clause_pdf_ua: "ISO 14289-1 §7.21.7".into(),
            severity: AccessibilitySeverity::Pass,
            category: AccessibilityCategory::FontsUnicode,
            title_tr: "Yazı tipi Unicode eşlemesi sağlıklı".into(),
            description_tr: format!("{fonts_checked} yazı tipi kaynağı kontrol edildi."),
            page_numbers: vec![],
            fixable: false,
            fix_hint_tr: None,
        });
    }

    let error_count = issues
        .iter()
        .filter(|i| i.severity == AccessibilitySeverity::Error)
        .count() as u32;
    let warning_count = issues
        .iter()
        .filter(|i| i.severity == AccessibilitySeverity::Warning)
        .count() as u32;
    let pass_count = issues
        .iter()
        .filter(|i| i.severity == AccessibilitySeverity::Pass)
        .count() as u32;
    let total_rules = issues.len().max(1) as f32;
    let weighted = (pass_count as f32) + (warning_count as f32) * 0.5;
    let score_percent = ((weighted / total_rules) * 100.0).round().clamp(0.0, 100.0) as u8;

    AccessibilityReport {
        passed: error_count == 0,
        score_percent,
        pdf_ua_identifier_present: pdf_ua_xmp,
        marked_tagged,
        has_struct_tree,
        display_doc_title,
        document_lang,
        document_title: doc_title,
        total_tags: stats.total_tags,
        figures_count: stats.figures_count,
        figures_missing_alt: stats.figures_missing_alt,
        headings_count: stats.headings_count,
        tables_count: stats.tables_count,
        forms_count,
        forms_missing_tooltip,
        error_count,
        warning_count,
        pass_count,
        issues,
        checked_at_tr: Local::now().format("%d.%m.%Y %H:%M").to_string(),
    }
}

/// Düzeltilebilir PDF/UA sorunlarını tek geri alınabilir işlemde giderir ve yeni raporu döndürür.
pub fn autofix_pdf_ua_issues(
    session: &mut PdfSession,
    default_lang: &str,
) -> Result<AccessibilityReport, AccessibilityError> {
    let lang = {
        let l = default_lang.trim();
        if l.is_empty() {
            "tr-TR".to_string()
        } else {
            l.to_string()
        }
    };

    session.apply_mutation_with("PDF/UA Otomatik Erişilebilirlik Düzeltmesi", |tx| {
        let existing_tree = read_structure_tree(tx.doc());
        if existing_tree.is_empty() {
            auto_tag_in_tx(
                tx,
                &AutoTagOptions {
                    document_lang: lang.clone(),
                    document_title: None,
                    mark_pdf_ua_xmp: true,
                    set_display_doc_title: true,
                    overwrite_existing: false,
                },
            )?;
        } else {
            apply_accessibility_meta_in_tx(tx, &lang, None, true, true)?;
        }

        // Eksik form /TU ipuçlarını alan adından doldur
        let forms = list_form_fields(tx.doc());
        for f in forms {
            if f.tooltip.trim().is_empty() {
                if let Ok(mut wd) = tx.doc().get_dictionary(f.widget_id).cloned() {
                    let friendly = f.name.replace('_', " ");
                    wd.set("TU", pdf_text_object(&friendly));
                    tx.set_object(f.widget_id, Object::Dictionary(wd));
                }
            }
        }

        // Eksik köprü /Contents açıklamalarını doldur
        let pages: Vec<u32> = tx.doc().get_pages().keys().copied().collect();
        for p in pages {
            if let Ok(model) = parse_page_editable_model(tx.doc(), p) {
                for link in model.hyperlinks {
                    if let Ok(mut d) = tx.doc().get_dictionary(link.annot_id).cloned() {
                        let has_c = d
                            .get(b"Contents")
                            .ok()
                            .and_then(object_to_text)
                            .map(|s| !s.trim().is_empty())
                            .unwrap_or(false);
                        if !has_c {
                            let desc = match link.target {
                                odak_stream_editor::HyperlinkTarget::InternalPage {
                                    page_number,
                                    ..
                                } => format!("Belge içi sayfa {page_number} bağlantısı"),
                                odak_stream_editor::HyperlinkTarget::ExternalUrl { url } => {
                                    format!("Dış bağlantı: {url}")
                                }
                                odak_stream_editor::HyperlinkTarget::LocalFile { path } => {
                                    format!("Yerel dosya bağlantısı: {path}")
                                }
                            };
                            d.set("Contents", pdf_text_object(&desc));
                            tx.set_object(link.annot_id, Object::Dictionary(d));
                        }
                    }
                }
            }
        }

        Ok(check_pdf_ua_compliance(tx.doc()))
    })
}

/// Erişilebilirlik raporunu tamamen çevrimdışı, tek dosyalı UTF-8 Türkçe HTML olarak kaydeder.
pub fn export_accessibility_report_html(
    report: &AccessibilityReport,
    doc_name: &str,
    output_path: &Path,
) -> Result<(), AccessibilityError> {
    if let Some(parent) = output_path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }

    let badge = if report.passed {
        "<span style=\"background:#065f46;color:#fff;padding:4px 10px;border-radius:999px;font-size:12px;font-weight:700\">UYUMLU</span>"
    } else {
        "<span style=\"background:#991b1b;color:#fff;padding:4px 10px;border-radius:999px;font-size:12px;font-weight:700\">DÜZELTME GEREKLİ</span>"
    };

    let mut rows = String::new();
    for issue in &report.issues {
        let (sev_label, sev_bg, sev_fg) = match issue.severity {
            AccessibilitySeverity::Error => ("Hata", "#fee2e2", "#991b1b"),
            AccessibilitySeverity::Warning => ("Uyarı", "#fef3c7", "#92400e"),
            AccessibilitySeverity::Info => ("Bilgi", "#e0f2fe", "#075985"),
            AccessibilitySeverity::Pass => ("Geçti", "#dcfce7", "#166534"),
        };
        let pages_txt = if issue.page_numbers.is_empty() {
            "—".to_string()
        } else {
            issue
                .page_numbers
                .iter()
                .map(|p| p.to_string())
                .collect::<Vec<_>>()
                .join(", ")
        };
        rows.push_str(&format!(
            "<tr>\
             <td><code>{}</code><div style=\"font-size:11px;color:#64748b\">{}</div></td>\
             <td><span style=\"background:{sev_bg};color:{sev_fg};padding:2px 8px;border-radius:999px;font-weight:600;font-size:12px\">{sev_label}</span></td>\
             <td><strong>{}</strong><div style=\"font-size:12px;color:#475569\">{}</div></td>\
             <td>{pages_txt}</td>\
             </tr>\n",
            xml_escape_text(&issue.rule_id),
            xml_escape_text(&issue.clause_pdf_ua),
            xml_escape_text(&issue.title_tr),
            xml_escape_text(&issue.description_tr),
        ));
    }

    let html = format!(
        "<!doctype html>\n<html lang=\"tr\">\n<head>\n<meta charset=\"utf-8\"/>\n\
         <title>PDF/UA Erişilebilirlik Raporu — {}</title>\n\
         <style>\
         body{{font-family:system-ui,-apple-system,Segoe UI,Roboto,sans-serif;background:#f8fafc;color:#0f172a;margin:0;padding:24px}}\
         .card{{max-width:960px;margin:0 auto;background:#fff;border:1px solid #cbd5e1;border-radius:12px;padding:24px}}\
         table{{width:100%;border-collapse:collapse;margin-top:16px}}\
         th,td{{text-align:left;padding:10px;border-bottom:1px solid #e2e8f0;vertical-align:top;font-size:13px}}\
         th{{background:#f1f5f9;font-weight:700}}\
         .kpis{{display:grid;grid-template-columns:repeat(4,1fr);gap:12px;margin:16px 0}}\
         .kpi{{background:#f8fafc;border:1px solid #e2e8f0;border-radius:8px;padding:12px}}\
         </style>\n</head>\n<body>\n<div class=\"card\">\n\
         <div style=\"display:flex;justify-content:space-between;align-items:center\">\
         <div><h1 style=\"margin:0;font-size:20px\">PDF/UA-1 Erişilebilirlik Raporu</h1>\
         <div style=\"color:#64748b;font-size:13px;margin-top:4px\">{} • {}</div></div>{badge}</div>\n\
         <div class=\"kpis\">\
         <div class=\"kpi\"><div style=\"font-size:11px;color:#64748b\">Erişilebilirlik Puanı</div><div style=\"font-size:22px;font-weight:700\">%{}</div></div>\
         <div class=\"kpi\"><div style=\"font-size:11px;color:#64748b\">Hata / Uyarı</div><div style=\"font-size:22px;font-weight:700\">{} / {}</div></div>\
         <div class=\"kpi\"><div style=\"font-size:11px;color:#64748b\">Yapı Etiketi</div><div style=\"font-size:22px;font-weight:700\">{}</div></div>\
         <div class=\"kpi\"><div style=\"font-size:11px;color:#64748b\">Belge Dili</div><div style=\"font-size:22px;font-weight:700\">{}</div></div>\
         </div>\n\
         <table><thead><tr><th>Kural</th><th>Durum</th><th>Bulgu</th><th>Sayfalar</th></tr></thead>\n\
         <tbody>\n{rows}</tbody></table>\n</div>\n</body>\n</html>\n",
        xml_escape_text(doc_name),
        xml_escape_text(doc_name),
        xml_escape_text(&report.checked_at_tr),
        report.score_percent,
        report.error_count,
        report.warning_count,
        report.total_tags,
        xml_escape_text(report.document_lang.as_deref().unwrap_or("—")),
    );

    std::fs::write(output_path, html.as_bytes())?;
    Ok(())
}
