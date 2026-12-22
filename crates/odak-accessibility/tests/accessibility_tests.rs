use std::path::PathBuf;

use lopdf::content::{Content, Operation};
use lopdf::{Dictionary, Object, Stream};
use odak_accessibility::{
    add_structure_tag, auto_tag_document, autofix_pdf_ua_issues, check_pdf_ua_compliance,
    delete_structure_tag, detect_sentence_language, export_accessibility_report_html,
    extract_document_reading_sentences, read_structure_tree, reorder_structure_tag,
    split_turkish_sentences, update_structure_tag, AddTagRequest, AutoTagOptions, StructRole,
    TagUpdateRequest,
};
use odak_core::PdfSession;
use odak_fonts::{collect_used_glyphs, embed_subset_font_in_tx, encode_shaped_line_to_tj, shape_text_tr, FontRegistry, ShapedLine};
use odak_forms::{create_form_field, CreateFormFieldRequest, FormFieldKind, FormTextAlign};
use odak_platform_win::{list_local_voices, TtsController};

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("odak_a11y_{tag}_{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).expect("geçici dizin oluşturulamadı");
    dir
}

fn make_turkish_pdf_session() -> PdfSession {
    let registry = FontRegistry::new();
    let mut session = PdfSession::create_blank(595.28, 841.89);

    session
        .apply_mutation_with("Türkçe İçerik Ekle", |tx| {
            let page_id = *tx.doc().get_pages().values().next().unwrap();
            let lines = [
                ("İstanbul Raporu", 72.0f32, 760.0f32, 22.0f32),
                (
                    "Dr. Ahmet Şahin tarafından 18.12.2026 tarihinde onaylandı. Toplam tutar 1.250,50 TL olarak hesaplandı.",
                    72.0,
                    715.0,
                    11.0,
                ),
                (
                    "This summary is available in English as well.",
                    72.0,
                    680.0,
                    11.0,
                ),
            ];
            let all_text = lines
                .iter()
                .map(|(t, _, _, _)| *t)
                .collect::<Vec<_>>()
                .join(" ");
            let resolved = registry
                .resolve_for_text("Liberation Sans", false, false, &all_text)
                .expect("font çözümlenmeli");
            let mut shaped_items = Vec::new();
            for (txt, x, y, sz) in lines {
                let shaped = shape_text_tr(&resolved.ttf_bytes, resolved.face_index, txt, sz)
                    .expect("şekillendirme çalışmalı");
                shaped_items.push((shaped, x, y, sz));
            }
            let shaped_vec: Vec<ShapedLine> = shaped_items.iter().map(|(s, _, _, _)| s.clone()).collect();
            let glyphs = collect_used_glyphs(&shaped_vec);
            let f_handle = embed_subset_font_in_tx(tx, &resolved, &glyphs, "F1".to_string())
                .expect("font gömülmeli");

            let mut ops = Vec::new();
            for (shaped, x, y, sz) in shaped_items {
                let tj = encode_shaped_line_to_tj(&shaped, &f_handle);
                ops.push(Operation::new("BT", vec![]));
                ops.push(Operation::new(
                    "Tf",
                    vec![
                        Object::Name(f_handle.resource_name.as_bytes().to_vec()),
                        Object::Real(sz as f64),
                    ],
                ));
                ops.push(Operation::new(
                    "Tm",
                    vec![
                        Object::Real(1.0),
                        Object::Real(0.0),
                        Object::Real(0.0),
                        Object::Real(1.0),
                        Object::Real(x as f64),
                        Object::Real(y as f64),
                    ],
                ));
                ops.push(Operation::new("TJ", vec![tj]));
                ops.push(Operation::new("ET", vec![]));
            }

            let encoded = Content { operations: ops }.encode().unwrap();
            let cid = tx.add_object(Stream::new(Dictionary::new(), encoded));
            let mut pd = tx.doc().get_dictionary(page_id).unwrap().clone();
            pd.set("Contents", Object::Reference(cid));
            let res_id = pd.get(b"Resources").and_then(|o| o.as_reference()).unwrap();
            let mut res = tx.doc().get_dictionary(res_id).unwrap().clone();
            let mut fonts = Dictionary::new();
            fonts.set(f_handle.resource_name.clone(), Object::Reference(f_handle.font_obj_id));
            res.set("Font", Object::Dictionary(fonts));
            tx.set_object(res_id, Object::Dictionary(res));
            tx.set_object(page_id, Object::Dictionary(pd));
            Ok::<_, odak_accessibility::AccessibilityError>(())
        })
        .unwrap();

    session
}

#[test]
fn test_turkish_sentence_splitting_abbreviations_and_bilingual_lang_detect() {
    let sample = "T.C. Prof. Dr. Ömer Çağlar 18.12.2026 tarihinde 1.250,50 TL ödedi. İkinci cümle burada! This sentence is strictly English.";
    let sents = split_turkish_sentences(sample);
    assert_eq!(sents.len(), 3, "Beklenen 3 cümle, bulunan: {sents:?}");
    assert!(sents[0].contains("T.C.") && sents[0].contains("18.12.2026") && sents[0].contains("1.250,50"));
    assert_eq!(detect_sentence_language(&sents[0]), "tr-TR");
    assert_eq!(detect_sentence_language(&sents[1]), "tr-TR");
    assert_eq!(detect_sentence_language(&sents[2]), "en-US");
}

#[test]
fn test_extract_reading_order_sentences_with_bounding_rects() {
    let session = make_turkish_pdf_session();
    let sents = extract_document_reading_sentences(&session.doc, Some(1))
        .expect("okuma sırası çıkarılabilmeli");
    assert!(sents.len() >= 3, "En az 3 cümle çıkarılmalı: {sents:?}");
    assert!(
        sents.iter().any(|s| s.text.contains("İstanbul Raporu")),
        "Türkçe başlık cümlesi bulunmalı"
    );
    assert!(
        sents.iter().any(|s| s.detected_lang == "tr-TR"),
        "Türkçe cümle dili algılanmalı"
    );
    assert!(
        sents.iter().any(|s| s.detected_lang == "en-US"),
        "İngilizce cümle dili algılanmalı"
    );
    assert!(
        sents.iter().any(|s| !s.rects.is_empty()),
        "Senkronize vurgulama kutuları (rects) dolu olmalı"
    );
}

#[test]
fn test_auto_tag_struct_tree_crud_reorder_and_undo_redo() {
    let mut session = make_turkish_pdf_session();
    let tree = auto_tag_document(
        &mut session,
        &AutoTagOptions {
            document_lang: "tr-TR".into(),
            document_title: Some("İstanbul Erişilebilirlik Testi".into()),
            mark_pdf_ua_xmp: true,
            set_display_doc_title: true,
            overwrite_existing: true,
        },
    )
    .expect("otomatik etiketleme çalışmalı");

    assert_eq!(tree.len(), 1);
    assert_eq!(tree[0].role, StructRole::Document);
    let initial_children = tree[0].children.len();
    assert!(initial_children >= 2, "Yapı ağacında alt düğümler olmalı");

    // Yeni Figure etiketi ekle
    let after_add = add_structure_tag(
        &mut session,
        &AddTagRequest {
            parent_object_id: tree[0].object_id,
            role: StructRole::Figure,
            page_number: 1,
            text_preview: "İstanbul Boğazı Grafiği".into(),
            alt_text: None,
            lang: Some("tr-TR".into()),
            bbox: Some([72.0, 400.0, 250.0, 520.0]),
        },
    )
    .expect("yeni etiket eklenebilmeli");
    let fig_node = after_add[0]
        .children
        .iter()
        .find(|c| c.role == StructRole::Figure)
        .expect("Figure etiketi bulunmalı");
    let fig_id = fig_node.object_id.unwrap();

    // Alt metin (/Alt) güncelle
    let after_upd = update_structure_tag(
        &mut session,
        &TagUpdateRequest {
            object_id: fig_id,
            role: None,
            alt_text: Some(Some("2026 yılı İstanbul boğaz köprüsü istatistik grafiği".into())),
            actual_text: None,
            lang: None,
        },
    )
    .expect("alt metin güncellenebilmeli");
    assert_eq!(
        after_upd[0]
            .children
            .iter()
            .find(|c| c.object_id == Some(fig_id))
            .unwrap()
            .alt_text
            .as_deref(),
        Some("2026 yılı İstanbul boğaz köprüsü istatistik grafiği")
    );

    // Okuma sırasını yukarı taşı
    let pos_before = after_upd[0]
        .children
        .iter()
        .position(|c| c.object_id == Some(fig_id))
        .unwrap();
    let after_move = reorder_structure_tag(&mut session, fig_id, -1).expect("sıralama çalışmalı");
    let pos_after = after_move[0]
        .children
        .iter()
        .position(|c| c.object_id == Some(fig_id))
        .unwrap();
    assert_eq!(pos_after, pos_before.saturating_sub(1));

    // Sil + Geri Al / Yinele
    let after_del = delete_structure_tag(&mut session, fig_id).expect("silme çalışmalı");
    assert_eq!(after_del[0].children.len(), initial_children);

    session.undo().unwrap();
    assert_eq!(read_structure_tree(&session.doc)[0].children.len(), initial_children + 1);
    session.redo().unwrap();
    assert_eq!(read_structure_tree(&session.doc)[0].children.len(), initial_children);
}

#[test]
fn test_pdf_ua_compliance_check_and_autofix_roundtrip() {
    let dir = temp_dir("compliance");
    let mut session = make_turkish_pdf_session();
    let registry = FontRegistry::new();

    // İpucu (/TU) eksik bir form alanı ekle
    create_form_field(
        &mut session,
        &registry,
        &CreateFormFieldRequest {
            page_number: 1,
            kind: FormFieldKind::Text,
            name: "Basvuran_Adi".into(),
            tooltip: "".into(),
            rect: [72.0, 560.0, 260.0, 584.0],
            default_value: "".into(),
            export_value: "Yes".into(),
            options: vec![],
            required: false,
            read_only: false,
            multiline: false,
            align: FormTextAlign::Left,
            font_family: "Liberation Sans".into(),
            font_size: 11.0,
        },
    )
    .unwrap();

    // 1. Etiketsiz belgede hatalar yakalanmalı
    let before = check_pdf_ua_compliance(&session.doc);
    assert!(!before.passed);
    assert!(before.error_count >= 3, "UA-META/LANG/TAG/FORM hataları saptanmalı: {before:?}");

    // 2. Otomatik düzeltme
    let after = autofix_pdf_ua_issues(&mut session, "tr-TR").expect("otomatik düzeltme çalışmalı");
    assert!(after.passed, "Düzeltme sonrası tüm kritik kurallar geçmeli: {after:?}");
    assert!(after.marked_tagged);
    assert!(after.has_struct_tree);
    assert!(after.pdf_ua_identifier_present);
    assert_eq!(after.document_lang.as_deref(), Some("tr-TR"));
    assert_eq!(after.forms_missing_tooltip, 0);

    // 3. Çevrimdışı HTML raporu dışa aktar
    let report_path = dir.join("erisilebilirlik_raporu.html");
    export_accessibility_report_html(&after, "test_rapor.pdf", &report_path)
        .expect("HTML raporu yazılabilmeli");
    let html = std::fs::read_to_string(&report_path).unwrap();
    assert!(html.contains("PDF/UA-1 Erişilebilirlik Raporu"));
    assert!(html.contains("UYUMLU"));
    assert!(html.contains("tr-TR"));

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn test_tts_list_voices_and_stop_safety() {
    let voices = list_local_voices();
    assert!(voices.is_ok(), "list_local_voices ortamda ses olmasa bile hata vermemeli");

    let ctrl = TtsController::new();
    assert!(ctrl.stop().is_ok(), "Boş durumda stop() güvenle Ok dönmeli");
    assert!(ctrl.stop().is_ok());
}
