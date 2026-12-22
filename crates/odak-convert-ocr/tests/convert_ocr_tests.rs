use std::io::Cursor;
use std::path::PathBuf;

use base64::engine::general_purpose::STANDARD as BASE64_STD;
use base64::Engine;
use image::{DynamicImage, GrayImage, ImageEncoder, ImageFormat, RgbaImage};
use odak_convert_ocr::pdf_builder::{
    render_rich_document_to_session, RichBlock, RichDocument, RichRun, RichTableCell, TextAlign,
};
use odak_convert_ocr::xml_util::{parse_xml, sanitize_xml_text};
use odak_convert_ocr::zip_io::{ZipArchive, ZipWriter};
use odak_convert_ocr::{
    convert_files_to_pdf_session, docx_to_pdf_session, estimate_skew_angle_deg,
    get_ocr_environment_status, html_to_pdf_session, images_to_pdf_session, pdf_to_docx,
    pdf_to_html, pdf_to_images, pdf_to_pptx, pdf_to_xlsx, pptx_to_pdf_session,
    rotate_gray_bilinear_white, run_ocr_on_document, xlsx_to_pdf_session, DocxExportOptions,
    HtmlExportMode, HtmlExportOptions, ImageExportFormat, ImageExportOptions, OcrLanguage,
    OcrOptions, OcrOutputMode, PdfPageFitMode, PptxExportMode, PptxExportOptions, ToPdfOptions,
    XlsxExportOptions, XlsxSheetMode,
};
use odak_core::PdfSession;
use odak_fonts::FontRegistry;
use odak_render::{extract_page_text, search_document, PdfRenderEngine, TileRequest};
use odak_stream_editor::parse_page_editable_model;
use odak_tr_locale::SearchOptions;
use uuid::Uuid;

struct TempDir(PathBuf);
impl TempDir {
    fn new(prefix: &str) -> Self {
        let p = std::env::temp_dir().join(format!("{prefix}_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&p).unwrap();
        Self(p)
    }
}
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn build_sample_turkish_pdf(registry: &FontRegistry) -> PdfSession {
    let doc = RichDocument {
        title: "İstanbul Mühendislik Raporu".to_string(),
        blocks: vec![
            RichBlock::Heading {
                level: 1,
                runs: vec![RichRun::plain("1. İstanbul Şişli Raporu (çÇğĞıİöÖşŞüÜ)")],
            },
            RichBlock::Paragraph {
                runs: vec![RichRun {
                    text: "Bu belge OdakPDF ile çevrimdışı olarak üretilmiştir. Işık ölçümleri."
                        .to_string(),
                    bold: false,
                    italic: false,
                    font_size: 11.5,
                    ..RichRun::default()
                }],
                align: TextAlign::Left,
                space_after_pt: 8.0,
                is_list_item: false,
            },
            RichBlock::Table {
                rows: vec![
                    vec![
                        RichTableCell::from_text("Şehir", true),
                        RichTableCell::from_text("Tarih", true),
                        RichTableCell::from_text("Bedel (TL)", true),
                    ],
                    vec![
                        RichTableCell::from_text("İzmir", false),
                        RichTableCell::from_text("18.12.2026", false),
                        RichTableCell::from_text("1.234,56", false),
                    ],
                    vec![
                        RichTableCell::from_text("Şanlıurfa", false),
                        RichTableCell::from_text("19.12.2026", false),
                        RichTableCell::from_text("42,50", false),
                    ],
                ],
            },
            RichBlock::PageBreak,
            RichBlock::Heading {
                level: 2,
                runs: vec![RichRun::plain("2. Sayfa: Değerlendirme ve Sonuç")],
            },
            RichBlock::Paragraph {
                runs: vec![RichRun::plain(
                    "Çağdaş yapı standartları Türkçe karakterlerle eksiksiz korunur.",
                )],
                align: TextAlign::Left,
                space_after_pt: 6.0,
                is_list_item: false,
            },
        ],
        ..RichDocument::default()
    };
    render_rich_document_to_session(&doc, registry).unwrap()
}

#[test]
fn test_zip_and_xml_turkish_roundtrip() {
    let mut zw = ZipWriter::new();
    let entry_name = "İstanbul/Şişli_Raporu_ÇĞİÖŞÜ.xml";
    let raw_msg = "Türkiye & Bağlam \u{0001} Işık Ölçümü (çÇğĞıİöÖşŞüÜ)";
    let safe = sanitize_xml_text(raw_msg);
    assert!(!safe.contains('\u{0001}'));

    let xml = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
        <belge ad=\"Şartname &amp; Öz\">\n\
          <icerik><![CDATA[Işık & Gülşen]]></icerik>\n\
        </belge>".to_string();
    zw.add_utf8_text(entry_name, &xml).unwrap();
    let zip_bytes = zw.finish().unwrap();

    let arch = ZipArchive::from_bytes(&zip_bytes).unwrap();
    assert!(arch.contains(entry_name));
    let loaded = arch.get_utf8(entry_name).unwrap();
    let node = parse_xml(&loaded).unwrap();
    assert_eq!(node.attr("ad"), Some("Şartname & Öz"));
    assert_eq!(node.child("icerik").unwrap().collect_text(), "Işık & Gülşen");
}

#[test]
fn test_pdf_docx_bidirectional_turkish_and_tables() {
    let dir = TempDir::new("odak_docx_rt");
    let registry = FontRegistry::new();
    let src = build_sample_turkish_pdf(&registry);
    let docx_path = dir.0.join("rapor.docx");

    let rep = pdf_to_docx(&src.doc, &docx_path, &DocxExportOptions::default()).unwrap();
    assert_eq!(rep.pages_processed, 2);
    assert!(rep.items_exported >= 4);
    assert!(docx_path.is_file());

    // OOXML yapısı ve Türkçe dil etiketi doğrulaması
    let docx_bytes = std::fs::read(&docx_path).unwrap();
    let arch = ZipArchive::from_bytes(&docx_bytes).unwrap();
    let doc_xml = arch.get_utf8("word/document.xml").unwrap();
    let styles_xml = arch.get_utf8("word/styles.xml").unwrap();
    assert!(styles_xml.contains("tr-TR"));
    assert!(doc_xml.contains("<w:tbl>"));
    assert!(doc_xml.contains("İstanbul"));
    assert!(doc_xml.contains("İzmir"));
    assert!(doc_xml.contains("Şanlıurfa"));

    // DOCX -> PDF geri dönüşümü
    let roundtrip = docx_to_pdf_session(&docx_path, &registry).unwrap();
    assert!(roundtrip.page_count() >= 1);
    let mut full_text = String::new();
    for p in 1..=roundtrip.page_count() {
        full_text.push_str(&extract_page_text(&roundtrip.doc, p).unwrap().full_text);
        full_text.push('\n');
    }
    assert!(full_text.contains("İstanbul"));
    assert!(full_text.contains("çÇğĞıİöÖşŞüÜ"));
    assert!(full_text.contains("İzmir"));
    assert!(full_text.contains("Şanlıurfa"));
}

#[test]
fn test_pdf_xlsx_bidirectional_turkish_and_numbers() {
    let dir = TempDir::new("odak_xlsx_rt");
    let registry = FontRegistry::new();
    let src = build_sample_turkish_pdf(&registry);
    let xlsx_path = dir.0.join("tablolar.xlsx");

    let rep = pdf_to_xlsx(
        &src.doc,
        &xlsx_path,
        &XlsxExportOptions {
            page_range: None,
            sheet_mode: XlsxSheetMode::OneSheetPerPage,
            parse_turkish_numbers: true,
        },
    )
    .unwrap();
    assert_eq!(rep.pages_processed, 2);

    let xlsx_bytes = std::fs::read(&xlsx_path).unwrap();
    let arch = ZipArchive::from_bytes(&xlsx_bytes).unwrap();
    let ss_xml = arch.get_utf8("xl/sharedStrings.xml").unwrap();
    let sheet1_xml = arch.get_utf8("xl/worksheets/sheet1.xml").unwrap();
    assert!(ss_xml.contains("İzmir"));
    assert!(ss_xml.contains("Şanlıurfa"));
    assert!(ss_xml.contains("18.12.2026")); // Tarih metin olarak kalmalı!
    assert!(sheet1_xml.contains("<v>1234.56</v>"));
    assert!(sheet1_xml.contains("<v>42.5</v>"));

    let roundtrip = xlsx_to_pdf_session(&xlsx_path, &registry).unwrap();
    assert!(roundtrip.page_count() >= 2);
    let p1_text = extract_page_text(&roundtrip.doc, 1).unwrap().full_text;
    assert!(p1_text.contains("İzmir"));
    assert!(p1_text.contains("1234.56"));
}

#[test]
fn test_pdf_pptx_bidirectional_turkish_slides() {
    let dir = TempDir::new("odak_pptx_rt");
    let registry = FontRegistry::new();
    let engine = PdfRenderEngine::default();
    let src = build_sample_turkish_pdf(&registry);

    let pptx_edit = dir.0.join("sunum_duzenlenebilir.pptx");
    let rep_edit = pdf_to_pptx(
        &src.doc,
        &engine,
        &pptx_edit,
        &PptxExportOptions {
            page_range: None,
            mode: PptxExportMode::EditableSlides,
            dpi: 120.0,
        },
    )
    .unwrap();
    assert_eq!(rep_edit.pages_processed, 2);

    let arch = ZipArchive::from_bytes(&std::fs::read(&pptx_edit).unwrap()).unwrap();
    let s1 = arch.get_utf8("ppt/slides/slide1.xml").unwrap();
    assert!(s1.contains("İstanbul"));
    assert!(arch.contains("ppt/slides/slide2.xml"));

    let roundtrip = pptx_to_pdf_session(&pptx_edit, &registry).unwrap();
    assert_eq!(roundtrip.page_count(), 2);
    assert!(extract_page_text(&roundtrip.doc, 1)
        .unwrap()
        .full_text
        .contains("İstanbul"));
    assert!(extract_page_text(&roundtrip.doc, 2)
        .unwrap()
        .full_text
        .contains("Değerlendirme"));

    let pptx_vis = dir.0.join("sunum_gorsel.pptx");
    let rep_vis = pdf_to_pptx(
        &src.doc,
        &engine,
        &pptx_vis,
        &PptxExportOptions {
            page_range: Some("1".into()),
            mode: PptxExportMode::VisualSlideImages,
            dpi: 96.0,
        },
    )
    .unwrap();
    assert_eq!(rep_vis.pages_processed, 1);
    let vis_pdf = pptx_to_pdf_session(&pptx_vis, &registry).unwrap();
    assert_eq!(vis_pdf.page_count(), 1);
}

#[test]
fn test_pdf_html_bidirectional_and_offline_guard() {
    let dir = TempDir::new("odak_html_rt");
    let registry = FontRegistry::new();
    let engine = PdfRenderEngine::default();
    let src = build_sample_turkish_pdf(&registry);
    let html_path = dir.0.join("cikti.html");

    let rep = pdf_to_html(
        &src.doc,
        &engine,
        &html_path,
        &HtmlExportOptions {
            page_range: None,
            mode: HtmlExportMode::SemanticFlow,
            embed_images_base64: true,
            dpi: 120.0,
        },
    )
    .unwrap();
    assert_eq!(rep.pages_processed, 2);
    let html_text = std::fs::read_to_string(&html_path).unwrap();
    assert!(html_text.contains("<meta charset=\"UTF-8\">"));
    assert!(html_text.contains("<table>"));
    assert!(!html_text.contains("https://"));

    // Çevrimdışı koruma: harici http/https görselleri ağa çıkmadan engelle, yerel base64 PNG'yi göm
    let tiny_img = RgbaImage::from_pixel(16, 16, image::Rgba([20, 90, 200, 255]));
    let mut png_buf = Vec::new();
    DynamicImage::ImageRgba8(tiny_img)
        .write_to(&mut Cursor::new(&mut png_buf), ImageFormat::Png)
        .unwrap();
    let b64 = BASE64_STD.encode(&png_buf);

    let custom_html = dir.0.join("giris.html");
    let html_content = format!(
        "<!DOCTYPE html><html lang=\"tr\"><head><title>Çağdaş Şehir</title></head>\
        <body><h1>Başlık: Ölçüm &amp; Kontrol</h1>\
        <p>Türkçe öğeler: ç ö ü Ç Ö Ü ğ ş ı İ.</p>\
        <table><tr><th>Ad</th><th>Değer</th></tr><tr><td>İzmir</td><td>99,5</td></tr></table>\
        <img src=\"https://example.invalid/yasak.png\" />\
        <img src=\"data:image/png;base64,{b64}\" />\
        </body></html>"
    );
    std::fs::write(&custom_html, html_content.as_bytes()).unwrap();

    let pdf_from_html = html_to_pdf_session(&custom_html, &registry).unwrap();
    let p1 = extract_page_text(&pdf_from_html.doc, 1).unwrap().full_text;
    assert!(p1.contains("Ölçüm"));
    assert!(p1.contains("İzmir"));
    let model = parse_page_editable_model(&pdf_from_html.doc, 1).unwrap();
    assert_eq!(model.images.len(), 1);
}

#[test]
fn test_pdf_images_bidirectional_including_multipage_tiff() {
    let dir = TempDir::new("odak_img_rt");
    let registry = FontRegistry::new();
    let engine = PdfRenderEngine::default();
    let src = build_sample_turkish_pdf(&registry);

    for fmt in [
        ImageExportFormat::Png,
        ImageExportFormat::Jpeg,
        ImageExportFormat::WebP,
        ImageExportFormat::Bmp,
    ] {
        let sub = dir.0.join(format!("{fmt:?}"));
        let rep = pdf_to_images(
            &src.doc,
            &engine,
            &sub,
            "deneme",
            &ImageExportOptions {
                format: fmt,
                dpi: 96.0,
                jpeg_quality: 88,
                page_range: Some("1".into()),
            },
        )
        .unwrap();
        assert_eq!(rep.files.len(), 1);
        assert!(image::open(&rep.files[0]).is_ok());
    }

    let tiff_dir = dir.0.join("tiff_multi");
    let rep_tiff = pdf_to_images(
        &src.doc,
        &engine,
        &tiff_dir,
        "coklu",
        &ImageExportOptions {
            format: ImageExportFormat::TiffMultiPage,
            dpi: 100.0,
            jpeg_quality: 90,
            page_range: None,
        },
    )
    .unwrap();
    assert_eq!(rep_tiff.files.len(), 1);
    assert_eq!(rep_tiff.pages_exported, 2);

    // Çok sayfalı TIFF geri dönüştürüldüğünde 2 PDF sayfası üretmeli
    let pdf_from_tiff = images_to_pdf_session(
        &[PathBuf::from(&rep_tiff.files[0])],
        PdfPageFitMode::FitA4AutoOrient,
        100,
        24.0,
    )
    .unwrap();
    assert_eq!(pdf_from_tiff.page_count(), 2);

    // Çoklu heterojen dosyadan birleştirilmiş PDF testi
    let docx_path = dir.0.join("ek.docx");
    pdf_to_docx(&src.doc, &docx_path, &DocxExportOptions::default()).unwrap();
    let (batch_pdf, batch_rep) = convert_files_to_pdf_session(
        &[docx_path, PathBuf::from(&rep_tiff.files[0])],
        &ToPdfOptions::default(),
        &registry,
    )
    .unwrap();
    assert!(batch_pdf.page_count() >= 3);
    assert_eq!(batch_rep.items_exported, 2);
}

#[test]
fn test_offline_bilingual_ocr_tur_eng_searchable_and_editable_plus_deskew() {
    let env_status = get_ocr_environment_status();
    assert!(
        env_status.tesseract_available,
        "Tesseract 5 ikili dosyası bulunamadı: {env_status:?}"
    );
    assert!(env_status.has_tur, "tur.traineddata eksik: {env_status:?}");
    assert!(env_status.has_eng, "eng.traineddata eksik: {env_status:?}");

    let dir = TempDir::new("odak_ocr_test");
    let registry = FontRegistry::new();
    let engine = PdfRenderEngine::default();

    // Temiz büyük Türkçe + İngilizce metin içeren kaynak PDF -> 300 DPI PNG -> yalnızca görsel tarama PDF'i
    let src_spec = RichDocument {
        title: "OCR Test Belgesi".to_string(),
        margin_x_pt: 54.0,
        margin_y_pt: 72.0,
        blocks: vec![
            RichBlock::Heading {
                level: 1,
                runs: vec![RichRun {
                    text: "İSTANBUL TEKNİK RAPORU".to_string(),
                    bold: true,
                    font_size: 22.0,
                    ..RichRun::default()
                }],
            },
            RichBlock::Paragraph {
                runs: vec![RichRun {
                    text: "Işık yoğunluğu ve şehir ölçümü başarıyla tamamlandı.".to_string(),
                    font_size: 16.0,
                    ..RichRun::default()
                }],
                align: TextAlign::Left,
                space_after_pt: 12.0,
                is_list_item: false,
            },
            RichBlock::Paragraph {
                runs: vec![RichRun {
                    text: "English verification line for bilingual recognition.".to_string(),
                    font_size: 16.0,
                    ..RichRun::default()
                }],
                align: TextAlign::Left,
                space_after_pt: 12.0,
                is_list_item: false,
            },
        ],
        ..RichDocument::default()
    };
    let clean_pdf = render_rich_document_to_session(&src_spec, &registry).unwrap();
    let rendered = engine
        .render_page(
            &clean_pdf.doc_bytes_for_test_or_to_vec(),
            &TileRequest {
                page_number: 1,
                dpi: 300.0,
                clip_px: None,
            },
        )
        .unwrap();

    let scan_png_path = dir.0.join("scan_page.png");
    let rgba = RgbaImage::from_raw(rendered.width, rendered.height, rendered.rgba.clone()).unwrap();
    let mut png_bytes = Vec::new();
    image::codecs::png::PngEncoder::new(&mut png_bytes)
        .write_image(
            &rgba,
            rendered.width,
            rendered.height,
            image::ColorType::Rgba8.into(),
        )
        .unwrap();
    std::fs::write(&scan_png_path, &png_bytes).unwrap();

    // Eğiklik açısı kestirimi (+2.5° döndürülmüş görüntü üzerinde doğrula)
    let gray = DynamicImage::ImageRgba8(rgba).to_luma8();
    let skewed: GrayImage = rotate_gray_bilinear_white(&gray, 2.5);
    let est_deg = estimate_skew_angle_deg(&skewed);
    assert!(
        (est_deg - 2.5).abs() <= 0.85,
        "Kestirilen eğiklik açısı beklenen 2.5° değerinden sapma gösterdi: {est_deg}°"
    );

    // Görüntüden saf görsel PDF oluştur — başlangıçta sıfır metin katmanı olmalı
    let mut scanned_pdf =
        images_to_pdf_session(std::slice::from_ref(&scan_png_path), PdfPageFitMode::FitA4Portrait, 300, 0.0)
            .unwrap();
    assert!(
        extract_page_text(&scanned_pdf.doc, 1)
            .unwrap()
            .full_text
            .trim()
            .is_empty(),
        "Tarama PDF'i OCR öncesinde boş metin katmanına sahip olmalı"
    );

    // 1) Aranabilir Görsel Katmanı (3 Tr)
    let ocr_report = run_ocr_on_document(
        &mut scanned_pdf,
        &engine,
        &registry,
        &OcrOptions {
            language: OcrLanguage::TurEng,
            output_mode: OcrOutputMode::SearchableImage,
            dpi: 300,
            page_range: None,
            deskew: false,
            denoise: false,
            enhance_contrast: false,
            skip_pages_with_existing_text: false,
            replace_with_deskewed_image: false,
        },
    )
    .unwrap();
    assert_eq!(ocr_report.pages_processed, 1);
    assert!(
        ocr_report.total_words >= 8,
        "Beklenen OCR kelime sayısı >= 8 idi, gelen rapor: {ocr_report:?}"
    );
    assert!(ocr_report.average_confidence > 50.0);

    let extracted = extract_page_text(&scanned_pdf.doc, 1).unwrap().full_text;
    assert!(
        extracted.contains("English") && extracted.contains("recognition"),
        "İngilizce OCR çıktısı eksik: {extracted}"
    );
    assert!(
        extracted.contains("RAPORU") || extracted.contains("TEKNİK"),
        "Türkçe büyük harf OCR çıktısı eksik: {extracted}"
    );

    // Türkçe i/İ ve ı/I duyarlı arama kontrolü
    let hits = search_document(
        &scanned_pdf.doc,
        "istanbul",
        &SearchOptions {
            case_sensitive: false,
            whole_word: false,
            use_regex: false,
            turkish_locale: true,
        },
    )
    .unwrap();
    assert!(
        !hits.is_empty(),
        "Türkçe OCR katmanında 'istanbul' araması 'İSTANBUL' ile eşleşmeliydi (çıktı: {extracted})"
    );

    // Undo / Redo doğrulaması
    scanned_pdf.undo().unwrap();
    assert!(extract_page_text(&scanned_pdf.doc, 1)
        .unwrap()
        .full_text
        .trim()
        .is_empty());
    scanned_pdf.redo().unwrap();
    assert!(!extract_page_text(&scanned_pdf.doc, 1)
        .unwrap()
        .full_text
        .trim()
        .is_empty());

    // 2) Düzenlenebilir Metin Katmanı (0 Tr)
    let mut editable_pdf =
        images_to_pdf_session(&[scan_png_path], PdfPageFitMode::FitA4Portrait, 300, 0.0).unwrap();
    let edit_rep = run_ocr_on_document(
        &mut editable_pdf,
        &engine,
        &registry,
        &OcrOptions {
            language: OcrLanguage::TurEng,
            output_mode: OcrOutputMode::EditableText,
            dpi: 300,
            page_range: None,
            deskew: false,
            denoise: false,
            enhance_contrast: false,
            skip_pages_with_existing_text: false,
            replace_with_deskewed_image: false,
        },
    )
    .unwrap();
    assert_eq!(edit_rep.pages_processed, 1);
    let model = parse_page_editable_model(&editable_pdf.doc, 1).unwrap();
    assert!(
        !model.paragraphs.is_empty(),
        "EditableText kipi doğrudan düzenlenebilir paragraf üretmeli"
    );
}

trait PdfSessionTestBytes {
    fn doc_bytes_for_test_or_to_vec(&self) -> Vec<u8>;
}

impl PdfSessionTestBytes for PdfSession {
    fn doc_bytes_for_test_or_to_vec(&self) -> Vec<u8> {
        let mut clone = self.doc.clone();
        let mut out = Vec::new();
        clone.save_to(&mut out).unwrap();
        out
    }
}
