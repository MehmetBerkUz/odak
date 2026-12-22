use std::io::Write;
use std::path::PathBuf;

use flate2::write::ZlibEncoder;
use flate2::Compression;
use image::{ImageBuffer, ImageEncoder, Rgba};
use lopdf::content::{Content, Operation};
use lopdf::{Dictionary, Object, ObjectId, Stream};
use odak_annot::{
    add_area_measurement, add_callout, add_distance_measurement, add_document_attachment,
    add_dynamic_stamp, add_image_stamp, add_ink_drawing, add_page_attachment,
    add_perimeter_measurement, add_shape_annotation, add_sticky_note, add_text_markup,
    calibrate_scale_from_segment, compare_documents, delete_annotation, delete_attachment,
    export_annotations_xfdf, export_comment_summary, export_compare_report_html,
    export_compare_report_pdf, extract_attachment_bytes, filter_and_sort_annotations,
    get_page_scale, import_annotations_xfdf, list_annotations, list_attachments,
    render_compare_page_pair, reply_to_annotation, set_page_scale, update_annotation,
    AnnotationFilter, AnnotationKind, AnnotationSortBy, AttachmentScope, CalloutRequest,
    CommentSummaryFormat, CompareOptions, DynamicStampPreset, DynamicStampRequest,
    ImageStampRequest, InkRequest, LineEndingStyle, MeasureUnit, PageCompareStatus,
    PageScaleCalibration, ReviewState, ShapeRequest, StickyNoteIcon, StickyNoteRequest,
    TextDiffKind, TextMarkupRequest, UpdateAnnotationRequest, XfdfImportMode,
};
use odak_core::{object_to_text, PdfSession};
use odak_fonts::{
    collect_used_glyphs, embed_subset_font_in_tx, encode_shaped_line_to_tj, shape_text_tr,
    FontRegistry,
};
use odak_render::{PdfRenderEngine, TileRequest};
use uuid::Uuid;

fn make_temp_dir(prefix: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("{prefix}_{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Sayfaya gerçek Türkçe alt-kümelenmiş Unicode metin blokları yazar (sağlam karşılaştırma ve quad testleri için).
fn write_turkish_lines_on_page(
    session: &mut PdfSession,
    font_registry: &FontRegistry,
    page_number: u32,
    items: &[(&str, f32, f32, f32, bool)],
) {
    let page_id = session.page_object_id(page_number).unwrap();
    let all_text: String = items.iter().map(|i| i.0).collect::<Vec<_>>().join(" ");
    let reg = font_registry
        .resolve_for_text("Liberation Sans", false, false, &all_text)
        .unwrap();
    let bold = font_registry
        .resolve_for_text("Liberation Sans", true, false, &all_text)
        .unwrap();

    let mut reg_lines = Vec::new();
    let mut bold_lines = Vec::new();
    let mut shaped_items = Vec::new();
    for &(txt, x, y, size, is_bold) in items {
        let f = if is_bold { &bold } else { &reg };
        let sl = shape_text_tr(&f.ttf_bytes, f.face_index, txt, size).unwrap();
        if is_bold {
            bold_lines.push(sl.clone());
        } else {
            reg_lines.push(sl.clone());
        }
        shaped_items.push((sl, x, y, size, is_bold));
    }

    let reg_glyphs = collect_used_glyphs(&reg_lines);
    let bold_glyphs = collect_used_glyphs(&bold_lines);

    session
        .apply_mutation("Test metni yaz", |tx| {
            let r_handle = embed_subset_font_in_tx(tx, &reg, &reg_glyphs, "F1".to_string()).unwrap();
            let b_handle = embed_subset_font_in_tx(tx, &bold, &bold_glyphs, "F2".to_string()).unwrap();

            let mut fdict = Dictionary::new();
            fdict.set("F1", Object::Reference(r_handle.font_obj_id));
            fdict.set("F2", Object::Reference(b_handle.font_obj_id));
            let mut res = Dictionary::new();
            res.set("Font", Object::Dictionary(fdict));
            let res_id = tx.add_object(res);

            let mut ops = Vec::new();
            for (sl, x, y, size, is_bold) in &shaped_items {
                ops.push(Operation::new("BT", vec![]));
                ops.push(Operation::new(
                    "Tf",
                    vec![
                        Object::Name(if *is_bold { b"F2".to_vec() } else { b"F1".to_vec() }),
                        Object::Real(*size as f64),
                    ],
                ));
                ops.push(Operation::new(
                    "Tm",
                    vec![
                        1.0.into(),
                        0.0.into(),
                        0.0.into(),
                        1.0.into(),
                        Object::Real(*x as f64),
                        Object::Real(*y as f64),
                    ],
                ));
                let handle = if *is_bold { &b_handle } else { &r_handle };
                ops.push(Operation::new("TJ", vec![encode_shaped_line_to_tj(sl, handle)]));
                ops.push(Operation::new("ET", vec![]));
            }

            let raw = Content { operations: ops }.encode().unwrap();
            let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
            enc.write_all(&raw).unwrap();
            let comp = enc.finish().unwrap();
            let mut sd = Dictionary::new();
            sd.set("Filter", Object::Name(b"FlateDecode".to_vec()));
            let st_id = tx.add_object(Stream::new(sd, comp));

            if let Ok(Object::Dictionary(pd)) = tx.get_object_mut(page_id) {
                pd.set("Resources", Object::Reference(res_id));
                pd.set("Contents", Object::Reference(st_id));
            }
            Ok(())
        })
        .unwrap();
}

#[test]
fn test_text_markups_and_replace_text_grouping() {
    let dir = make_temp_dir("odak_annot_markup");
    let font_reg = FontRegistry::new();
    let render_engine = PdfRenderEngine::default();
    let mut session = PdfSession::create_blank(595.28, 841.89);

    write_turkish_lines_on_page(
        &mut session,
        &font_reg,
        1,
        &[(
            "İstanbul Teknik Şartnamesi ışığında inceleme yapılmıştır.",
            60.0,
            740.0,
            12.0,
            false,
        )],
    );

    let hl = add_text_markup(
        &mut session,
        &TextMarkupRequest {
            page_number: 1,
            kind: AnnotationKind::Highlight,
            rect: [58.0, 734.0, 320.0, 756.0],
            quad_points: None,
            color_rgb: [0.99, 0.88, 0.25],
            opacity: 0.55,
            author: "Çağrı Özkan".into(),
            contents: "Önemli başlık vurgulandı".into(),
            subject: None,
        },
    )
    .unwrap();
    assert_eq!(hl.kind, AnnotationKind::Highlight);
    assert!(!hl.quad_points.is_empty());

    let ul = add_text_markup(
        &mut session,
        &TextMarkupRequest {
            page_number: 1,
            kind: AnnotationKind::Underline,
            rect: [60.0, 736.0, 180.0, 754.0],
            quad_points: None,
            color_rgb: [0.10, 0.45, 0.85],
            opacity: 1.0,
            author: "Ayşe Yılmaz".into(),
            contents: "Altı çizildi".into(),
            subject: None,
        },
    )
    .unwrap();
    assert_eq!(ul.kind, AnnotationKind::Underline);

    let rep = add_text_markup(
        &mut session,
        &TextMarkupRequest {
            page_number: 1,
            kind: AnnotationKind::ReplaceText,
            rect: [190.0, 736.0, 310.0, 754.0],
            quad_points: None,
            color_rgb: [0.85, 0.15, 0.18],
            opacity: 1.0,
            author: "Mehmet Berk".into(),
            contents: "Yeni metin önerisi: Şişli".into(),
            subject: None,
        },
    )
    .unwrap();
    assert_eq!(rep.kind, AnnotationKind::ReplaceText);

    // PDF sayfasında hem birincil StrikeOut hem eşlikçi Caret (/IRT + /RT /Group) bulunmalı
    let page_id = session.page_object_id(1).unwrap();
    let annots_arr = session
        .doc
        .get_dictionary(page_id)
        .unwrap()
        .get(b"Annots")
        .unwrap()
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(annots_arr.len(), 4);

    let companion_id: ObjectId = annots_arr
        .iter()
        .filter_map(|o| o.as_reference().ok())
        .find(|&id| {
            session
                .doc
                .get_dictionary(id)
                .ok()
                .and_then(|d| d.get(b"Subtype").ok())
                .and_then(|o| o.as_name().ok())
                == Some(b"Caret")
        })
        .expect("Eşlikçi Caret nesnesi eksik");
    let comp_dict = session.doc.get_dictionary(companion_id).unwrap();
    assert_eq!(
        comp_dict.get(b"IRT").unwrap().as_reference().unwrap(),
        rep.annot_id
    );
    assert_eq!(comp_dict.get(b"RT").unwrap().as_name().unwrap(), b"Group");

    // Görüntüleme motoru /AP akışlarını hatasız çizmeli
    let png = render_engine
        .render_page_png_cached(&session.id, session.revision, &session.doc, &TileRequest {
            page_number: 1,
            dpi: 72.0,
            clip_px: None,
        })
        .unwrap();
    assert!(png.len() > 200);

    // ReplaceText silinince eşlikçi Caret de basamaklı silinmeli; Undo ile ikisi de geri gelmeli
    let removed = delete_annotation(&mut session, 1, rep.annot_id).unwrap();
    assert_eq!(removed.len(), 2);
    assert_eq!(list_annotations(&session.doc, Some(1)).len(), 2);

    session.undo().unwrap();
    assert_eq!(list_annotations(&session.doc, Some(1)).len(), 3);

    let save_path = dir.join("isaretli.pdf");
    session.save_as(&save_path).unwrap();
    let reopened = PdfSession::open(&save_path).unwrap();
    assert_eq!(list_annotations(&reopened.doc, Some(1)).len(), 3);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_sticky_notes_reply_threads_and_callout_turkish_ap() {
    let font_reg = FontRegistry::new();
    let render_engine = PdfRenderEngine::default();
    let mut session = PdfSession::create_blank(595.28, 841.89);

    let note = add_sticky_note(
        &mut session,
        &StickyNoteRequest {
            page_number: 1,
            point: [140.0, 680.0],
            icon: StickyNoteIcon::Comment,
            color_rgb: [0.98, 0.82, 0.20],
            opacity: 0.95,
            author: "İpek Kaya".into(),
            contents: "Lütfen ışık şiddetini ölçünüz.".into(),
            subject: None,
        },
    )
    .unwrap();
    assert_eq!(note.kind, AnnotationKind::StickyNote);

    let reply = reply_to_annotation(
        &mut session,
        1,
        note.annot_id,
        "Ömer Şahin",
        "Ölçüm değeri 450 lüks olarak doğrulandı.",
    )
    .unwrap();
    assert_eq!(reply.in_reply_to_nm.as_deref(), Some(note.nm.as_str()));
    assert_eq!(reply.reply_type.as_deref(), Some("R"));

    let updated_note = update_annotation(
        &mut session,
        &font_reg,
        &UpdateAnnotationRequest {
            page_number: 1,
            annot_id: note.annot_id,
            state: Some(ReviewState::Accepted),
            contents: Some("Ölçümler kontrol edildi — onaylandı.".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(updated_note.state, ReviewState::Accepted);

    let callout = add_callout(
        &mut session,
        &font_reg,
        &CalloutRequest {
            page_number: 1,
            callout_points: vec![[110.0, 540.0], [180.0, 590.0], [210.0, 590.0]],
            box_rect: [210.0, 550.0, 410.0, 625.0],
            font_family: "Liberation Sans".into(),
            font_size: 11.0,
            color_rgb: [0.75, 0.14, 0.18],
            interior_rgb: [1.0, 0.98, 0.90],
            border_width: 1.5,
            opacity: 1.0,
            line_ending: LineEndingStyle::ClosedArrow,
            author: "Şule Aydın".into(),
            contents: "Çağrı Kutusu: İstanbul Şişli bağlantı detayı gözden geçirilecek.".into(),
            subject: None,
        },
    )
    .unwrap();
    assert_eq!(callout.kind, AnnotationKind::Callout);
    assert_eq!(callout.callout_points.len(), 3);

    // /AP /N içinde alt-kümelenmiş Type0 yazıtipi ve ToUnicode bulunduğunu doğrula
    let callout_dict = session.doc.get_dictionary(callout.annot_id).unwrap();
    let ap_id = callout_dict
        .get(b"AP")
        .unwrap()
        .as_dict()
        .unwrap()
        .get(b"N")
        .unwrap()
        .as_reference()
        .unwrap();
    let ap_stream = match session.doc.get_object(ap_id).unwrap() {
        Object::Stream(s) => s,
        other => panic!("Form XObject bekleniyordu: {other:?}"),
    };
    let fonts = ap_stream
        .dict
        .get(b"Resources")
        .unwrap()
        .as_dict()
        .unwrap()
        .get(b"Font")
        .unwrap()
        .as_dict()
        .unwrap();
    let f1_id = fonts.get(b"F1").unwrap().as_reference().unwrap();
    let f1_dict = session.doc.get_dictionary(f1_id).unwrap();
    assert!(f1_dict.has(b"ToUnicode"));

    let png = render_engine
        .render_page_png_cached(&session.id, session.revision, &session.doc, &TileRequest {
            page_number: 1,
            dpi: 96.0,
            clip_px: None,
        })
        .unwrap();
    assert!(png.len() > 300);

    // Kök not silindiğinde yanıtı da otomatik silinmeli
    let deleted = delete_annotation(&mut session, 1, note.annot_id).unwrap();
    assert_eq!(deleted.len(), 2);
    assert_eq!(list_annotations(&session.doc, Some(1)).len(), 1);
}

#[test]
fn test_shapes_ink_and_calibrated_measurements() {
    let font_reg = FontRegistry::new();
    let render_engine = PdfRenderEngine::default();
    let mut session = PdfSession::create_blank(595.28, 841.89);

    // Segment (0,0)->(72,0) gerçek dünyada 100 cm olsun => 1 pt = 100/72 cm
    let cal = calibrate_scale_from_segment(
        [100.0, 100.0],
        [172.0, 100.0],
        10.0,
        MeasureUnit::M,
        2,
    )
    .unwrap();
    set_page_scale(&mut session, 1, &cal, true).unwrap();
    let loaded_scale = get_page_scale(&session.doc, 1).unwrap();
    assert_eq!(loaded_scale.unit, MeasureUnit::M);
    assert!((loaded_scale.units_per_pt - (10.0 / 72.0)).abs() < 1e-6);

    // 72 pt uzunluğunda mesafe = 10,00 m
    let dist = add_distance_measurement(
        &mut session,
        &font_reg,
        1,
        [100.0, 700.0],
        [172.0, 700.0],
        [0.80, 0.12, 0.18],
        1.5,
        1.0,
        "Mimar Can",
        None,
    )
    .unwrap();
    assert_eq!(dist.kind, AnnotationKind::MeasureDistance);
    assert!((dist.measure_value.unwrap() - 10.0).abs() < 1e-4);
    assert_eq!(dist.measure_display.as_deref(), Some("10,00 m"));

    // 72x72 kare alan = 10m * 10m = 100,00 m²
    let area = add_area_measurement(
        &mut session,
        &font_reg,
        1,
        &[
            [100.0, 500.0],
            [172.0, 500.0],
            [172.0, 572.0],
            [100.0, 572.0],
        ],
        [0.05, 0.45, 0.65],
        Some([0.20, 0.65, 0.85]),
        1.5,
        0.9,
        "Mimar Can",
        None,
    )
    .unwrap();
    assert_eq!(area.kind, AnnotationKind::MeasureArea);
    assert!((area.measure_value.unwrap() - 100.0).abs() < 1e-3);
    assert_eq!(area.measure_display.as_deref(), Some("100,00 m²"));

    let perim = add_perimeter_measurement(
        &mut session,
        &font_reg,
        1,
        &[[220.0, 500.0], [292.0, 500.0], [292.0, 572.0]],
        [0.45, 0.25, 0.72],
        1.5,
        1.0,
        "Mimar Can",
        None,
    )
    .unwrap();
    assert_eq!(perim.kind, AnnotationKind::MeasurePerimeter);
    assert!((perim.measure_value.unwrap() - 20.0).abs() < 1e-4);
    assert_eq!(perim.measure_display.as_deref(), Some("20,00 m"));

    // Ink ve şekiller
    let ink = add_ink_drawing(
        &mut session,
        &InkRequest {
            page_number: 1,
            paths: vec![vec![[80.0, 420.0], [110.0, 445.0], [155.0, 415.0]]],
            color_rgb: [0.1, 0.15, 0.25],
            border_width: 2.0,
            opacity: 0.9,
            author: "Mimar Can".into(),
            contents: "Serbest el notu".into(),
            subject: None,
        },
    )
    .unwrap();
    assert_eq!(ink.kind, AnnotationKind::Ink);

    let circle = add_shape_annotation(
        &mut session,
        &ShapeRequest {
            page_number: 1,
            kind: AnnotationKind::Circle,
            rect: Some([300.0, 400.0, 420.0, 480.0]),
            line_points: None,
            vertices: vec![],
            line_endings: None,
            color_rgb: [0.12, 0.55, 0.30],
            interior_rgb: Some([0.85, 0.96, 0.88]),
            border_width: 2.0,
            opacity: 0.85,
            author: "Mimar Can".into(),
            contents: "Daire vurgusu".into(),
            subject: None,
        },
    )
    .unwrap();
    assert_eq!(circle.kind, AnnotationKind::Circle);

    let line = add_shape_annotation(
        &mut session,
        &ShapeRequest {
            page_number: 1,
            kind: AnnotationKind::Line,
            rect: None,
            line_points: Some([80.0, 350.0, 260.0, 380.0]),
            vertices: vec![],
            line_endings: Some([LineEndingStyle::Circle, LineEndingStyle::ClosedArrow]),
            color_rgb: [0.85, 0.30, 0.10],
            interior_rgb: None,
            border_width: 2.0,
            opacity: 1.0,
            author: "Mimar Can".into(),
            contents: "Ok çizgisi".into(),
            subject: None,
        },
    )
    .unwrap();
    assert_eq!(line.kind, AnnotationKind::Line);

    let _ = PageScaleCalibration::default();
    let png = render_engine
        .render_page_png_cached(&session.id, session.revision, &session.doc, &TileRequest {
            page_number: 1,
            dpi: 72.0,
            clip_px: None,
        })
        .unwrap();
    assert!(png.len() > 400);
}

#[test]
fn test_turkish_dynamic_stamps_image_stamp_and_attachments() {
    let dir = make_temp_dir("odak_annot_stamp_att");
    let font_reg = FontRegistry::new();
    let render_engine = PdfRenderEngine::default();
    let mut session = PdfSession::create_blank(595.28, 841.89);

    let st = add_dynamic_stamp(
        &mut session,
        &font_reg,
        &DynamicStampRequest {
            page_number: 1,
            preset: DynamicStampPreset::Approved,
            title_override: None,
            reviewer_name: Some("Zeynep Şeker".into()),
            include_datetime: true,
            rect: [80.0, 660.0, 270.0, 720.0],
            color_rgb: None,
            opacity: 0.9,
            angle_deg: -12.0,
            author: "Zeynep Şeker".into(),
            contents: None,
        },
    )
    .unwrap();
    assert_eq!(st.kind, AnnotationKind::Stamp);
    assert_eq!(st.stamp_name.as_deref(), Some("ONAYLANDI"));

    // Şeffaf alfalı 8x8 PNG damgası oluştur
    let img: ImageBuffer<Rgba<u8>, Vec<u8>> = ImageBuffer::from_fn(12, 12, |x, y| {
        if (x + y) % 2 == 0 {
            Rgba([220, 40, 60, 200])
        } else {
            Rgba([20, 90, 210, 0])
        }
    });
    let mut png_bytes = Vec::new();
    image::codecs::png::PngEncoder::new(&mut png_bytes)
        .write_image(&img, 12, 12, image::ColorType::Rgba8.into())
        .unwrap();

    let img_st = add_image_stamp(
        &mut session,
        &ImageStampRequest {
            page_number: 1,
            image_bytes: png_bytes,
            filename: "mühür_örnek.png".into(),
            rect: [340.0, 650.0, 440.0, 730.0],
            opacity: 0.85,
            angle_deg: 15.0,
            author: "Zeynep Şeker".into(),
            contents: None,
        },
    )
    .unwrap();
    assert_eq!(img_st.kind, AnnotationKind::Stamp);

    // Belge düzeyinde ve sayfa düzeyinde Türkçe dosya eki göm
    let payload_doc = "İstanbul Şubesi ek verisi: çÇğĞıİöÖşŞüÜ — € 1.250,75".as_bytes();
    let doc_att = add_document_attachment(
        &mut session,
        "Bütçe_Şartnamesi_2026.txt",
        "Genel belge eki",
        payload_doc,
    )
    .unwrap();
    assert_eq!(doc_att.scope, AttachmentScope::DocumentLevel);
    assert_eq!(doc_att.filename, "Bütçe_Şartnamesi_2026.txt");

    let payload_page = b"Sayfa ici teknik not dosyasi";
    let page_att = add_page_attachment(
        &mut session,
        1,
        [160.0, 500.0],
        "Çizim_Notu.txt",
        "Sayfa 1 eki",
        payload_page,
        [0.15, 0.35, 0.75],
        "Zeynep Şeker",
    )
    .unwrap();
    assert_eq!(page_att.kind, AnnotationKind::FileAttachment);

    let all_atts = list_attachments(&session.doc);
    assert_eq!(all_atts.len(), 2);

    let (ex_name, ex_bytes) = extract_attachment_bytes(&session.doc, doc_att.filespec_id).unwrap();
    assert_eq!(ex_name, "Bütçe_Şartnamesi_2026.txt");
    assert_eq!(ex_bytes, payload_doc);

    let (_, ex_page_bytes) = extract_attachment_bytes(&session.doc, page_att.annot_id).unwrap();
    assert_eq!(ex_page_bytes, payload_page);

    // Disk kaydı sonrası eklerin ve /UF UTF-16BE dosya adlarının korunduğunu doğrula
    let pdf_path = dir.join("damga_ek.pdf");
    session.save_as(&pdf_path).unwrap();
    let reopened = PdfSession::open(&pdf_path).unwrap();
    let reopened_atts = list_attachments(&reopened.doc);
    assert_eq!(reopened_atts.len(), 2);
    let fs_dict = reopened.doc.get_dictionary(doc_att.filespec_id).unwrap();
    assert_eq!(
        object_to_text(fs_dict.get(b"UF").unwrap()).as_deref(),
        Some("Bütçe_Şartnamesi_2026.txt")
    );

    delete_attachment(&mut session, doc_att.filespec_id, None, None).unwrap();
    assert_eq!(list_attachments(&session.doc).len(), 1);

    let png = render_engine
        .render_page_png_cached(&session.id, session.revision, &session.doc, &TileRequest {
            page_number: 1,
            dpi: 72.0,
            clip_px: None,
        })
        .unwrap();
    assert!(png.len() > 300);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_compare_files_turkish_text_formatting_and_visual_diff() {
    let dir = make_temp_dir("odak_annot_compare");
    let font_reg = FontRegistry::new();
    let render_engine = PdfRenderEngine::default();

    let mut old_session = PdfSession::create_blank_with_pages(1, 595.28, 841.89);
    write_turkish_lines_on_page(
        &mut old_session,
        &font_reg,
        1,
        &[
            ("İstanbul Şehir Planı Raporu", 60.0, 760.0, 14.0, false),
            ("Işık ölçümleri normal düzeydedir.", 60.0, 720.0, 12.0, false),
        ],
    );

    let mut new_session = PdfSession::create_blank_with_pages(2, 595.28, 841.89);
    write_turkish_lines_on_page(
        &mut new_session,
        &font_reg,
        1,
        &[
            // Kalın yapıldı + "Planı" -> "Projesi" değiştirildi
            ("İstanbul Şehir Projesi Raporu", 60.0, 760.0, 16.0, true),
            // "Işık" -> "Güneş" ve punto/biçim aynı
            ("Güneş ölçümleri normal düzeydedir.", 60.0, 720.0, 12.0, false),
        ],
    );
    write_turkish_lines_on_page(
        &mut new_session,
        &font_reg,
        2,
        &[("İkinci sayfa yeni eklendi.", 60.0, 760.0, 12.0, false)],
    );

    let report = compare_documents(
        &render_engine,
        &old_session.doc,
        "eski_sürüm.pdf",
        &new_session.doc,
        "yeni_sürüm.pdf",
        &CompareOptions::default(),
    )
    .unwrap();

    assert_eq!(report.old_page_count, 1);
    assert_eq!(report.new_page_count, 2);
    assert!(report.total_text_changes >= 2);
    assert!(report.total_formatting_changes >= 1);
    assert!(report.total_visual_regions >= 1);
    assert_eq!(report.pages[0].status, PageCompareStatus::TextChanged);
    assert_eq!(report.pages[1].status, PageCompareStatus::Added);
    assert!(report.pages[0]
        .text_diffs
        .iter()
        .any(|d| d.kind == TextDiffKind::Modified
            && d.old_text.contains("Planı")
            && d.new_text.contains("Projesi")));

    let pair = render_compare_page_pair(
        &render_engine,
        &old_session.doc,
        &new_session.doc,
        1,
        72.0,
        24,
    )
    .unwrap();
    assert!(!pair.old_png.is_empty());
    assert!(!pair.new_png.is_empty());
    assert!(!pair.diff_overlay_png.is_empty());
    assert!(pair.diff_ratio > 0.0);

    let pdf_rep = dir.join("karsilastirma.pdf");
    let html_rep = dir.join("karsilastirma.html");
    export_compare_report_pdf(&report, &font_reg, &pdf_rep).unwrap();
    export_compare_report_html(&report, &html_rep).unwrap();

    let html_text = std::fs::read_to_string(&html_rep).unwrap();
    assert!(html_text.contains("İstanbul Şehir"));
    assert!(PdfSession::open(&pdf_rep).unwrap().page_count() >= 1);

    // Türkçe büyük/küçük harf duyarsız karşılaştırma: "İstanbul Işık" == "İSTANBUL ışık" -> 0 fark
    let mut ci_old = PdfSession::create_blank(595.28, 841.89);
    write_turkish_lines_on_page(&mut ci_old, &font_reg, 1, &[("İstanbul Işık", 60.0, 740.0, 12.0, false)]);
    let mut ci_new = PdfSession::create_blank(595.28, 841.89);
    write_turkish_lines_on_page(&mut ci_new, &font_reg, 1, &[("İSTANBUL ışık", 60.0, 740.0, 12.0, false)]);
    let ci_rep = compare_documents(
        &render_engine,
        &ci_old.doc,
        "ci_a.pdf",
        &ci_new.doc,
        "ci_b.pdf",
        &CompareOptions {
            case_sensitive: false,
            turkish_locale: true,
            include_formatting: false,
            include_visual_diff: false,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(ci_rep.total_text_changes, 0);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_xfdf_roundtrip_turkish_filter_and_comment_summary() {
    let dir = make_temp_dir("odak_annot_xfdf");
    let font_reg = FontRegistry::new();
    let mut src_session = PdfSession::create_blank_with_pages(2, 595.28, 841.89);

    let h = add_text_markup(
        &mut src_session,
        &TextMarkupRequest {
            page_number: 1,
            kind: AnnotationKind::Highlight,
            rect: [60.0, 700.0, 220.0, 720.0],
            quad_points: None,
            color_rgb: [0.99, 0.85, 0.2],
            opacity: 0.5,
            author: "İsmail Çetin".into(),
            contents: "İSTANBUL şubesi & <özel> kontrol".into(),
            subject: None,
        },
    )
    .unwrap();
    let n = add_sticky_note(
        &mut src_session,
        &StickyNoteRequest {
            page_number: 2,
            point: [120.0, 620.0],
            icon: StickyNoteIcon::Note,
            color_rgb: [0.2, 0.6, 0.9],
            opacity: 1.0,
            author: "Ahmet Işık".into(),
            contents: "IŞIK ölçümü tamamlandı; ÇAĞRI bekliyor.".into(),
            subject: None,
        },
    )
    .unwrap();
    let _r = reply_to_annotation(
        &mut src_session,
        2,
        n.annot_id,
        "Şebnem Ünal",
        "Tamamdır, işleme alındı.",
    )
    .unwrap();

    // Türkçe yerel kurallı filtreleme: "istanbul" -> "İSTANBUL" eşleşir; "isik" -> "IŞIK" eşleşmez!
    let all = list_annotations(&src_session.doc, None);
    let ist_hits = filter_and_sort_annotations(
        &all,
        Some(&AnnotationFilter {
            query: Some("istanbul".into()),
            ..Default::default()
        }),
        AnnotationSortBy::Author,
    );
    assert_eq!(ist_hits.len(), 1);
    assert_eq!(ist_hits[0].nm, h.nm);

    let wrong_isik = filter_and_sort_annotations(
        &all,
        Some(&AnnotationFilter {
            query: Some("isik".into()),
            ..Default::default()
        }),
        AnnotationSortBy::Author,
    );
    assert!(wrong_isik.is_empty());

    let right_isik = filter_and_sort_annotations(
        &all,
        Some(&AnnotationFilter {
            query: Some("ışık".into()),
            ..Default::default()
        }),
        AnnotationSortBy::Author,
    );
    assert_eq!(right_isik.len(), 1);
    assert_eq!(right_isik[0].nm, n.nm);

    // Yazar sıralaması: Ahmet Işık < İsmail Çetin < Şebnem Ünal
    let sorted = filter_and_sort_annotations(&all, None, AnnotationSortBy::Author);
    assert_eq!(sorted[0].author, "Ahmet Işık");
    assert_eq!(sorted[1].author, "İsmail Çetin");
    assert_eq!(sorted[2].author, "Şebnem Ünal");

    // XFDF dışa aktarma -> yeni boş belgeye içe aktarma -> yanıt bağlantısı korunmalı
    let xfdf_xml = export_annotations_xfdf(&src_session.doc, "ornek_turkce.pdf", None);
    assert!(xfdf_xml.contains("İSTANBUL şubesi &amp; &lt;özel&gt; kontrol"));

    let mut dst_session = PdfSession::create_blank_with_pages(2, 595.28, 841.89);
    let imp_rep =
        import_annotations_xfdf(&mut dst_session, &font_reg, &xfdf_xml, XfdfImportMode::Merge)
            .unwrap();
    assert_eq!(imp_rep.imported_count, 3);
    assert_eq!(imp_rep.replies_linked, 1);

    let imported_list = list_annotations(&dst_session.doc, None);
    assert_eq!(imported_list.len(), 3);
    let imported_reply = imported_list
        .iter()
        .find(|r| r.author == "Şebnem Ünal")
        .unwrap();
    assert_eq!(imported_reply.in_reply_to_nm.as_deref(), Some(n.nm.as_str()));

    // Tekrar Merge yapıldığında yinelenenler atlanmalı
    let dup_rep =
        import_annotations_xfdf(&mut dst_session, &font_reg, &xfdf_xml, XfdfImportMode::Merge)
            .unwrap();
    assert_eq!(dup_rep.imported_count, 0);
    assert_eq!(dup_rep.skipped_duplicates, 3);

    // Yorum Özeti Raporları: PDF, HTML ve UTF-8-BOM CSV (;)
    let sum_pdf = dir.join("ozet.pdf");
    let sum_html = dir.join("ozet.html");
    let sum_csv = dir.join("ozet.csv");

    export_comment_summary(
        &dst_session.doc,
        "ornek_turkce.pdf",
        None,
        AnnotationSortBy::Author,
        CommentSummaryFormat::Pdf,
        &font_reg,
        &sum_pdf,
    )
    .unwrap();
    export_comment_summary(
        &dst_session.doc,
        "ornek_turkce.pdf",
        None,
        AnnotationSortBy::Author,
        CommentSummaryFormat::Html,
        &font_reg,
        &sum_html,
    )
    .unwrap();
    export_comment_summary(
        &dst_session.doc,
        "ornek_turkce.pdf",
        None,
        AnnotationSortBy::Author,
        CommentSummaryFormat::Csv,
        &font_reg,
        &sum_csv,
    )
    .unwrap();

    assert!(PdfSession::open(&sum_pdf).unwrap().page_count() >= 1);
    let html_body = std::fs::read_to_string(&sum_html).unwrap();
    assert!(html_body.contains("İsmail Çetin"));
    let csv_bytes = std::fs::read(&sum_csv).unwrap();
    assert_eq!(&csv_bytes[..3], &[0xEF, 0xBB, 0xBF]);
    let csv_str = std::str::from_utf8(&csv_bytes[3..]).unwrap();
    assert!(csv_str.contains(";İsmail Çetin;"));

    let _ = std::fs::remove_dir_all(&dir);
}
