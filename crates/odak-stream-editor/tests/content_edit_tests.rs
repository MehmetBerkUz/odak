use std::io::Cursor;

use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};
use lopdf::content::{Content, Operation};
use lopdf::{Dictionary, Object, Stream};
use odak_core::{create_ocg_layer, read_ocg_layers, PdfSession};
use odak_fonts::FontRegistry;
use odak_render::{extract_page_text, PdfRenderEngine, TileRequest};
use odak_stream_editor::{
    add_hyperlink, add_text_block, align_objects, apply_background, apply_headers_footers,
    apply_watermark, crop_image, delete_hyperlink, delete_multimedia, delete_object,
    edit_flow_chain, edit_paragraph, embed_multimedia, extract_multimedia_bytes, insert_image,
    insert_vector_shape, join_text_blocks, link_text_blocks, list_hyperlinks, list_multimedia,
    parse_page_editable_model, remove_backgrounds, remove_headers_footers, remove_watermarks,
    replace_image, transform_image, transform_path, AlignmentKind, BackgroundConfig,
    BackgroundContent, FlowFrame, HeaderFooterConfig, HyperlinkTarget, MultimediaKind,
    PageRangeSpec, TextAlignment, TextStyleSpec, VectorShapeKind, VectorShapeSpec,
    WatermarkConfig, WatermarkContent, WatermarkLayer,
};

fn make_test_png(w: u32, h: u32, rgba: [u8; 4]) -> Vec<u8> {
    let mut img = RgbaImage::new(w, h);
    for (x, y, px) in img.enumerate_pixels_mut() {
        // Sol yarı verilen renk, sağ yarı mavi vurgu (kırpma testleri için ayırt edici)
        if x < w / 2 {
            *px = Rgba(rgba);
        } else {
            *px = Rgba([20, 90, 220, if y < h / 2 { 180 } else { 255 }]);
        }
    }
    let mut out = Vec::new();
    DynamicImage::ImageRgba8(img)
        .write_to(&mut Cursor::new(&mut out), ImageFormat::Png)
        .unwrap();
    out
}

#[test]
fn surgical_paragraph_edit_preserves_ocg_no_white_box_and_undo() {
    let registry = FontRegistry::new();
    let mut session = PdfSession::create_blank(595.28, 841.89);
    let ocg_id = create_ocg_layer(&mut session, "Metin Katmanı", true).unwrap();
    let page_id = session.page_object_id(1).unwrap();

    // OCG /OC BDC ... EMC içinde bir paragraf oluştur
    add_text_block(
        &mut session,
        1,
        [60.0, 680.0, 460.0, 760.0],
        "Eski taslak metin",
        &TextStyleSpec::default(),
        &registry,
    )
    .unwrap();

    // Paragrafı OCG BDC bloğu içine sar
    session
        .apply_mutation("Paragrafı OCG ile sar", |tx| {
            let mut props = Dictionary::new();
            props.set("OC_TXT", Object::Reference(ocg_id));
            let res_id = tx
                .get_object(page_id)?
                .as_dict()?
                .get(b"Resources")?
                .as_reference()?;
            let res_dict = tx.get_object_mut(res_id)?.as_dict_mut()?;
            res_dict.set("Properties", Object::Dictionary(props));

            let raw = tx.doc().get_page_content(page_id);
            let inner = Content::decode(&raw).unwrap().operations;
            let mut wrapped = vec![Operation::new(
                "BDC",
                vec![
                    Object::Name(b"OC".to_vec()),
                    Object::Name(b"OC_TXT".to_vec()),
                ],
            )];
            wrapped.extend(inner);
            wrapped.push(Operation::new("EMC", vec![]));
            let bytes = (Content { operations: wrapped }).encode().unwrap();
            let sid = tx.add_object(Stream::new(Dictionary::new(), bytes));
            tx.get_object_mut(page_id)?
                .as_dict_mut()?
                .set("Contents", Object::Reference(sid));
            Ok(())
        })
        .unwrap();

    let model = parse_page_editable_model(&session.doc, 1).unwrap();
    assert_eq!(model.paragraphs.len(), 1);
    let block_id = model.paragraphs[0].block_id.clone();

    let updated_text = "İstanbul Şişli Öğrenci Belgesi — Işık Ölçümü 2026 (çÇğĞıİöÖşŞüÜ)";
    let style = TextStyleSpec {
        font_family: "Arial".into(),
        font_size: 13.0,
        bold: true,
        italic: false,
        color_rgb: [0.1, 0.15, 0.25],
        line_height: 1.35,
        align: TextAlignment::Left,
    };

    let after_model =
        edit_paragraph(&mut session, 1, &block_id, updated_text, &style, &registry).unwrap();
    assert_eq!(after_model.paragraphs.len(), 1);

    // Beyaz kapatma dikdörtgeni olmamalı (paths boş olmalı) ve OCG katmanı korunmalı
    assert!(after_model.paths.is_empty());
    assert_eq!(read_ocg_layers(&session.doc).len(), 1);
    let raw_after = session.doc.get_page_content(page_id);
    let ops_after = Content::decode(&raw_after).unwrap().operations;
    assert!(ops_after.iter().any(|o| o.operator == "BDC"));
    assert!(ops_after.iter().any(|o| o.operator == "EMC"));

    // Metin çıkarımı güncellenmiş Türkçe metni vermeli, eski metin tamamen kaybolmalı
    let extracted = extract_page_text(&session.doc, 1).unwrap();
    assert!(extracted.full_text.contains("İstanbul Şişli"));
    assert!(extracted.full_text.contains("çÇğĞıİöÖşŞüÜ"));
    assert!(!extracted.full_text.contains("Eski taslak"));

    // Çizimde mürekkep pikselleri görünmeli
    let bytes = session.to_bytes().unwrap();
    let img = PdfRenderEngine::default()
        .render_page(
            &bytes,
            &TileRequest {
                page_number: 1,
                dpi: 96.0,
                clip_px: None,
            },
        )
        .unwrap();
    let ink = img
        .rgba
        .as_chunks::<4>().0.iter()
        .filter(|px| px[0] < 240 || px[1] < 240 || px[2] < 240)
        .count();
    assert!(ink > 200);

    // Undo eski metni eksiksiz geri getirmeli
    session.undo().unwrap();
    let reverted = extract_page_text(&session.doc, 1).unwrap();
    assert!(reverted.full_text.contains("Eski taslak"));
}

#[test]
fn join_and_link_text_blocks_flow_across_pages() {
    let registry = FontRegistry::new();
    let mut session = PdfSession::create_blank_with_pages(2, 595.28, 841.89);

    // Sayfa 1'de iki ayrı metin bloğunu birleştirme
    let m1 = add_text_block(
        &mut session,
        1,
        [50.0, 740.0, 250.0, 780.0],
        "Birinci paragraf bölümü",
        &TextStyleSpec::default(),
        &registry,
    )
    .unwrap();
    let m2 = add_text_block(
        &mut session,
        1,
        [50.0, 690.0, 250.0, 730.0],
        "ve ikinci devam bölümü.",
        &TextStyleSpec::default(),
        &registry,
    )
    .unwrap();
    let ids = vec![
        m1.paragraphs[0].block_id.clone(),
        m2.paragraphs[1].block_id.clone(),
    ];
    let joined = join_text_blocks(&mut session, 1, &ids, &registry).unwrap();
    assert_eq!(joined.paragraphs.len(), 1);
    let joined_norm: String = joined.paragraphs[0]
        .text
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    assert!(joined_norm.contains("Birinci paragraf bölümü"));
    assert!(joined_norm.contains("ve ikinci devam bölümü."));

    // Sayfa 1 ve Sayfa 2 arasında bağlı metin akış zinciri (Frame 1 küçük kapasiteli -> Frame 2'ye taşmalı)
    let frames = vec![
        FlowFrame {
            page_number: 1,
            rect: [60.0, 560.0, 220.0, 600.0], // yalnızca ~2 satır kapasite
            frame_tag: "Sutun1".into(),
        },
        FlowFrame {
            page_number: 2,
            rect: [60.0, 600.0, 320.0, 760.0],
            frame_tag: "Sayfa2Sutun".into(),
        },
    ];
    let long_turkish = "İstanbul Boğazı üzerindeki mimari ışık ölçümleri ve güneş açısı değerlendirmeleri tüm ilçelerde başarıyla tamamlanmıştır.";
    let chain = link_text_blocks(
        &mut session,
        frames,
        long_turkish,
        &TextStyleSpec::default(),
        &registry,
    )
    .unwrap();

    let p1_text = extract_page_text(&session.doc, 1).unwrap().full_text;
    let p2_text = extract_page_text(&session.doc, 2).unwrap().full_text;
    assert!(p1_text.contains("İstanbul"));
    assert!(
        p2_text.contains("tamamlanmıştır") || p2_text.contains("ilçelerde"),
        "Taşan metin 2. sayfaya akmalı: p1={p1_text:?} p2={p2_text:?}"
    );

    // Zincir metnini düzenleme her iki sayfayı da güncellemeli
    edit_flow_chain(
        &mut session,
        &chain.id,
        "Yeni akış başlangıcı burada yer alır ve ikinci çerçeveye doğru kesintisiz biçimde devam ederek tüm sayfayı doldurur.",
        &TextStyleSpec::default(),
        &registry,
    )
    .unwrap();
    let p2_updated = extract_page_text(&session.doc, 2).unwrap().full_text;
    assert!(p2_updated.contains("doldurur") || p2_updated.contains("devam"));
}

#[test]
fn image_and_vector_manipulation_crop_replace_align_delete() {
    let mut session = PdfSession::create_blank(595.28, 841.89);

    let png_red = make_test_png(40, 20, [220, 30, 30, 255]);
    let m1 = insert_image(&mut session, 1, &png_red, [50.0, 600.0, 170.0, 660.0]).unwrap();
    assert_eq!(m1.images.len(), 1);

    let img_id = m1.images[0].node_id.clone();
    let m2 = transform_image(&mut session, 1, &img_id, [100.0, 580.0, 260.0, 680.0], 15.0).unwrap();
    assert!((m2.images[0].rotation_deg - 15.0).abs() < 1.0);

    // Kırpma: sağ yarıya [0.5, 0.0, 1.0, 1.0]
    let m3 = crop_image(&mut session, 1, &m2.images[0].node_id, [0.5, 0.0, 1.0, 1.0]).unwrap();
    assert_eq!(m3.images[0].pixel_width, 20);
    assert_eq!(m3.images[0].pixel_height, 20);

    // Değiştirme: 64x32 yeni görselle değiştir
    let png_green = make_test_png(64, 32, [20, 180, 70, 255]);
    let m4 = replace_image(&mut session, 1, &m3.images[0].node_id, &png_green).unwrap();
    assert_eq!(m4.images[0].pixel_width, 64);
    assert_eq!(m4.images[0].pixel_height, 32);

    // Vektör şekil ekle, dönüştür ve nesneleri hizala
    let m5 = insert_vector_shape(
        &mut session,
        1,
        &VectorShapeSpec {
            kind: VectorShapeKind::Rectangle,
            rect: [300.0, 500.0, 420.0, 560.0],
            fill_rgb: Some([0.9, 0.8, 0.2]),
            stroke_rgb: [0.1, 0.1, 0.1],
            line_width: 2.0,
            opacity: 0.85,
        },
    )
    .unwrap();
    assert_eq!(m5.paths.len(), 1);
    let m6 = transform_path(
        &mut session,
        1,
        &m5.paths[0].node_id,
        20.0,
        -10.0,
        1.2,
        1.0,
        0.0,
    )
    .unwrap();
    assert!((m6.paths[0].bbox[0] - 308.0).abs() < 2.0);

    let align_ids = vec![m6.images[0].node_id.clone(), m6.paths[0].node_id.clone()];
    let m7 = align_objects(&mut session, 1, &align_ids, AlignmentKind::Left).unwrap();
    let img_x0 = m7.images[0].bbox[0];
    let path_x0 = m7.paths[0].bbox[0];
    assert!(
        (img_x0 - path_x0).abs() < 1.5,
        "Sola hizalama eşleşmedi: img={img_x0}, path={path_x0}"
    );

    // Silme
    let m8 = delete_object(&mut session, 1, &m7.paths[0].node_id).unwrap();
    assert!(m8.paths.is_empty());
}

#[test]
fn headers_footers_watermarks_background_hyperlinks_and_multimedia_roundtrip() {
    let registry = FontRegistry::new();
    let mut session = PdfSession::create_blank_with_pages(3, 595.28, 841.89);

    // 1. Üstbilgi/Altbilgi + Toplu Güncelleme (çoğaltma olmamalı!)
    let hf = HeaderFooterConfig {
        top_left: "İstanbul Teknik Raporu".into(),
        bottom_center: "Sayfa {sayfa}/{toplam} ({sayfa_romen}) — {tarih}".into(),
        ..Default::default()
    };
    apply_headers_footers(&mut session, &hf, &registry).unwrap();
    let hf2 = HeaderFooterConfig {
        top_left: "Güncel İstanbul Raporu".into(),
        bottom_center: "Sayfa {sayfa}/{toplam}".into(),
        ..Default::default()
    };
    apply_headers_footers(&mut session, &hf2, &registry).unwrap();
    let p2_text = extract_page_text(&session.doc, 2).unwrap().full_text;
    assert!(p2_text.contains("Güncel İstanbul Raporu"));
    assert!(!p2_text.contains("Eski"));
    assert_eq!(p2_text.matches("Sayfa 2/3").count(), 1);
    remove_headers_footers(&mut session).unwrap();
    assert!(!extract_page_text(&session.doc, 2)
        .unwrap()
        .full_text
        .contains("Güncel İstanbul"));

    // 2. Türkçe Metin Filigranı & Arka Plan
    apply_watermark(
        &mut session,
        &WatermarkConfig {
            content: WatermarkContent::Text {
                text: "TASLAK — GİZLİ DEĞİL".into(),
                font_family: "Liberation Sans".into(),
                font_size: 36.0,
                color_rgb: [0.8, 0.1, 0.1],
            },
            opacity: 0.35,
            angle_deg: 45.0,
            layer: WatermarkLayer::InFrontOfContent,
            page_range: PageRangeSpec::All,
        },
        &registry,
    )
    .unwrap();
    apply_background(
        &mut session,
        &BackgroundConfig {
            content: BackgroundContent::SolidColor {
                color_rgb: [0.96, 0.97, 0.99],
            },
            page_range: PageRangeSpec::All,
        },
    )
    .unwrap();

    // Çizimde arka plan + kırmızı filigran görünmeli
    let bytes = session.to_bytes().unwrap();
    let rendered = PdfRenderEngine::default()
        .render_page(
            &bytes,
            &TileRequest {
                page_number: 1,
                dpi: 72.0,
                clip_px: None,
            },
        )
        .unwrap();
    assert!(rendered
        .rgba
        .as_chunks::<4>().0.iter()
        .any(|px| px[0] > 200 && px[1] < 200));

    remove_watermarks(&mut session).unwrap();
    remove_backgrounds(&mut session).unwrap();

    // 3. Köprüler (İç Sayfa, URL üstverisi, Yerel Dosya)
    let h1 = add_hyperlink(
        &mut session,
        1,
        [50.0, 700.0, 200.0, 720.0],
        HyperlinkTarget::InternalPage {
            page_number: 3,
            top_pt: Some(800.0),
        },
        Some([0.1, 0.4, 0.9]),
    )
    .unwrap();
    let h2 = add_hyperlink(
        &mut session,
        1,
        [50.0, 660.0, 250.0, 680.0],
        HyperlinkTarget::ExternalUrl {
            url: "https://ornek.example.tr".into(),
        },
        None,
    )
    .unwrap();
    let links = list_hyperlinks(&session.doc, 1);
    assert_eq!(links.len(), 2);
    delete_hyperlink(&mut session, 1, h1.annot_id).unwrap();
    delete_hyperlink(&mut session, 1, h2.annot_id).unwrap();
    assert!(list_hyperlinks(&session.doc, 1).is_empty());

    // 4. Multimedya / 3B Nesne gömme ve çıkarma
    let obj_bytes = b"v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n".to_vec();
    let mm = embed_multimedia(
        &mut session,
        1,
        [80.0, 400.0, 280.0, 520.0],
        MultimediaKind::Model3D,
        "ornek_kutu.obj",
        "model/obj",
        &obj_bytes,
        &registry,
    )
    .unwrap();
    let listed = list_multimedia(&session.doc, 1);
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].filename, "ornek_kutu.obj");
    let (fname, mime, raw_out) = extract_multimedia_bytes(&session.doc, mm.annot_id).unwrap();
    assert_eq!(fname, "ornek_kutu.obj");
    assert_eq!(mime, "model/obj");
    assert_eq!(raw_out, obj_bytes);
    delete_multimedia(&mut session, 1, mm.annot_id).unwrap();
    assert!(list_multimedia(&session.doc, 1).is_empty());
}

#[test]
fn inherited_pages_resources_preserved_when_adding_turkish_text() {
    let registry = FontRegistry::new();
    let mut session = PdfSession::create_blank_with_pages(2, 595.28, 841.89);
    let p1_id = session.page_object_id(1).unwrap();
    let p2_id = session.page_object_id(2).unwrap();

    // Base14 Helvetica nesnesi (sayfa 1'de kullanılacak) ve Times-Roman (sayfa 2'de kullanılacak)
    let mut helv = Dictionary::new();
    helv.set("Type", Object::Name(b"Font".to_vec()));
    helv.set("Subtype", Object::Name(b"Type1".to_vec()));
    helv.set("BaseFont", Object::Name(b"Helvetica".to_vec()));
    let helv_id = session.doc.add_object(helv);

    let mut times = Dictionary::new();
    times.set("Type", Object::Name(b"Font".to_vec()));
    times.set("Subtype", Object::Name(b"Type1".to_vec()));
    times.set("BaseFont", Object::Name(b"Times-Roman".to_vec()));
    let times_id = session.doc.add_object(times);

    let mut shared_font_map = Dictionary::new();
    shared_font_map.set("F_BASE1", Object::Reference(helv_id));
    shared_font_map.set("F_BASE2", Object::Reference(times_id));
    let shared_font_map_id = session.doc.add_object(shared_font_map);

    let mut parent_res = Dictionary::new();
    parent_res.set("Font", Object::Reference(shared_font_map_id));
    let parent_res_id = session.doc.add_object(parent_res);

    let parent_id = session
        .doc
        .get_dictionary(p1_id)
        .unwrap()
        .get(b"Parent")
        .unwrap()
        .as_reference()
        .unwrap();

    let ops1 = vec![
        Operation::new("BT", vec![]),
        Operation::new("Tf", vec![Object::Name(b"F_BASE1".to_vec()), Object::Real(12.0)]),
        Operation::new("Td", vec![Object::Real(72.0), Object::Real(780.0)]),
        Operation::new(
            "Tj",
            vec![Object::String(
                b"Inherited Header Alpha".to_vec(),
                lopdf::StringFormat::Literal,
            )],
        ),
        Operation::new("ET", vec![]),
    ];
    let c1_id = session
        .doc
        .add_object(Stream::new(Dictionary::new(), Content { operations: ops1 }.encode().unwrap()));

    let ops2 = vec![
        Operation::new("BT", vec![]),
        Operation::new("Tf", vec![Object::Name(b"F_BASE2".to_vec()), Object::Real(12.0)]),
        Operation::new("Td", vec![Object::Real(72.0), Object::Real(780.0)]),
        Operation::new(
            "Tj",
            vec![Object::String(
                b"Second Page Beta".to_vec(),
                lopdf::StringFormat::Literal,
            )],
        ),
        Operation::new("ET", vec![]),
    ];
    let c2_id = session
        .doc
        .add_object(Stream::new(Dictionary::new(), Content { operations: ops2 }.encode().unwrap()));

    // Sayfalardan doğrudan /Resources anahtarını kaldırıp /Pages üst düğümüne kalıtsal olarak taşı
    if let Ok(Object::Dictionary(pd1)) = session.doc.get_object_mut(p1_id) {
        pd1.remove(b"Resources");
        pd1.set("Contents", Object::Reference(c1_id));
    }
    if let Ok(Object::Dictionary(pd2)) = session.doc.get_object_mut(p2_id) {
        pd2.remove(b"Resources");
        pd2.set("Contents", Object::Reference(c2_id));
    }
    if let Ok(Object::Dictionary(parent_dict)) = session.doc.get_object_mut(parent_id) {
        parent_dict.set("Resources", Object::Reference(parent_res_id));
    }

    // Sayfa 1'e yeni Türkçe metin bloğu ekle
    add_text_block(
        &mut session,
        1,
        [72.0, 680.0, 480.0, 730.0],
        "Kalıtsal Kaynak Testi: Çağrı, Şule ve İstanbul",
        &TextStyleSpec::default(),
        &registry,
    )
    .unwrap();

    // Hem kalıtsal F_BASE1 metni hem de yeni Türkçe metin korunmalı
    let txt1 = extract_page_text(&session.doc, 1).unwrap().full_text;
    assert!(
        txt1.contains("Inherited Header Alpha"),
        "Kalıtsal /Pages /Resources yazı tipi kaybolmamalı, okunan: {txt1}"
    );
    assert!(txt1.contains("Çağrı") && txt1.contains("İstanbul"));

    // Paylaşılan dolaylı /Font sözlüğü (shared_font_map_id) sayfa 1'in yeni yazı tipiyle kirlenmemeli
    let shared_after = session.doc.get_dictionary(shared_font_map_id).unwrap();
    assert_eq!(
        shared_after.len(),
        2,
        "Paylaşılan dolaylı /Font sözlüğü izole kalmalı"
    );
    let txt2 = extract_page_text(&session.doc, 2).unwrap().full_text;
    assert!(txt2.contains("Second Page Beta"));
}

