use std::path::PathBuf;

use odak_accessibility::{
    add_structure_tag, auto_tag_document, autofix_pdf_ua_issues, check_pdf_ua_compliance,
    export_accessibility_report_html, extract_document_reading_sentences, update_structure_tag,
    AddTagRequest, AutoTagOptions, StructRole, TagUpdateRequest,
};
use odak_annot::{
    add_dynamic_stamp, add_sticky_note, add_text_markup, compare_documents,
    export_annotations_xfdf, import_annotations_xfdf, list_annotations, AnnotationKind,
    CompareOptions, DynamicStampPreset, DynamicStampRequest, StickyNoteIcon, StickyNoteRequest,
    TextMarkupRequest, XfdfImportMode,
};
use odak_convert_ocr::{
    convert_file_to_pdf_session, get_ocr_environment_status, pdf_to_docx, pdf_to_html,
    pdf_to_images, pdf_to_pptx, pdf_to_xlsx, DocxExportOptions, HtmlExportOptions,
    ImageExportOptions, PptxExportOptions, ToPdfOptions, XlsxExportOptions,
};
use odak_core::{
    create_ocg_layer, new_bookmark, read_bookmarks, read_ocg_layers, write_bookmarks, PdfSession,
};
use odak_fonts::FontRegistry;
use odak_forms::{
    aggregate_forms_to_spreadsheet, create_form_field, export_form_data, import_form_data,
    list_form_fields, set_form_field_value, update_form_field, CalcOp, CalculationSpec,
    CreateFormFieldRequest, FieldFormatKind, FormAggregateFormat, FormAggregateOptions,
    FormDataFormat, FormFieldKind, FormTextAlign, UpdateFormFieldRequest, ValidationSpec,
    VisibilityAction, VisibilityOp, VisibilityRule,
};
use odak_optimize_preflight::{
    convert_to_pdf_a, convert_to_pdf_x, flatten_document, run_preflight_check, FlattenOptions,
    PdfAConformance, PdfAConvertOptions, PdfXConformance, PdfXConvertOptions, PreflightOptions,
    PreflightProfile,
};
use odak_pages::{
    apply_bates_numbering, crop_pages, resize_pages, rotate_pages, BatesConfig, CropSpec,
    PageOrientation, PageRangeFilter, StandardPageSize,
};
use odak_platform_win::{list_local_voices, TtsController};
use odak_render::{extract_page_text, search_document, PdfRenderEngine, TileRequest};
use odak_stream_editor::{
    add_text_block, apply_headers_footers, apply_watermark, edit_paragraph,
    parse_page_editable_model, HeaderFooterConfig, PageRangeSpec, TextStyleSpec, WatermarkConfig,
    WatermarkContent, WatermarkLayer,
};
use odak_tr_locale::SearchOptions;

fn temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("odak_e2e_{label}_{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).expect("geçici test dizini oluşturulmalı");
    dir
}

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("workspace kökü bulunmalı")
        .to_path_buf()
}

fn assert_no_temp_files(dir: &PathBuf) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let name = entry.unwrap().file_name().to_string_lossy().into_owned();
        assert!(!name.ends_with(".odak-tmp"), "Artık geçici dosya kaldı: {name}");
    }
}

#[test]
fn e2e_turkish_unicode_edit_search_undo_and_atomic_save() {
    let dir = temp_dir("edit_search");
    let registry = FontRegistry::new();
    let engine = PdfRenderEngine::default();
    let mut session = PdfSession::create_blank_with_pages(2, 595.28, 841.89);

    add_text_block(
        &mut session,
        1,
        [72.0, 720.0, 500.0, 780.0],
        "İstanbul ve Işık Üniversitesi — Çağdaş Şehirler (çÇğĞıİöÖşŞüÜ)",
        &TextStyleSpec::default(),
        &registry,
    )
    .expect("1. sayfaya Türkçe metin eklenebilmeli");

    add_text_block(
        &mut session,
        2,
        [72.0, 720.0, 500.0, 780.0],
        "İkinci sayfa English summary and 1.250,50 TL.",
        &TextStyleSpec::default(),
        &registry,
    )
    .expect("2. sayfaya karma metin eklenebilmeli");

    // Türkçe i↔İ ve ı↔I duyarlı arama
    let opts = SearchOptions {
        case_sensitive: false,
        whole_word: true,
        use_regex: false,
        turkish_locale: true,
    };
    let hits_i = search_document(&session.doc, "istanbul", &opts).unwrap();
    assert!(!hits_i.is_empty(), "'istanbul' araması 'İstanbul' eşleşmesini bulmalı");
    let hits_dotless = search_document(&session.doc, "ışık", &opts).unwrap();
    assert!(!hits_dotless.is_empty(), "'ışık' araması 'Işık' eşleşmesini bulmalı");

    // Gerçek içerik akışında paragraf düzenleme + Undo/Redo
    let model = parse_page_editable_model(&session.doc, 1).unwrap();
    let p_id = model.paragraphs[0].block_id.clone();
    edit_paragraph(
        &mut session,
        1,
        &p_id,
        "İzmir ve Iğdır — Güncellenmiş Türkçe Paragraf",
        &TextStyleSpec::default(),
        &registry,
    )
    .expect("paragraf düzenlenebilmeli");
    assert!(extract_page_text(&session.doc, 1)
        .unwrap()
        .full_text
        .contains("İzmir"));

    session.undo().unwrap();
    assert!(extract_page_text(&session.doc, 1)
        .unwrap()
        .full_text
        .contains("İstanbul"));
    session.redo().unwrap();
    assert!(extract_page_text(&session.doc, 1)
        .unwrap()
        .full_text
        .contains("İzmir"));

    // Üstbilgi/altbilgi + filigran
    apply_headers_footers(
        &mut session,
        &HeaderFooterConfig {
            top_left: "OdakPDF Raporu".into(),
            ..Default::default()
        },
        &registry,
    )
    .unwrap();
    apply_watermark(
        &mut session,
        &WatermarkConfig {
            content: WatermarkContent::Text {
                text: "TASLAK".into(),
                font_family: "Liberation Sans".into(),
                font_size: 42.0,
                color_rgb: [0.7, 0.7, 0.7],
            },
            opacity: 0.25,
            angle_deg: 45.0,
            layer: WatermarkLayer::BehindContent,
            page_range: PageRangeSpec::All,
        },
        &registry,
    )
    .unwrap();

    // Atomik kayıt + yeniden aç + PNG çizim doğrulaması
    let pdf_path = dir.join("e2e_turkce.pdf");
    let report = session.save_as(&pdf_path).unwrap();
    assert!(report.bytes_written > 0);
    assert_no_temp_files(&dir);

    let reopened = PdfSession::open(&pdf_path).unwrap();
    assert_eq!(reopened.page_count(), 2);
    let png = engine
        .render_page_png_cached(
            &reopened.id,
            reopened.revision,
            &reopened.doc,
            &TileRequest {
                page_number: 1,
                dpi: 96.0,
                clip_px: None,
            },
        )
        .expect("PNG çizimi çalışmalı");
    assert!(png.starts_with(&[0x89, b'P', b'N', b'G']));

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn e2e_pages_annotations_compare_and_xfdf_roundtrip() {
    let registry = FontRegistry::new();
    let engine = PdfRenderEngine::default();

    let mut s1 = PdfSession::create_blank_with_pages(2, 595.28, 841.89);
    add_text_block(
        &mut s1,
        1,
        [72.0, 740.0, 480.0, 780.0],
        "Sözleşme Madde 1: Ödeme tutarı 1.000,00 TL.",
        &TextStyleSpec::default(),
        &registry,
    )
    .unwrap();

    let mut s2 = PdfSession::from_bytes(&{
        let mut buf = Vec::new();
        s1.doc.save_to(&mut buf).unwrap();
        buf
    })
    .unwrap();
    let m2 = parse_page_editable_model(&s2.doc, 1).unwrap();
    edit_paragraph(
        &mut s2,
        1,
        &m2.paragraphs[0].block_id,
        "Sözleşme Madde 1: Ödeme tutarı 1.500,00 TL.",
        &TextStyleSpec::default(),
        &registry,
    )
    .unwrap();

    // Karşılaştırma
    let diff = compare_documents(
        &engine,
        &s1.doc,
        "v1.pdf",
        &s2.doc,
        "v2.pdf",
        &CompareOptions::default(),
    )
    .expect("belge karşılaştırma çalışmalı");
    assert!(diff.total_text_changes > 0, "Türkçe tutar farkı yakalanmalı");

    // Sayfa yönetimi + Bates
    rotate_pages(&mut s1, &[1], 90).unwrap();
    rotate_pages(&mut s1, &[1], -90).unwrap();
    crop_pages(
        &mut s1,
        &CropSpec::Margins {
            top_pt: 6.0,
            bottom_pt: 6.0,
            left_pt: 6.0,
            right_pt: 6.0,
        },
        &PageRangeFilter::All,
        false,
    )
    .unwrap();
    resize_pages(
        &mut s1,
        StandardPageSize::A4,
        PageOrientation::Portrait,
        true,
        &PageRangeFilter::All,
    )
    .unwrap();
    apply_bates_numbering(&mut s1, &BatesConfig::default(), &registry).unwrap();

    // Açıklamalar + Türkçe dinamik damga + XFDF gidiş-dönüş
    add_text_markup(
        &mut s1,
        &TextMarkupRequest {
            page_number: 1,
            kind: AnnotationKind::Highlight,
            rect: [72.0, 740.0, 260.0, 760.0],
            quad_points: None,
            color_rgb: [1.0, 0.9, 0.2],
            opacity: 0.45,
            author: "Çağlar".into(),
            contents: "Önemli madde".into(),
            subject: None,
        },
    )
    .unwrap();
    add_sticky_note(
        &mut s1,
        &StickyNoteRequest {
            page_number: 1,
            point: [420.0, 740.0],
            icon: StickyNoteIcon::Comment,
            color_rgb: [1.0, 0.85, 0.1],
            opacity: 1.0,
            author: "Ayşe".into(),
            contents: "Türkçe inceleme notu: ışığı kontrol et.".into(),
            subject: None,
        },
    )
    .unwrap();
    add_dynamic_stamp(
        &mut s1,
        &registry,
        &DynamicStampRequest {
            page_number: 1,
            preset: DynamicStampPreset::Approved,
            title_override: None,
            reviewer_name: Some("Mehmet".into()),
            include_datetime: true,
            rect: [350.0, 650.0, 520.0, 704.0],
            color_rgb: None,
            opacity: 0.9,
            angle_deg: -10.0,
            author: "Mehmet".into(),
            contents: Some("Onaylandı".into()),
        },
    )
    .unwrap();

    let xfdf = export_annotations_xfdf(&s1.doc, "sozlesme.pdf", None);
    assert!(xfdf.contains("Türkçe inceleme notu"));
    let mut fresh = PdfSession::create_blank_with_pages(2, 595.28, 841.89);
    let imp = import_annotations_xfdf(&mut fresh, &registry, &xfdf, XfdfImportMode::Merge).unwrap();
    assert!(imp.imported_count >= 3);
    assert!(list_annotations(&fresh.doc, None).len() >= 3);
}

#[test]
fn e2e_bidirectional_office_html_image_and_ocr_assets() {
    let dir = temp_dir("convert");
    let registry = FontRegistry::new();
    let engine = PdfRenderEngine::default();
    let mut session = PdfSession::create_blank(595.28, 841.89);

    add_text_block(
        &mut session,
        1,
        [72.0, 740.0, 520.0, 790.0],
        "Çevrimdışı Rapor — İstanbul 2026 (çğıöşü ÇĞİÖŞÜ)",
        &TextStyleSpec::default(),
        &registry,
    )
    .unwrap();

    let docx_path = dir.join("rapor.docx");
    let xlsx_path = dir.join("rapor.xlsx");
    let pptx_path = dir.join("rapor.pptx");
    let html_path = dir.join("rapor.html");
    let img_dir = dir.join("gorseller");

    pdf_to_docx(&session.doc, &docx_path, &DocxExportOptions::default()).unwrap();
    pdf_to_xlsx(&session.doc, &xlsx_path, &XlsxExportOptions::default()).unwrap();
    pdf_to_pptx(&session.doc, &engine, &pptx_path, &PptxExportOptions::default()).unwrap();
    pdf_to_html(&session.doc, &engine, &html_path, &HtmlExportOptions::default()).unwrap();
    let img_rep = pdf_to_images(
        &session.doc,
        &engine,
        &img_dir,
        "sayfa",
        &ImageExportOptions::default(),
    )
    .unwrap();
    assert!(!img_rep.files.is_empty());

    // HTML -> PDF geri dönüşümü Türkçe karakterleri korumalı
    let (back_from_html, _msg) =
        convert_file_to_pdf_session(&html_path, &ToPdfOptions::default(), &registry).unwrap();
    let txt = extract_page_text(&back_from_html.doc, 1).unwrap().full_text;
    assert!(txt.contains("İstanbul") && txt.contains("Çevrimdışı"));

    // Paketli çevrimdışı OCR dil modelleri mevcut olmalı
    let ocr_status = get_ocr_environment_status();
    assert!(ocr_status.has_tur, "resources/tessdata/tur.traineddata mevcut olmalı");
    assert!(ocr_status.has_eng, "resources/tessdata/eng.traineddata mevcut olmalı");

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn e2e_forms_js_aggregation_flatten_pdfa_and_pdfx() {
    let dir = temp_dir("forms_standards");
    let registry = FontRegistry::new();
    let mut session = PdfSession::create_blank(595.28, 841.89);

    create_form_field(
        &mut session,
        &registry,
        &CreateFormFieldRequest {
            page_number: 1,
            kind: FormFieldKind::Text,
            name: "Adet".into(),
            tooltip: "Ürün adedi".into(),
            rect: [70.0, 740.0, 150.0, 764.0],
            default_value: "4".into(),
            export_value: "Yes".into(),
            options: vec![],
            required: true,
            read_only: false,
            multiline: false,
            align: FormTextAlign::Right,
            font_family: "Liberation Sans".into(),
            font_size: 11.0,
        },
    )
    .unwrap();
    create_form_field(
        &mut session,
        &registry,
        &CreateFormFieldRequest {
            page_number: 1,
            kind: FormFieldKind::Text,
            name: "Fiyat".into(),
            tooltip: "Birim fiyat".into(),
            rect: [170.0, 740.0, 270.0, 764.0],
            default_value: "250,25".into(),
            export_value: "Yes".into(),
            options: vec![],
            required: true,
            read_only: false,
            multiline: false,
            align: FormTextAlign::Right,
            font_family: "Liberation Sans".into(),
            font_size: 11.0,
        },
    )
    .unwrap();
    let toplam = create_form_field(
        &mut session,
        &registry,
        &CreateFormFieldRequest {
            page_number: 1,
            kind: FormFieldKind::Text,
            name: "Toplam".into(),
            tooltip: "Toplam tutar".into(),
            rect: [290.0, 740.0, 410.0, 764.0],
            default_value: "".into(),
            export_value: "Yes".into(),
            options: vec![],
            required: false,
            read_only: true,
            multiline: false,
            align: FormTextAlign::Right,
            font_family: "Liberation Sans".into(),
            font_size: 11.0,
        },
    )
    .unwrap();
    let rec = update_form_field(
        &mut session,
        &registry,
        &UpdateFormFieldRequest {
            widget_id: toplam.widget_id,
            name: None,
            tooltip: None,
            rect: None,
            value: None,
            default_value: None,
            export_value: None,
            options: None,
            required: None,
            read_only: None,
            multiline: None,
            hidden: None,
            align: None,
            font_family: None,
            font_size: None,
            calculation: Some(CalculationSpec::Preset {
                op: CalcOp::Product,
                source_fields: vec!["Adet".into(), "Fiyat".into()],
                decimal_places: 2,
                turkish_format: true,
            }),
            validation: Some(ValidationSpec {
                format: FieldFormatKind::NumberTr,
                min_number: None,
                max_number: None,
                pattern: None,
                custom_js: None,
                custom_error_tr: None,
            }),
            visibility_rule: Some(Some(VisibilityRule {
                trigger_field: "Adet".into(),
                op: VisibilityOp::NotEmpty,
                target_value: "".into(),
                action: VisibilityAction::ShowWhenMatched,
            })),
        },
    )
    .unwrap();
    assert_eq!(
        rec.fields.iter().find(|f| f.name == "Toplam").unwrap().value,
        "1.001,00"
    );

    // XFDF ve CSV dışa/içe aktarım + çoklu form XLSX birleştirme
    let xfdf_file = dir.join("form.xfdf");
    export_form_data(&session, FormDataFormat::Xfdf, &xfdf_file).unwrap();
    set_form_field_value(&mut session, &registry, "Adet", "2").unwrap();
    import_form_data(&mut session, &registry, &xfdf_file, None).unwrap();
    assert_eq!(
        list_form_fields(&session.doc)
            .iter()
            .find(|f| f.name == "Toplam")
            .unwrap()
            .value,
        "1.001,00"
    );

    let f1 = dir.join("f1.pdf");
    let f2 = dir.join("f2.pdf");
    session.save_as(&f1).unwrap();
    set_form_field_value(&mut session, &registry, "Adet", "5").unwrap();
    session.save_as(&f2).unwrap();

    let agg_xlsx = dir.join("toplu.xlsx");
    let agg_rep = aggregate_forms_to_spreadsheet(
        &[f1, f2],
        &agg_xlsx,
        &FormAggregateOptions {
            format: FormAggregateFormat::Xlsx,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(agg_rep.rows_exported, 2);

    // Düzleştir -> PDF/A-2b -> PDF/X-1a (CMYK) ve Preflight denetimleri
    let flat_rep = flatten_document(&mut session, &registry, &FlattenOptions::default()).unwrap();
    assert!(flat_rep.form_fields_flattened >= 3);

    let pdfa_out = dir.join("arsiv_pdfa2b.pdf");
    let pdfa_rep = convert_to_pdf_a(
        &mut session,
        &registry,
        &PdfAConvertOptions {
            conformance: PdfAConformance::PdfA2b,
            ..Default::default()
        },
        Some(&pdfa_out),
    )
    .unwrap();
    assert!(pdfa_rep.preflight_after.passed);

    let pdfx_out = dir.join("baski_pdfx1a.pdf");
    let pdfx_rep = convert_to_pdf_x(
        &mut session,
        &registry,
        &PdfXConvertOptions {
            conformance: PdfXConformance::PdfX1a,
            ..Default::default()
        },
        Some(&pdfx_out),
    )
    .unwrap();
    assert!(pdfx_rep.preflight_after.passed);

    let pf = run_preflight_check(
        &session.doc,
        &PreflightOptions {
            profile: PreflightProfile::PdfX1a,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(pf.passed);

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn e2e_pdf_ua_accessibility_tts_order_and_offline_html_report() {
    let dir = temp_dir("a11y");
    let registry = FontRegistry::new();
    let mut session = PdfSession::create_blank(595.28, 841.89);

    add_text_block(
        &mut session,
        1,
        [72.0, 740.0, 520.0, 790.0],
        "Erişilebilir Türkçe Rapor. This sentence is English.",
        &TextStyleSpec::default(),
        &registry,
    )
    .unwrap();

    let sents = extract_document_reading_sentences(&session.doc, Some(1)).unwrap();
    assert!(sents.len() >= 2);
    assert!(sents.iter().any(|s| s.detected_lang == "tr-TR"));
    assert!(sents.iter().any(|s| s.detected_lang == "en-US"));

    let tags = auto_tag_document(&mut session, &AutoTagOptions::default()).unwrap();
    let doc_id = tags[0].object_id;
    let updated = add_structure_tag(
        &mut session,
        &AddTagRequest {
            parent_object_id: doc_id,
            role: StructRole::Figure,
            page_number: 1,
            text_preview: "Logo".into(),
            alt_text: None,
            lang: Some("tr-TR".into()),
            bbox: None,
        },
    )
    .unwrap();
    let fig_id = updated[0]
        .children
        .iter()
        .find(|n| n.role == StructRole::Figure)
        .unwrap()
        .object_id
        .unwrap();
    update_structure_tag(
        &mut session,
        &TagUpdateRequest {
            object_id: fig_id,
            role: None,
            alt_text: Some(Some("OdakPDF kurumsal logosu".into())),
            actual_text: None,
            lang: None,
        },
    )
    .unwrap();

    let fixed = autofix_pdf_ua_issues(&mut session, "tr-TR").unwrap();
    assert!(fixed.passed);
    let rep = check_pdf_ua_compliance(&session.doc);
    assert!(rep.passed);

    let html_path = dir.join("erisilebilirlik.html");
    export_accessibility_report_html(&rep, "ornek.pdf", &html_path).unwrap();
    let html = std::fs::read_to_string(&html_path).unwrap();
    assert!(!html.contains("http://") && !html.contains("https://"));

    let _ = list_local_voices();
    let tts = TtsController::new();
    assert!(tts.stop().is_ok());

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn e2e_large_250_page_stress_and_atomic_overwrite_safety() {
    let dir = temp_dir("stress_250");
    let mut session = PdfSession::create_blank_with_pages(250, 595.28, 841.89);

    let mut b1 = new_bookmark("1. Bölüm: İstanbul", Some(1));
    b1.children
        .push(new_bookmark("1.1 Alt Başlık: ÇĞİÖŞÜ", Some(125)));
    write_bookmarks(&mut session, &[b1]).unwrap();
    create_ocg_layer(&mut session, "Teknik Çizim", true).unwrap();

    let path = dir.join("stres_250.pdf");
    session.save_as(&path).unwrap();
    // Aynı dosyanın üzerine atomik kayıt testi
    session.save().unwrap();
    assert_no_temp_files(&dir);

    let reopened = PdfSession::open(&path).unwrap();
    assert_eq!(reopened.page_count(), 250);
    assert_eq!(read_bookmarks(&reopened.doc).len(), 1);
    assert_eq!(read_ocg_layers(&reopened.doc).len(), 1);

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn e2e_packaging_resources_csp_and_offline_firewall() {
    let root = workspace_root();

    // 1. tauri.conf.json kontrolü
    let conf_text = std::fs::read_to_string(root.join("src-tauri/tauri.conf.json")).unwrap();
    let conf: serde_json::Value = serde_json::from_str(&conf_text).unwrap();
    let csp = conf["app"]["security"]["csp"].as_str().unwrap();
    assert!(csp.contains("connect-src 'none'"));
    assert!(csp.contains("object-src 'none'"));
    assert_eq!(conf["bundle"]["windows"]["nsis"]["languages"][0], "Turkish");
    assert_eq!(conf["bundle"]["windows"]["wix"]["language"], "tr-TR");
    assert_eq!(conf["bundle"]["windows"]["webviewInstallMode"]["type"], "skip");
    assert!(conf["bundle"]["resources"].is_object());

    // 2. capabilities/default.json kontrolü
    let caps = std::fs::read_to_string(root.join("src-tauri/capabilities/default.json")).unwrap();
    assert!(!caps.contains("http:"));
    assert!(!caps.contains("shell:"));
    assert!(!caps.contains("updater:"));

    // 3. Paketli çevrimdışı varlıklar diskte mevcut olmalı
    let ttf_count = std::fs::read_dir(root.join("resources/fonts"))
        .unwrap()
        .filter_map(Result::ok)
        .filter(|e| e.path().extension().and_then(|x| x.to_str()) == Some("ttf"))
        .count();
    assert!(ttf_count >= 12, "En az 12 Liberation TTF olmalı, bulunan: {ttf_count}");
    for rel in [
        "resources/icc/sRGB.icc",
        "resources/icc/CMYK_Coated.icc",
        "resources/tessdata/tur.traineddata",
        "resources/tessdata/eng.traineddata",
        "resources/MANIFEST.txt",
        "src-tauri/icons/32x32.png",
        "src-tauri/icons/128x128.png",
        "src-tauri/icons/128x128@2x.png",
        "src-tauri/icons/icon.ico",
    ] {
        assert!(root.join(rel).is_file(), "Eksik dağıtım varlığı: {rel}");
    }

    // 4. Paketleme betiği, release iş akışı ve Türkçe README mevcut olmalı
    for rel in [
        "scripts/package-windows.ps1",
        ".github/workflows/windows-release.yml",
        "README.md",
    ] {
        assert!(root.join(rel).is_file(), "Eksik paketleme/belge dosyası: {rel}");
    }

    // 5. Ön yüz kaynak kodunda ağ istemcisi veya yer tutucu bulunmamalı
    fn scan_frontend_dir(dir: &std::path::Path, out: &mut Vec<PathBuf>) {
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_dir() {
                    if p.file_name().and_then(|n| n.to_str()) == Some("__tests__") {
                        continue;
                    }
                    scan_frontend_dir(&p, out);
                } else if matches!(
                    p.extension().and_then(|e| e.to_str()),
                    Some("ts") | Some("tsx")
                ) {
                    out.push(p);
                }
            }
        }
    }
    let mut ts_files = Vec::new();
    scan_frontend_dir(&root.join("src"), &mut ts_files);
    assert!(!ts_files.is_empty());
    let forbidden_frontend = [
        "fetch(",
        "XMLHttpRequest",
        "new WebSocket",
        "axios",
        "tauri-plugin-http",
        "tauri-plugin-updater",
        "notifyPhasePending",
        "onPhasePending",
        "sonraki geliştirme faz",
    ];
    for file in ts_files {
        let content = std::fs::read_to_string(&file).unwrap();
        for bad in forbidden_frontend {
            assert!(
                !content.contains(bad),
                "{} içinde yasaklı ağ/yer tutucu kalıbı bulundu: '{bad}'",
                file.display()
            );
        }
    }
}

#[test]
fn e2e_debug_regression_serde_double_option_empty_file_and_reedit() {
    let dir = temp_dir("regression");
    let registry = FontRegistry::new();

    // 1. Boş dosya (0 bayt) mmap OS hatası yerine temiz PDF ayrıştırma hatası vermeli
    let empty_file = dir.join("bos.pdf");
    std::fs::write(&empty_file, b"").unwrap();
    let open_err = PdfSession::open(&empty_file).err().expect("0 bayt dosya hata vermeli");
    assert!(open_err.to_string().contains("boş"));
    assert!(PdfSession::from_bytes(&[]).is_err());

    // 2. Çok sayfalı boş belgede her sayfanın kendi bağımsız /Resources sözlüğü olmalı
    let mut session = PdfSession::create_blank_with_pages(3, 595.28, 841.89);
    let p1 = session.page_object_id(1).unwrap();
    let p2 = session.page_object_id(2).unwrap();
    let r1 = session.doc.get_dictionary(p1).unwrap().get(b"Resources").unwrap().as_reference().unwrap();
    let r2 = session.doc.get_dictionary(p2).unwrap().get(b"Resources").unwrap().as_reference().unwrap();
    assert_ne!(r1, r2, "Sayfalar kendi bağımsız /Resources nesnelerine sahip olmalı");

    // 3. Serde double_option: JSON'da null -> Some(None) (sil), eksik alan -> None (değiştirme)
    let clear_form: UpdateFormFieldRequest = serde_json::from_str(
        r#"{"widget_id":[10,0],"visibility_rule":null}"#,
    )
    .unwrap();
    assert_eq!(clear_form.visibility_rule, Some(None));
    let keep_form: UpdateFormFieldRequest =
        serde_json::from_str(r#"{"widget_id":[10,0]}"#).unwrap();
    assert_eq!(keep_form.visibility_rule, None);

    let clear_annot: odak_annot::UpdateAnnotationRequest = serde_json::from_str(
        r#"{"page_number":1,"annot_id":[11,0],"interior_rgb":null}"#,
    )
    .unwrap();
    assert_eq!(clear_annot.interior_rgb, Some(None));
    let keep_annot: odak_annot::UpdateAnnotationRequest =
        serde_json::from_str(r#"{"page_number":1,"annot_id":[11,0]}"#).unwrap();
    assert_eq!(keep_annot.interior_rgb, None);

    let clear_tag: TagUpdateRequest = serde_json::from_str(
        r#"{"object_id":[12,0],"alt_text":null,"actual_text":null,"lang":null}"#,
    )
    .unwrap();
    assert_eq!(clear_tag.alt_text, Some(None));
    assert_eq!(clear_tag.actual_text, Some(None));
    assert_eq!(clear_tag.lang, Some(None));
    let keep_tag: TagUpdateRequest =
        serde_json::from_str(r#"{"object_id":[12,0]}"#).unwrap();
    assert_eq!(keep_tag.alt_text, None);
    assert_eq!(keep_tag.actual_text, None);
    assert_eq!(keep_tag.lang, None);

    // 4. Türkçe paragrafı ekle -> kaydet -> yeniden aç -> İKİNCİ KEZ düzenle (ToUnicode gidiş-dönüş)
    add_text_block(
        &mut session,
        1,
        [72.0, 720.0, 500.0, 780.0],
        "İlk Türkçe Metin: Çağrı, Işık, İstanbul (çğıöşü ÇĞİÖŞÜ)",
        &TextStyleSpec::default(),
        &registry,
    )
    .unwrap();
    let pdf_path = dir.join("reedit_tr.pdf");
    session.save_as(&pdf_path).unwrap();

    let mut reopened = PdfSession::open(&pdf_path).unwrap();
    let m1 = parse_page_editable_model(&reopened.doc, 1).unwrap();
    assert!(m1.paragraphs[0].text.contains("İstanbul"));
    assert!(m1.paragraphs[0].text.contains("Işık"));

    edit_paragraph(
        &mut reopened,
        1,
        &m1.paragraphs[0].block_id,
        "İkinci Kez Düzenlenen Türkçe Metin: Şişli & Üsküdar (ĞğİıÖöŞşÜüÇç)",
        &TextStyleSpec::default(),
        &registry,
    )
    .unwrap();
    let extracted = extract_page_text(&reopened.doc, 1).unwrap().full_text;
    assert!(extracted.contains("Şişli"));
    assert!(extracted.contains("Üsküdar"));
    assert!(extracted.contains("ĞğİıÖöŞşÜüÇç"));

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn e2e_annotation_and_form_appearance_visual_pixel_rendering() {
    let registry = FontRegistry::new();
    let engine = PdfRenderEngine::default();
    let mut session = PdfSession::create_blank(595.28, 841.89);

    let count_non_white = |bytes: &[u8]| -> usize {
        let img = engine
            .render_page(
                bytes,
                &TileRequest {
                    page_number: 1,
                    dpi: 96.0,
                    clip_px: None,
                },
            )
            .unwrap();
        img.rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| px[0] < 250 || px[1] < 250 || px[2] < 250)
            .count()
    };

    let blank_non_white = count_non_white(&session.to_bytes().unwrap());
    assert_eq!(blank_non_white, 0, "Boş sayfa tamamen beyaz çizilmeli");

    // 1. Döndürülmüş Türkçe dinamik damga (/AP /N Form XObject)
    add_dynamic_stamp(
        &mut session,
        &registry,
        &DynamicStampRequest {
            page_number: 1,
            preset: DynamicStampPreset::Approved,
            title_override: None,
            reviewer_name: Some("Çağrı Özdemir".into()),
            include_datetime: true,
            rect: [180.0, 620.0, 380.0, 680.0],
            color_rgb: Some([0.07, 0.49, 0.24]),
            opacity: 0.95,
            angle_deg: -12.0,
            author: "Çağrı".into(),
            contents: Some("ONAYLANDI".into()),
        },
    )
    .unwrap();
    let after_stamp = count_non_white(&session.to_bytes().unwrap());
    assert!(
        after_stamp > 500,
        "Türkçe dinamik damga /AP /N çizimde görünür pikseller üretmeli (bulunan: {after_stamp})"
    );

    // 2. Metin vurgulama açıklaması (sıfıra yakın tıklama dikdörtgeni de güvenle klamp edilmeli)
    let tiny_hl = add_text_markup(
        &mut session,
        &TextMarkupRequest {
            page_number: 1,
            kind: AnnotationKind::Highlight,
            rect: [100.0, 500.0, 100.0, 500.0],
            quad_points: None,
            color_rgb: [1.0, 0.85, 0.1],
            opacity: 0.6,
            author: "Test".into(),
            contents: String::new(),
            subject: None,
        },
    )
    .unwrap();
    assert!(tiny_hl.rect[2] - tiny_hl.rect[0] >= 4.0);
    assert!(tiny_hl.rect[3] - tiny_hl.rect[1] >= 4.0);

    // 3. Türkçe AcroForm metin alanı (/AP /N alt-kümelenmiş yazı tipiyle)
    let field = create_form_field(
        &mut session,
        &registry,
        &CreateFormFieldRequest {
            page_number: 1,
            kind: FormFieldKind::Text,
            name: "AdSoyad".into(),
            tooltip: "Ad Soyad".into(),
            rect: [80.0, 380.0, 340.0, 412.0],
            default_value: "".into(),
            export_value: "Yes".into(),
            options: vec![],
            required: false,
            read_only: false,
            multiline: false,
            align: FormTextAlign::Left,
            font_family: "Liberation Sans".into(),
            font_size: 12.0,
        },
    )
    .unwrap();
    set_form_field_value(&mut session, &registry, &field.name, "Şule Işık — İstanbul").unwrap();
    let after_form = count_non_white(&session.to_bytes().unwrap());
    assert!(
        after_form > after_stamp + 200,
        "Doldurulan Türkçe AcroForm alanı çizimde ek görünür pikseller üretmeli ({after_form} vs {after_stamp})"
    );
}


