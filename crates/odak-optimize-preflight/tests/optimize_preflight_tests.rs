use std::fs;
use std::path::PathBuf;

use lopdf::content::{Content, Operation};
use lopdf::{Dictionary, Document, Object, Stream, StringFormat};
use odak_core::{create_ocg_layer, set_layer_visibility, PdfSession};
use odak_fonts::FontRegistry;
use odak_optimize_preflight::{
    apply_preflight_autofix, convert_to_pdf_a, convert_to_pdf_x, export_preflight_report_html,
    flatten_document, get_icc_environment_status, optimize_document, run_preflight_check,
    save_session_with_optimization_options, ColorRenderingIntent, FlattenOptions,
    ImageRecompressionMode, OptimizeOptions, PdfAConformance, PdfAConvertOptions, PdfXConformance,
    PdfXConvertOptions, PreflightOptions, PreflightProfile, RgbToCmykConverter,
};
use uuid::Uuid;

fn temp_file(ext: &str) -> PathBuf {
    std::env::temp_dir().join(format!("odak_opt_test_{}.{ext}", Uuid::new_v4()))
}

fn make_base_session_with_ops(
    ops: Vec<Operation>,
    resources: Dictionary,
) -> PdfSession {
    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let page_id = doc.new_object_id();

    let raw_content = Content { operations: ops }.encode().unwrap();
    let content_id = doc.add_object(Stream::new(Dictionary::new(), raw_content));

    let mut page_dict = Dictionary::new();
    page_dict.set("Type", Object::Name(b"Page".to_vec()));
    page_dict.set("Parent", Object::Reference(pages_id));
    page_dict.set(
        "MediaBox",
        Object::Array(vec![
            Object::Real(0.0),
            Object::Real(0.0),
            Object::Real(595.28),
            Object::Real(841.89),
        ]),
    );
    page_dict.set("Resources", Object::Dictionary(resources));
    page_dict.set("Contents", Object::Reference(content_id));
    doc.objects.insert(page_id, Object::Dictionary(page_dict));

    let mut pages_dict = Dictionary::new();
    pages_dict.set("Type", Object::Name(b"Pages".to_vec()));
    pages_dict.set("Count", Object::Integer(1));
    pages_dict.set("Kids", Object::Array(vec![Object::Reference(page_id)]));
    doc.objects.insert(pages_id, Object::Dictionary(pages_dict));

    let mut catalog = Dictionary::new();
    catalog.set("Type", Object::Name(b"Catalog".to_vec()));
    catalog.set("Pages", Object::Reference(pages_id));
    let catalog_id = doc.add_object(catalog);
    doc.trailer.set("Root", Object::Reference(catalog_id));

    let bytes = {
        let mut buf = Vec::new();
        doc.save_to(&mut buf).unwrap();
        buf
    };
    PdfSession::from_bytes(&bytes).unwrap()
}

fn make_rgb_image_stream(w: u32, h: u32, r: u8, g: u8, b: u8, smask_id: Option<lopdf::ObjectId>) -> Stream {
    let mut pixels = Vec::with_capacity((w * h * 3) as usize);
    for y in 0..h {
        for x in 0..w {
            pixels.push(r.wrapping_add(((x + y) % 17) as u8));
            pixels.push(g);
            pixels.push(b);
        }
    }
    let mut dict = Dictionary::new();
    dict.set("Type", Object::Name(b"XObject".to_vec()));
    dict.set("Subtype", Object::Name(b"Image".to_vec()));
    dict.set("Width", Object::Integer(w as i64));
    dict.set("Height", Object::Integer(h as i64));
    dict.set("BitsPerComponent", Object::Integer(8));
    dict.set("ColorSpace", Object::Name(b"DeviceRGB".to_vec()));
    if let Some(sid) = smask_id {
        dict.set("SMask", Object::Reference(sid));
    }
    Stream::new(dict, pixels)
}

fn make_gray_smask_stream(w: u32, h: u32, alpha: u8) -> Stream {
    let pixels = vec![alpha; (w * h) as usize];
    let mut dict = Dictionary::new();
    dict.set("Type", Object::Name(b"XObject".to_vec()));
    dict.set("Subtype", Object::Name(b"Image".to_vec()));
    dict.set("Width", Object::Integer(w as i64));
    dict.set("Height", Object::Integer(h as i64));
    dict.set("BitsPerComponent", Object::Integer(8));
    dict.set("ColorSpace", Object::Name(b"DeviceGray".to_vec()));
    Stream::new(dict, pixels)
}

fn make_type1_font_dict(base_name: &str) -> Dictionary {
    let mut d = Dictionary::new();
    d.set("Type", Object::Name(b"Font".to_vec()));
    d.set("Subtype", Object::Name(b"Type1".to_vec()));
    d.set("BaseFont", Object::Name(base_name.as_bytes().to_vec()));
    d.set("Encoding", Object::Name(b"WinAnsiEncoding".to_vec()));
    d
}

#[test]
fn test_icc_bundle_and_moxcms_rgb_to_cmyk_transform() {
    let status = get_icc_environment_status();
    assert!(status.srgb_available, "Paketlenmiş sRGB.icc bulunamadı");
    assert!(status.cmyk_available, "Paketlenmiş CMYK_Coated.icc bulunamadı");
    assert!(status.srgb_name.is_some());
    assert!(status.cmyk_name.is_some());

    let converter = RgbToCmykConverter::new(None, None, ColorRenderingIntent::Perceptual).unwrap();
    let red_cmyk = converter.rgb8_to_cmyk8([240, 20, 20]).unwrap();
    assert!(red_cmyk[1] > 120, "Kırmızı RGB dönüşümünde Magenta yüksek olmalı: {red_cmyk:?}");
    assert!(red_cmyk[2] > 120, "Kırmızı RGB dönüşümünde Yellow yüksek olmalı: {red_cmyk:?}");
    assert!(red_cmyk[0] < 80, "Kırmızı RGB dönüşümünde Cyan düşük olmalı: {red_cmyk:?}");

    let white_cmyk = converter.rgb8_to_cmyk8([255, 255, 255]).unwrap();
    let total_ink: u32 = white_cmyk.iter().map(|&v| v as u32).sum();
    assert!(total_ink <= 12, "Beyaz RGB için toplam mürekkep çok düşük olmalı: {white_cmyk:?}");

    let pure_black = converter.rgb_f32_to_cmyk_f32(0.0, 0.0, 0.0).unwrap();
    assert_eq!(pure_black, [0.0, 0.0, 0.0, 1.0]);
}

#[test]
fn test_optimize_downsamples_images_prunes_unused_fonts_dedups_and_objstm() {
    let mut session = make_base_session_with_ops(vec![], Dictionary::new());

    // Görseller + yinelenmiş akış + kullanılmayan font + Thumbnail ekle
    let page_id = *session.doc.get_pages().values().next().unwrap();
    let smask_id = session.doc.add_object(make_gray_smask_stream(600, 600, 200));
    let img1_id = session
        .doc
        .add_object(make_rgb_image_stream(600, 600, 40, 120, 200, Some(smask_id)));
    // Aynı baytlarla birebir ikinci görsel (tekilleştirme testi)
    let img2_id = session
        .doc
        .add_object(make_rgb_image_stream(600, 600, 40, 120, 200, Some(smask_id)));
    let thumb_id = session.doc.add_object(make_rgb_image_stream(32, 32, 10, 10, 10, None));

    let f_used_id = session.doc.add_object(make_type1_font_dict("Helvetica"));
    let f_unused_id = session.doc.add_object(make_type1_font_dict("Courier"));

    let mut fonts = Dictionary::new();
    fonts.set("FUsed", Object::Reference(f_used_id));
    fonts.set("FUnused", Object::Reference(f_unused_id));

    let mut xobjects = Dictionary::new();
    xobjects.set("Im1", Object::Reference(img1_id));
    xobjects.set("Im2", Object::Reference(img2_id));

    let mut res = Dictionary::new();
    res.set("Font", Object::Dictionary(fonts));
    res.set("XObject", Object::Dictionary(xobjects));

    // 72x72 pt = 1 inch => 600 px => 600 DPI (225 DPI eşiğinin çok üzerinde)
    let ops = vec![
        Operation::new("BT", vec![]),
        Operation::new("Tf", vec![Object::Name(b"FUsed".to_vec()), Object::Real(12.0)]),
        Operation::new(
            "Tj",
            vec![Object::String(b"Optimizasyon Testi".to_vec(), StringFormat::Literal)],
        ),
        Operation::new("ET", vec![]),
        Operation::new("q", vec![]),
        Operation::new(
            "cm",
            vec![
                Object::Real(72.0),
                Object::Real(0.0),
                Object::Real(0.0),
                Object::Real(72.0),
                Object::Real(60.0),
                Object::Real(600.0),
            ],
        ),
        Operation::new("Do", vec![Object::Name(b"Im1".to_vec())]),
        Operation::new("Q", vec![]),
        Operation::new("q", vec![]),
        Operation::new(
            "cm",
            vec![
                Object::Real(72.0),
                Object::Real(0.0),
                Object::Real(0.0),
                Object::Real(72.0),
                Object::Real(160.0),
                Object::Real(600.0),
            ],
        ),
        Operation::new("Do", vec![Object::Name(b"Im2".to_vec())]),
        Operation::new("Q", vec![]),
    ];
    let raw = Content { operations: ops }.encode().unwrap();
    let content_id = session.doc.add_object(Stream::new(Dictionary::new(), raw));

    if let Ok(Object::Dictionary(page)) = session.doc.get_object_mut(page_id) {
        page.set("Resources", Object::Dictionary(res));
        page.set("Contents", Object::Reference(content_id));
        page.set("Thumb", Object::Reference(thumb_id));
    }

    let opts = OptimizeOptions {
        downsample_images: true,
        color_target_dpi: 150,
        grayscale_target_dpi: 150,
        monochrome_target_dpi: 300,
        downsample_above_dpi: 225,
        image_compression: ImageRecompressionMode::Jpeg,
        jpeg_quality: 75,
        remove_unused_fonts: true,
        deduplicate_streams: true,
        compress_streams: true,
        remove_unused_objects: true,
        remove_thumbnails: true,
        remove_metadata: false,
        use_object_streams: true,
    };

    let rep = optimize_document(&mut session, &opts).unwrap();
    assert!(rep.images_downsampled >= 1);
    assert_eq!(rep.unused_fonts_removed, 1);
    assert!(rep.duplicate_streams_merged >= 1);
    assert_eq!(rep.thumbnails_removed, 1);
    assert!(rep.optimized_size_bytes < rep.original_size_bytes);

    // Görsel ve SMask boyutlarının ~150x150 piksele küçültüldüğünü doğrula
    let Object::Stream(im1) = session.doc.get_object(img1_id).unwrap() else {
        panic!("Im1 bulunamadı");
    };
    let nw = im1.dict.get(b"Width").and_then(|o| o.as_i64()).unwrap();
    assert_eq!(nw, 150);
    let Object::Stream(smask) = session.doc.get_object(smask_id).unwrap() else {
        panic!("SMask bulunamadı");
    };
    assert_eq!(smask.dict.get(b"Width").and_then(|o| o.as_i64()).unwrap(), 150);

    // ObjStm ile diske kaydet ve geri yükle
    let out_path = temp_file("pdf");
    save_session_with_optimization_options(&mut session, Some(&out_path), true).unwrap();
    let loaded = PdfSession::open(&out_path).unwrap();
    let has_objstm = loaded.doc.objects.values().any(|o| match o {
        Object::Stream(s) => s.dict.get(b"Type").and_then(|x| x.as_name()).ok() == Some(b"ObjStm"),
        _ => false,
    });
    assert!(has_objstm, "ObjStm etkin kayıtta /ObjStm akışı üretilmelidir");
    let _ = fs::remove_file(&out_path);
}

#[test]
fn test_flatten_annotations_stamps_forms_and_ocg_layers_with_undo() {
    let mut session = make_base_session_with_ops(vec![], Dictionary::new());
    let font_reg = FontRegistry::new();

    let vis_ocg = create_ocg_layer(&mut session, "Katman Görünür", true).unwrap();
    let hide_ocg = create_ocg_layer(&mut session, "Katman Gizli", false).unwrap();
    set_layer_visibility(&mut session, vis_ocg, true).unwrap();
    set_layer_visibility(&mut session, hide_ocg, false).unwrap();

    let page_id = *session.doc.get_pages().values().next().unwrap();
    let f_id = session.doc.add_object(make_type1_font_dict("Helvetica"));
    let mut font_map = Dictionary::new();
    font_map.set("F1", Object::Reference(f_id));

    let mut props = Dictionary::new();
    props.set("OCVis", Object::Reference(vis_ocg));
    props.set("OCHide", Object::Reference(hide_ocg));

    let mut res = Dictionary::new();
    res.set("Font", Object::Dictionary(font_map));
    res.set("Properties", Object::Dictionary(props));

    let ops = vec![
        Operation::new(
            "BDC",
            vec![Object::Name(b"OC".to_vec()), Object::Name(b"OCVis".to_vec())],
        ),
        Operation::new("BT", vec![]),
        Operation::new("Tf", vec![Object::Name(b"F1".to_vec()), Object::Real(12.0)]),
        Operation::new(
            "Tj",
            vec![Object::String(b"GORUNUR_KATMAN".to_vec(), StringFormat::Literal)],
        ),
        Operation::new("ET", vec![]),
        Operation::new("EMC", vec![]),
        Operation::new(
            "BDC",
            vec![Object::Name(b"OC".to_vec()), Object::Name(b"OCHide".to_vec())],
        ),
        Operation::new("BT", vec![]),
        Operation::new("Tf", vec![Object::Name(b"F1".to_vec()), Object::Real(12.0)]),
        Operation::new(
            "Tj",
            vec![Object::String(b"GIZLI_KATMAN".to_vec(), StringFormat::Literal)],
        ),
        Operation::new("ET", vec![]),
        Operation::new("EMC", vec![]),
    ];
    let raw = Content { operations: ops }.encode().unwrap();
    let content_id = session.doc.add_object(Stream::new(Dictionary::new(), raw));

    // Damga, Vurgu, Bağlantı, Metin Form Alanı (Türkçe), Onay Kutusu
    let mut stamp = Dictionary::new();
    stamp.set("Type", Object::Name(b"Annot".to_vec()));
    stamp.set("Subtype", Object::Name(b"Stamp".to_vec()));
    stamp.set("Rect", Object::Array(vec![Object::Real(50.0), Object::Real(700.0), Object::Real(200.0), Object::Real(740.0)]));
    stamp.set("Contents", Object::String("Onaylandı".as_bytes().to_vec(), StringFormat::Literal));
    let stamp_id = session.doc.add_object(stamp);

    let mut highlight = Dictionary::new();
    highlight.set("Type", Object::Name(b"Annot".to_vec()));
    highlight.set("Subtype", Object::Name(b"FreeText".to_vec()));
    highlight.set("Rect", Object::Array(vec![Object::Real(50.0), Object::Real(640.0), Object::Real(240.0), Object::Real(675.0)]));
    highlight.set("Contents", Object::String("Türkçe Açıklama".as_bytes().to_vec(), StringFormat::Literal));
    let hl_id = session.doc.add_object(highlight);

    let mut link = Dictionary::new();
    link.set("Type", Object::Name(b"Annot".to_vec()));
    link.set("Subtype", Object::Name(b"Link".to_vec()));
    link.set("Rect", Object::Array(vec![Object::Real(50.0), Object::Real(600.0), Object::Real(180.0), Object::Real(620.0)]));
    let link_id = session.doc.add_object(link);

    let mut txt_field = Dictionary::new();
    txt_field.set("Type", Object::Name(b"Annot".to_vec()));
    txt_field.set("Subtype", Object::Name(b"Widget".to_vec()));
    txt_field.set("FT", Object::Name(b"Tx".to_vec()));
    txt_field.set("T", Object::String(b"ad_soyad".to_vec(), StringFormat::Literal));
    txt_field.set("V", Object::String("Çağrı Özkan İstanbul".as_bytes().to_vec(), StringFormat::Literal));
    txt_field.set("Rect", Object::Array(vec![Object::Real(50.0), Object::Real(530.0), Object::Real(260.0), Object::Real(558.0)]));
    let txt_id = session.doc.add_object(txt_field);

    let mut btn_field = Dictionary::new();
    btn_field.set("Type", Object::Name(b"Annot".to_vec()));
    btn_field.set("Subtype", Object::Name(b"Widget".to_vec()));
    btn_field.set("FT", Object::Name(b"Btn".to_vec()));
    btn_field.set("AS", Object::Name(b"Yes".to_vec()));
    btn_field.set("Rect", Object::Array(vec![Object::Real(50.0), Object::Real(490.0), Object::Real(66.0), Object::Real(506.0)]));
    let btn_id = session.doc.add_object(btn_field);

    if let Ok(Object::Dictionary(page)) = session.doc.get_object_mut(page_id) {
        page.set("Resources", Object::Dictionary(res));
        page.set("Contents", Object::Reference(content_id));
        page.set(
            "Annots",
            Object::Array(vec![
                Object::Reference(stamp_id),
                Object::Reference(hl_id),
                Object::Reference(link_id),
                Object::Reference(txt_id),
                Object::Reference(btn_id),
            ]),
        );
    }

    let mut acro = Dictionary::new();
    acro.set(
        "Fields",
        Object::Array(vec![Object::Reference(txt_id), Object::Reference(btn_id)]),
    );
    let acro_id = session.doc.add_object(acro);
    let root_id = session.doc.trailer.get(b"Root").unwrap().as_reference().unwrap();
    if let Ok(Object::Dictionary(cat)) = session.doc.get_object_mut(root_id) {
        cat.set("AcroForm", Object::Reference(acro_id));
    }

    let opts = FlattenOptions {
        flatten_annotations: true,
        flatten_stamps: true,
        flatten_form_fields: true,
        flatten_ocg_layers: true,
        preserve_links: true,
        page_range: None,
    };

    let rep = flatten_document(&mut session, &font_reg, &opts).unwrap();
    assert_eq!(rep.stamps_flattened, 1);
    assert_eq!(rep.form_fields_flattened, 2);
    assert_eq!(rep.annotations_flattened, 1);
    assert_eq!(rep.links_preserved, 1);
    assert!(rep.acroform_removed);
    assert!(rep.ocproperties_removed);

    let page_dict = session.doc.get_dictionary(page_id).unwrap();
    let annots = page_dict.get(b"Annots").unwrap().as_array().unwrap();
    assert_eq!(annots.len(), 1, "Yalnızca Link açıklaması korunmalı");

    let cat = session.doc.get_dictionary(root_id).unwrap();
    assert!(!cat.has(b"AcroForm"));
    assert!(!cat.has(b"OCProperties"));

    let page_text = String::from_utf8_lossy(&session.doc.get_page_content(page_id)).into_owned();
    assert!(page_text.contains("GORUNUR_KATMAN"));
    assert!(!page_text.contains("GIZLI_KATMAN"));
    assert!(page_text.contains("FlatAp_1"));

    // Undo kontrolü
    session.undo().unwrap();
    let cat_after_undo = session.doc.get_dictionary(root_id).unwrap();
    assert!(cat_after_undo.has(b"AcroForm"));
    assert!(cat_after_undo.has(b"OCProperties"));
    let annots_undo = session
        .doc
        .get_dictionary(page_id)
        .unwrap()
        .get(b"Annots")
        .unwrap()
        .as_array()
        .unwrap();
    assert_eq!(annots_undo.len(), 5);
}

#[test]
fn test_convert_to_pdf_a_1b_and_2b_passes_preflight() {
    let mut session = make_base_session_with_ops(vec![], Dictionary::new());
    let font_reg = FontRegistry::new();
    let page_id = *session.doc.get_pages().values().next().unwrap();

    // Standart 14 gömülmemiş font + saydam ExtGState + SMask görseli + OCG ekle
    let ocg = create_ocg_layer(&mut session, "Çizim", true).unwrap();
    let _ = ocg;
    let f_id = session.doc.add_object(make_type1_font_dict("Helvetica"));
    let smask_id = session.doc.add_object(make_gray_smask_stream(8, 8, 128));
    let img_id = session
        .doc
        .add_object(make_rgb_image_stream(8, 8, 100, 150, 200, Some(smask_id)));

    let mut gs = Dictionary::new();
    gs.set("Type", Object::Name(b"ExtGState".to_vec()));
    gs.set("ca", Object::Real(0.45));
    gs.set("CA", Object::Real(0.55));
    let mut gs_map = Dictionary::new();
    gs_map.set("GS1", Object::Dictionary(gs));

    let mut fonts = Dictionary::new();
    fonts.set("F1", Object::Reference(f_id));
    let mut xobjs = Dictionary::new();
    xobjs.set("Im1", Object::Reference(img_id));
    let mut res = Dictionary::new();
    res.set("Font", Object::Dictionary(fonts));
    res.set("XObject", Object::Dictionary(xobjs));
    res.set("ExtGState", Object::Dictionary(gs_map));

    let ops = vec![
        Operation::new("gs", vec![Object::Name(b"GS1".to_vec())]),
        Operation::new("BT", vec![]),
        Operation::new("Tf", vec![Object::Name(b"F1".to_vec()), Object::Real(11.0)]),
        Operation::new("Tj", vec![Object::String("PDF/A Arsiv".as_bytes().to_vec(), StringFormat::Literal)]),
        Operation::new("ET", vec![]),
        Operation::new("q", vec![]),
        Operation::new(
            "cm",
            vec![
                Object::Real(100.0),
                Object::Real(0.0),
                Object::Real(0.0),
                Object::Real(100.0),
                Object::Real(50.0),
                Object::Real(500.0),
            ],
        ),
        Operation::new("Do", vec![Object::Name(b"Im1".to_vec())]),
        Operation::new("Q", vec![]),
    ];
    let cid = session
        .doc
        .add_object(Stream::new(Dictionary::new(), Content { operations: ops }.encode().unwrap()));
    if let Ok(Object::Dictionary(page)) = session.doc.get_object_mut(page_id) {
        page.set("Resources", Object::Dictionary(res));
        page.set("Contents", Object::Reference(cid));
    }

    let before = run_preflight_check(
        &session.doc,
        &PreflightOptions {
            profile: PreflightProfile::PdfA1b,
            min_image_dpi: 150,
            require_bleed_box: false,
        },
    )
    .unwrap();
    assert!(!before.passed);
    assert!(before.issues.iter().any(|i| i.rule_id == "FONT_NOT_EMBEDDED"));
    assert!(before.issues.iter().any(|i| i.rule_id == "TRANSPARENCY_USED"));
    assert!(before.issues.iter().any(|i| i.rule_id == "OUTPUT_INTENT_MISSING"));

    let bytes_clone = session.to_bytes().unwrap();
    let mut session_2b = PdfSession::from_bytes(&bytes_clone).unwrap();

    let out_1b = temp_file("pdf");
    let rep_1b = convert_to_pdf_a(
        &mut session,
        &font_reg,
        &PdfAConvertOptions::default(),
        Some(&out_1b),
    )
    .unwrap();

    assert!(rep_1b.preflight_after.passed, "PDF/A-1b ön kontrolden geçemedi: {:?}", rep_1b.preflight_after.issues);
    assert_eq!(rep_1b.fonts_embedded, 1);
    assert!(rep_1b.transparency_items_flattened >= 1);

    let reloaded_1b = PdfSession::open(&out_1b).unwrap();
    assert_eq!(reloaded_1b.doc.version, "1.4");
    assert!(reloaded_1b.doc.trailer.get(b"ID").is_ok());
    let has_objstm_1b = reloaded_1b.doc.objects.values().any(|o| match o {
        Object::Stream(s) => s.dict.get(b"Type").and_then(|x| x.as_name()).ok() == Some(b"ObjStm"),
        _ => false,
    });
    assert!(!has_objstm_1b, "PDF/A-1b /ObjStm içermemelidir");
    let _ = fs::remove_file(&out_1b);

    // PDF/A-2b testi
    let rep_2b = convert_to_pdf_a(
        &mut session_2b,
        &font_reg,
        &PdfAConvertOptions {
            conformance: PdfAConformance::PdfA2b,
            flatten_annotations: false,
            flatten_form_fields: true,
            flatten_ocg_layers: false,
            embed_standard_fonts: true,
            custom_srgb_icc_path: None,
        },
        None,
    )
    .unwrap();
    assert!(rep_2b.preflight_after.passed, "PDF/A-2b geçemedi: {:?}", rep_2b.preflight_after.issues);
    assert_eq!(session_2b.doc.version, "1.7");
}

#[test]
fn test_convert_to_pdf_x_1a_cmyk_converts_images_and_vectors_passes_preflight() {
    let mut session = make_base_session_with_ops(vec![], Dictionary::new());
    let font_reg = FontRegistry::new();
    let page_id = *session.doc.get_pages().values().next().unwrap();

    let f_id = session.doc.add_object(make_type1_font_dict("Times-Roman"));
    let img_id = session
        .doc
        .add_object(make_rgb_image_stream(16, 16, 220, 60, 30, None));

    let mut fonts = Dictionary::new();
    fonts.set("F1", Object::Reference(f_id));
    let mut xobjs = Dictionary::new();
    xobjs.set("Im1", Object::Reference(img_id));
    let mut res = Dictionary::new();
    res.set("Font", Object::Dictionary(fonts));
    res.set("XObject", Object::Dictionary(xobjs));

    let ops = vec![
        Operation::new(
            "rg",
            vec![Object::Real(0.9), Object::Real(0.15), Object::Real(0.1)],
        ),
        Operation::new(
            "RG",
            vec![Object::Real(0.1), Object::Real(0.2), Object::Real(0.85)],
        ),
        Operation::new(
            "re",
            vec![
                Object::Real(40.0),
                Object::Real(700.0),
                Object::Real(120.0),
                Object::Real(40.0),
            ],
        ),
        Operation::new("B", vec![]),
        Operation::new("BT", vec![]),
        Operation::new("Tf", vec![Object::Name(b"F1".to_vec()), Object::Real(12.0)]),
        Operation::new("Tj", vec![Object::String(b"Baski CMYK".to_vec(), StringFormat::Literal)]),
        Operation::new("ET", vec![]),
        Operation::new("q", vec![]),
        Operation::new(
            "cm",
            vec![
                Object::Real(60.0),
                Object::Real(0.0),
                Object::Real(0.0),
                Object::Real(60.0),
                Object::Real(50.0),
                Object::Real(500.0),
            ],
        ),
        Operation::new("Do", vec![Object::Name(b"Im1".to_vec())]),
        Operation::new("Q", vec![]),
    ];
    let cid = session
        .doc
        .add_object(Stream::new(Dictionary::new(), Content { operations: ops }.encode().unwrap()));
    if let Ok(Object::Dictionary(page)) = session.doc.get_object_mut(page_id) {
        page.set("Resources", Object::Dictionary(res));
        page.set("Contents", Object::Reference(cid));
    }

    let out_x1a = temp_file("pdf");
    let rep = convert_to_pdf_x(
        &mut session,
        &font_reg,
        &PdfXConvertOptions {
            conformance: PdfXConformance::PdfX1a,
            rendering_intent: ColorRenderingIntent::RelativeColorimetric,
            convert_rgb_to_cmyk: true,
            flatten_transparency: true,
            flatten_annotations_and_forms: true,
            bleed_mm: 3.0,
            output_condition_id: "FOGRA39".into(),
            custom_cmyk_icc_path: None,
        },
        Some(&out_x1a),
    )
    .unwrap();

    assert!(rep.images_converted_to_cmyk >= 1);
    assert!(rep.vector_streams_converted_to_cmyk >= 1);
    assert_eq!(rep.trim_bleed_pages_updated, 1);
    assert!(
        rep.preflight_after.passed,
        "PDF/X-1a ön kontrolden geçemedi: {:?}",
        rep.preflight_after.issues
    );
    assert!(!rep.preflight_after.has_rgb_content);
    assert!(rep.preflight_after.has_cmyk_content);

    let Object::Stream(im1) = session.doc.get_object(img_id).unwrap() else {
        panic!("Görsel nesnesi bulunamadı");
    };
    assert_eq!(
        im1.dict.get(b"ColorSpace").and_then(|o| o.as_name()).unwrap(),
        b"DeviceCMYK"
    );

    let decoded_ops = Content::decode(&session.doc.get_page_content(page_id))
        .unwrap()
        .operations;
    assert!(decoded_ops.iter().any(|op| op.operator == "k"));
    assert!(decoded_ops.iter().any(|op| op.operator == "K"));
    assert!(!decoded_ops.iter().any(|op| op.operator == "rg" || op.operator == "RG"));

    let _ = fs::remove_file(&out_x1a);
}

#[test]
fn test_preflight_autofix_and_html_report() {
    let mut session = make_base_session_with_ops(vec![], Dictionary::new());
    let font_reg = FontRegistry::new();
    let page_id = *session.doc.get_pages().values().next().unwrap();

    let f_id = session.doc.add_object(make_type1_font_dict("Courier"));
    let mut fonts = Dictionary::new();
    fonts.set("F1", Object::Reference(f_id));
    let mut res = Dictionary::new();
    res.set("Font", Object::Dictionary(fonts));

    let ops = vec![
        Operation::new("BT", vec![]),
        Operation::new("Tf", vec![Object::Name(b"F1".to_vec()), Object::Real(11.0)]),
        Operation::new("Tj", vec![Object::String(b"Autofix".to_vec(), StringFormat::Literal)]),
        Operation::new("ET", vec![]),
    ];
    let cid = session
        .doc
        .add_object(Stream::new(Dictionary::new(), Content { operations: ops }.encode().unwrap()));
    if let Ok(Object::Dictionary(page)) = session.doc.get_object_mut(page_id) {
        page.set("Resources", Object::Dictionary(res));
        page.set("Contents", Object::Reference(cid));
    }

    let report = apply_preflight_autofix(&mut session, &font_reg, PreflightProfile::PdfA2u).unwrap();
    assert!(
        report.preflight_after.passed,
        "PDF/A-2u Otomatik Düzeltme başarısız: {:?}",
        report.preflight_after.issues
    );

    let html_path = temp_file("html");
    export_preflight_report_html(
        &report.preflight_after,
        "Şartname Örnek.pdf",
        &html_path,
    )
    .unwrap();
    let html = fs::read_to_string(&html_path).unwrap();
    assert!(html.contains(r#"<html lang="tr">"#));
    assert!(html.contains("OdakPDF Ön Kontrol"));
    assert!(html.contains("Şartname Örnek.pdf"));
    assert!(html.contains("UYUMLU"));
    let _ = fs::remove_file(&html_path);
}

#[test]
fn optimize_shared_indirect_font_dict_across_pages_preserves_sibling_fonts() {
    let mut session = PdfSession::create_blank_with_pages(2, 595.28, 841.89);
    let p1_id = session.page_object_id(1).unwrap();
    let p2_id = session.page_object_id(2).unwrap();

    let make_type1 = |doc: &mut Document, name: &[u8]| {
        let mut d = Dictionary::new();
        d.set("Type", Object::Name(b"Font".to_vec()));
        d.set("Subtype", Object::Name(b"Type1".to_vec()));
        d.set("BaseFont", Object::Name(name.to_vec()));
        doc.add_object(d)
    };

    let f1 = make_type1(&mut session.doc, b"Helvetica");
    let f2 = make_type1(&mut session.doc, b"Courier");
    let f_unused = make_type1(&mut session.doc, b"Times-Italic");

    let mut shared_fonts = Dictionary::new();
    shared_fonts.set("F1", Object::Reference(f1));
    shared_fonts.set("F2", Object::Reference(f2));
    shared_fonts.set("F_DEAD", Object::Reference(f_unused));
    let shared_fonts_id = session.doc.add_object(shared_fonts);

    let ops1 = vec![
        Operation::new("BT", vec![]),
        Operation::new("Tf", vec![Object::Name(b"F1".to_vec()), Object::Real(12.0)]),
        Operation::new("Tj", vec![Object::String(b"Page1".to_vec(), StringFormat::Literal)]),
        Operation::new("ET", vec![]),
    ];
    let c1 = session
        .doc
        .add_object(Stream::new(Dictionary::new(), Content { operations: ops1 }.encode().unwrap()));

    let ops2 = vec![
        Operation::new("BT", vec![]),
        Operation::new("Tf", vec![Object::Name(b"F2".to_vec()), Object::Real(12.0)]),
        Operation::new("Tj", vec![Object::String(b"Page2".to_vec(), StringFormat::Literal)]),
        Operation::new("ET", vec![]),
    ];
    let c2 = session
        .doc
        .add_object(Stream::new(Dictionary::new(), Content { operations: ops2 }.encode().unwrap()));

    let mut res1 = Dictionary::new();
    res1.set("Font", Object::Reference(shared_fonts_id));
    let mut res2 = Dictionary::new();
    res2.set("Font", Object::Reference(shared_fonts_id));

    if let Ok(Object::Dictionary(p1)) = session.doc.get_object_mut(p1_id) {
        p1.set("Resources", Object::Dictionary(res1));
        p1.set("Contents", Object::Reference(c1));
    }
    if let Ok(Object::Dictionary(p2)) = session.doc.get_object_mut(p2_id) {
        p2.set("Resources", Object::Dictionary(res2));
        p2.set("Contents", Object::Reference(c2));
    }

    let opts = OptimizeOptions {
        downsample_images: false,
        color_target_dpi: 150,
        grayscale_target_dpi: 150,
        monochrome_target_dpi: 300,
        downsample_above_dpi: 225,
        image_compression: ImageRecompressionMode::Jpeg,
        jpeg_quality: 85,
        remove_unused_fonts: true,
        deduplicate_streams: false,
        compress_streams: false,
        remove_unused_objects: false,
        remove_thumbnails: false,
        remove_metadata: false,
        use_object_streams: false,
    };

    let rep = optimize_document(&mut session, &opts).unwrap();
    assert_eq!(rep.unused_fonts_removed, 1);

    let pruned = session.doc.get_dictionary(shared_fonts_id).unwrap();
    assert!(pruned.has(b"F1"), "Sayfa 1'in kullandığı F1 korunmalı");
    assert!(pruned.has(b"F2"), "Sayfa 2'nin kullandığı F2 korunmalı");
    assert!(!pruned.has(b"F_DEAD"), "Hiç kullanılmayan F_DEAD silinmeli");
}

