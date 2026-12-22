use std::collections::HashMap;
use std::path::PathBuf;

use lopdf::content::{Content, Operation};
use lopdf::Object;
use odak_convert_ocr::zip_io::ZipArchive;
use odak_core::{pdf_text_object, save_document_atomic, PdfSession};
use odak_fonts::FontRegistry;
use odak_forms::{
    aggregate_forms_to_spreadsheet, clear_form_values, create_form_field,
    detect_and_create_form_fields, detect_form_fields_on_page, export_form_data,
    import_form_data, list_form_fields, preview_js_script, recalculate_and_validate_form,
    set_form_field_value, update_form_field, validate_turkish_tc_kimlik, CalcOp,
    CalculationSpec, CreateFormFieldRequest, FieldFormatKind, FormAggregateFormat,
    FormAggregateOptions, FormDataFormat, FormFieldKind, FormTextAlign,
    UpdateFormFieldRequest, ValidationSpec, VisibilityAction, VisibilityOp, VisibilityRule,
};

fn test_temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("odak_forms_{label}_{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).expect("geçici test dizini oluşturulabilmeli");
    dir
}

#[test]
fn test_create_edit_fill_all_field_types_turkish_unicode_and_undo() {
    let registry = FontRegistry::new();
    let mut session = PdfSession::create_blank(595.28, 841.89);

    // 1. Metin alanı (Türkçe özel karakterlerle)
    let txt_rec = create_form_field(
        &mut session,
        &registry,
        &CreateFormFieldRequest {
            page_number: 1,
            kind: FormFieldKind::Text,
            name: "Adı_Soyadı".into(),
            tooltip: "Başvuru sahibinin adı soyadı".into(),
            rect: [72.0, 720.0, 320.0, 746.0],
            default_value: "".into(),
            export_value: "Yes".into(),
            options: vec![],
            required: true,
            read_only: false,
            multiline: false,
            align: FormTextAlign::Left,
            font_family: "Liberation Sans".into(),
            font_size: 11.0,
        },
    )
    .expect("metin alanı eklenebilmeli");

    // 2. Onay kutusu
    let _chk_rec = create_form_field(
        &mut session,
        &registry,
        &CreateFormFieldRequest {
            page_number: 1,
            kind: FormFieldKind::Checkbox,
            name: "Sözleşme_Onayı".into(),
            tooltip: "Kuralları kabul ediyorum".into(),
            rect: [72.0, 680.0, 88.0, 696.0],
            default_value: "".into(),
            export_value: "Evet".into(),
            options: vec![],
            required: false,
            read_only: false,
            multiline: false,
            align: FormTextAlign::Left,
            font_family: "Liberation Sans".into(),
            font_size: 10.0,
        },
    )
    .expect("onay kutusu eklenebilmeli");

    // 3. Radyo grubu (aynı grup adı, 2 seçenek)
    for (idx, exp) in ["Bireysel", "Kurumsal"].iter().enumerate() {
        let x = 72.0 + idx as f32 * 110.0;
        create_form_field(
            &mut session,
            &registry,
            &CreateFormFieldRequest {
                page_number: 1,
                kind: FormFieldKind::Radio,
                name: "Başvuru_Türü".into(),
                tooltip: format!("Başvuru türü: {exp}"),
                rect: [x, 640.0, x + 16.0, 656.0],
                default_value: "".into(),
                export_value: (*exp).into(),
                options: vec![],
                required: false,
                read_only: false,
                multiline: false,
                align: FormTextAlign::Left,
                font_family: "Liberation Sans".into(),
                font_size: 10.0,
            },
        )
        .expect("radyo düğmesi eklenebilmeli");
    }

    // 4. Açılır liste (Dropdown)
    create_form_field(
        &mut session,
        &registry,
        &CreateFormFieldRequest {
            page_number: 1,
            kind: FormFieldKind::Dropdown,
            name: "Şehir".into(),
            tooltip: "İkamet ili".into(),
            rect: [72.0, 595.0, 260.0, 620.0],
            default_value: "İstanbul".into(),
            export_value: "Yes".into(),
            options: vec![
                "İstanbul".into(),
                "İzmir".into(),
                "Çanakkale".into(),
                "Şanlıurfa".into(),
                "Gümüşhane".into(),
            ],
            required: false,
            read_only: false,
            multiline: false,
            align: FormTextAlign::Left,
            font_family: "Liberation Sans".into(),
            font_size: 11.0,
        },
    )
    .expect("açılır liste eklenebilmeli");

    // 5. Liste kutusu (ListBox)
    create_form_field(
        &mut session,
        &registry,
        &CreateFormFieldRequest {
            page_number: 1,
            kind: FormFieldKind::ListBox,
            name: "Eğitim_Dili".into(),
            tooltip: "Eğitim dili seçimi".into(),
            rect: [300.0, 540.0, 460.0, 620.0],
            default_value: "Türkçe".into(),
            export_value: "Yes".into(),
            options: vec!["Türkçe".into(), "İngilizce".into(), "Almanca".into()],
            required: false,
            read_only: false,
            multiline: false,
            align: FormTextAlign::Left,
            font_family: "Liberation Sans".into(),
            font_size: 11.0,
        },
    )
    .expect("liste kutusu eklenebilmeli");

    // Doldurma (Türkçe karakterler: ç, ğ, ı, İ, ö, ş, ü)
    set_form_field_value(&mut session, &registry, "Adı_Soyadı", "Çağlar Şükrü İğde")
        .expect("metin doldurulabilmeli");
    set_form_field_value(&mut session, &registry, "Sözleşme_Onayı", "Evet")
        .expect("onay kutusu işaretlenebilmeli");
    set_form_field_value(&mut session, &registry, "Başvuru_Türü", "Kurumsal")
        .expect("radyo seçilebilmeli");
    set_form_field_value(&mut session, &registry, "Şehir", "Şanlıurfa")
        .expect("açılır liste değeri değişebilmeli");
    set_form_field_value(&mut session, &registry, "Eğitim_Dili", "İngilizce")
        .expect("liste kutusu değeri değişebilmeli");

    let fields = list_form_fields(&session.doc);
    assert_eq!(fields.len(), 6);
    let adi = fields.iter().find(|f| f.name == "Adı_Soyadı").unwrap();
    assert_eq!(adi.value, "Çağlar Şükrü İğde");
    assert_eq!(adi.widget_id, txt_rec.widget_id);

    let kurumsal = fields
        .iter()
        .find(|f| f.name == "Başvuru_Türü" && f.export_value == "Kurumsal")
        .unwrap();
    assert_eq!(kurumsal.value, "Kurumsal");
    let bireysel = fields
        .iter()
        .find(|f| f.name == "Başvuru_Türü" && f.export_value == "Bireysel")
        .unwrap();
    assert_eq!(bireysel.value, "");

    // /AP /N görünüm akışının gömülü Unicode fontla oluştuğunu doğrula
    let wdict = session.doc.get_dictionary(adi.widget_id).unwrap();
    assert!(wdict.has(b"AP"), "Form alanı /AP görünüm akışına sahip olmalı");

    // Geri Al (Undo) & Yinele (Redo) doğrulaması
    let undo_label = session.undo().expect("geri alma çalışmalı");
    assert!(!undo_label.is_empty());
    let after_undo = list_form_fields(&session.doc);
    assert_eq!(
        after_undo
            .iter()
            .find(|f| f.name == "Eğitim_Dili")
            .unwrap()
            .value,
        "Türkçe"
    );
    session.redo().expect("yineleme çalışmalı");
    assert_eq!(
        list_form_fields(&session.doc)
            .iter()
            .find(|f| f.name == "Eğitim_Dili")
            .unwrap()
            .value,
        "İngilizce"
    );

    // /FT /Sig alanlarının list_form_fields tarafından kesinlikle hariç tutulduğunu doğrula
    session
        .apply_mutation_with("Sahte Sig Filtre Testi", |tx| {
            let mut sig = lopdf::Dictionary::new();
            sig.set("Type", Object::Name(b"Annot".to_vec()));
            sig.set("Subtype", Object::Name(b"Widget".to_vec()));
            sig.set("FT", Object::Name(b"Sig".to_vec()));
            sig.set("T", pdf_text_object("YasakImza"));
            sig.set(
                "Rect",
                Object::Array(vec![
                    Object::Real(10.0),
                    Object::Real(10.0),
                    Object::Real(80.0),
                    Object::Real(30.0),
                ]),
            );
            let sid = tx.add_object(sig);
            let page_id = *tx.doc().get_pages().values().next().unwrap();
            let mut page_d = tx.doc().get_dictionary(page_id).unwrap().clone();
            let mut annots = page_d
                .get(b"Annots")
                .and_then(|o| o.as_array().cloned())
                .unwrap_or_default();
            annots.push(Object::Reference(sid));
            page_d.set("Annots", Object::Array(annots));
            tx.set_object(page_id, Object::Dictionary(page_d));
            Ok::<_, odak_forms::FormError>(())
        })
        .unwrap();
    let filtered = list_form_fields(&session.doc);
    assert!(
        !filtered.iter().any(|f| f.name == "YasakImza"),
        "/FT /Sig alanları listelenmemeli"
    );

    // Alan temizleme
    let cleared = clear_form_values(&mut session, &registry).expect("form temizlenebilmeli");
    assert!(cleared.fields.iter().all(|f| f.value.is_empty()));
}

#[test]
fn test_auto_detect_static_form_boxes_underlines_checkboxes_skips_signature() {
    let registry = FontRegistry::new();
    let mut session = PdfSession::create_blank(595.28, 841.89);

    // Sayfaya statik metin etiketleri, form kutusu, onay kutucuğu, alt çizgi ve İmza etiketi çiz
    session
        .apply_mutation_with("Statik Form Çiz", |tx| {
            let page_id = *tx.doc().get_pages().values().next().unwrap();
            let labels = [
                ("Adı Soyadı:", 70.0f32, 740.0f32),
                ("T.C. Kimlik No:", 70.0, 690.0),
                ("Doğum Tarihi:", 70.0, 640.0),
                ("Onaylıyorum:", 100.0, 592.0),
                ("Yetkili İmza:", 70.0, 520.0),
            ];
            let all_text = labels
                .iter()
                .map(|(lbl, _, _)| *lbl)
                .collect::<Vec<_>>()
                .join(" ");
            let resolved = registry
                .resolve_for_text("Liberation Sans", false, false, &all_text)
                .map_err(|e| odak_forms::FormError::Font(e.to_string()))?;

            let mut shaped_items = Vec::new();
            for (lbl, x, y) in labels {
                let shaped =
                    odak_fonts::shape_text_tr(&resolved.ttf_bytes, resolved.face_index, lbl, 11.0)
                        .map_err(|e| odak_forms::FormError::Font(e.to_string()))?;
                shaped_items.push((shaped, x, y));
            }
            let shaped_lines: Vec<odak_fonts::ShapedLine> =
                shaped_items.iter().map(|(s, _, _)| s.clone()).collect();
            let glyphs = odak_fonts::collect_used_glyphs(&shaped_lines);
            let f_handle =
                odak_fonts::embed_subset_font_in_tx(tx, &resolved, &glyphs, "F1".to_string())
                    .map_err(|e| odak_forms::FormError::Font(e.to_string()))?;

            let mut ops = Vec::new();
            for (shaped, x, y) in shaped_items {
                let tj = odak_fonts::encode_shaped_line_to_tj(&shaped, &f_handle);
                ops.push(Operation::new("BT", vec![]));
                ops.push(Operation::new(
                    "Tf",
                    vec![
                        Object::Name(f_handle.resource_name.as_bytes().to_vec()),
                        Object::Real(11.0),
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

            // Dikdörtgen metin kutusu ("Adı Soyadı:" yanında)
            ops.push(Operation::new(
                "re",
                vec![
                    Object::Real(180.0),
                    Object::Real(732.0),
                    Object::Real(220.0),
                    Object::Real(22.0),
                ],
            ));
            ops.push(Operation::new("S", vec![]));

            // Dikdörtgen metin kutusu ("T.C. Kimlik No:" yanında)
            ops.push(Operation::new(
                "re",
                vec![
                    Object::Real(180.0),
                    Object::Real(682.0),
                    Object::Real(160.0),
                    Object::Real(22.0),
                ],
            ));
            ops.push(Operation::new("S", vec![]));

            // Yatay çizgi (Doğum Tarihi altında/yanında)
            ops.push(Operation::new(
                "m",
                vec![Object::Real(180.0), Object::Real(638.0)],
            ));
            ops.push(Operation::new(
                "l",
                vec![Object::Real(320.0), Object::Real(638.0)],
            ));
            ops.push(Operation::new("S", vec![]));

            // Küçük onay kutucuğu ("Onaylıyorum:" solunda)
            ops.push(Operation::new(
                "re",
                vec![
                    Object::Real(74.0),
                    Object::Real(588.0),
                    Object::Real(14.0),
                    Object::Real(14.0),
                ],
            ));
            ops.push(Operation::new("S", vec![]));

            // İmza kutusu ("Yetkili İmza:" yanında — mutlaka ATLANMALI!)
            ops.push(Operation::new(
                "re",
                vec![
                    Object::Real(180.0),
                    Object::Real(510.0),
                    Object::Real(180.0),
                    Object::Real(36.0),
                ],
            ));
            ops.push(Operation::new("S", vec![]));

            let encoded = Content { operations: ops }
                .encode()
                .map_err(odak_forms::FormError::Lopdf)?;
            let cid = tx.add_object(lopdf::Stream::new(lopdf::Dictionary::new(), encoded));
            let mut pd = tx.doc().get_dictionary(page_id).unwrap().clone();
            pd.set("Contents", Object::Reference(cid));
            let res_id = pd
                .get(b"Resources")
                .and_then(|o| o.as_reference())
                .unwrap();
            let mut res = tx.doc().get_dictionary(res_id).unwrap().clone();
            let mut fonts = lopdf::Dictionary::new();
            fonts.set(f_handle.resource_name.clone(), Object::Reference(f_handle.font_obj_id));
            res.set("Font", Object::Dictionary(fonts));
            tx.set_object(res_id, Object::Dictionary(res));
            tx.set_object(page_id, Object::Dictionary(pd));
            Ok::<_, odak_forms::FormError>(())
        })
        .unwrap();

    let detected = detect_form_fields_on_page(&session.doc, 1).expect("algılama çalışmalı");
    assert!(
        detected.len() >= 3,
        "Metin kutuları, yatay çizgi ve onay kutusu algılanmalı: {detected:?}"
    );
    assert!(
        detected
            .iter()
            .any(|c| c.kind == FormFieldKind::Checkbox),
        "Küçük kare kutu Checkbox olarak algılanmalı"
    );
    assert!(
        detected
            .iter()
            .any(|c| c.suggested_format == FieldFormatKind::TurkishTcKimlik),
        "T.C. Kimlik etiketi yanındaki kutuda TurkishTcKimlik biçimi önerilmeli"
    );
    assert!(
        !detected
            .iter()
            .any(|c| c.suggested_name.contains("imza") || c.suggested_label.to_lowercase().contains("imza")),
        "İmza etiketi ve kutusu kapsam gereği KESİNLİKLE atlanmalı: {detected:?}"
    );

    let created = detect_and_create_form_fields(&mut session, &registry, Some("1"))
        .expect("algılanan alanlar eklenebilmeli");
    assert_eq!(created.len(), detected.len());
}

#[test]
fn test_js_calculations_chain_turkish_numbers_validation_and_visibility() {
    let registry = FontRegistry::new();
    let mut session = PdfSession::create_blank(595.28, 841.89);

    let f_adet = create_form_field(
        &mut session,
        &registry,
        &CreateFormFieldRequest {
            page_number: 1,
            kind: FormFieldKind::Text,
            name: "Adet".into(),
            tooltip: "".into(),
            rect: [70.0, 740.0, 150.0, 762.0],
            default_value: "2".into(),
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

    let _f_fiyat = create_form_field(
        &mut session,
        &registry,
        &CreateFormFieldRequest {
            page_number: 1,
            kind: FormFieldKind::Text,
            name: "BirimFiyat".into(),
            tooltip: "".into(),
            rect: [170.0, 740.0, 270.0, 762.0],
            default_value: "1.250,50".into(),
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

    let f_ara = create_form_field(
        &mut session,
        &registry,
        &CreateFormFieldRequest {
            page_number: 1,
            kind: FormFieldKind::Text,
            name: "AraToplam".into(),
            tooltip: "".into(),
            rect: [290.0, 740.0, 390.0, 762.0],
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

    let f_genel = create_form_field(
        &mut session,
        &registry,
        &CreateFormFieldRequest {
            page_number: 1,
            kind: FormFieldKind::Text,
            name: "GenelToplam".into(),
            tooltip: "".into(),
            rect: [410.0, 740.0, 520.0, 762.0],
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

    let f_tckn = create_form_field(
        &mut session,
        &registry,
        &CreateFormFieldRequest {
            page_number: 1,
            kind: FormFieldKind::Text,
            name: "TCKN".into(),
            tooltip: "".into(),
            rect: [70.0, 690.0, 220.0, 712.0],
            default_value: "12345678901".into(),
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

    let _f_kurumsal_chk = create_form_field(
        &mut session,
        &registry,
        &CreateFormFieldRequest {
            page_number: 1,
            kind: FormFieldKind::Checkbox,
            name: "KurumsalMi".into(),
            tooltip: "".into(),
            rect: [70.0, 650.0, 86.0, 666.0],
            default_value: "".into(),
            export_value: "Evet".into(),
            options: vec![],
            required: false,
            read_only: false,
            multiline: false,
            align: FormTextAlign::Left,
            font_family: "Liberation Sans".into(),
            font_size: 10.0,
        },
    )
    .unwrap();

    let f_vergi_no = create_form_field(
        &mut session,
        &registry,
        &CreateFormFieldRequest {
            page_number: 1,
            kind: FormFieldKind::Text,
            name: "VergiNo".into(),
            tooltip: "".into(),
            rect: [120.0, 646.0, 280.0, 668.0],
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

    // Hesaplama 1: Preset Çarpım (Adet * BirimFiyat -> 2 * 1.250,50 = 2.501,00)
    update_form_field(
        &mut session,
        &registry,
        &UpdateFormFieldRequest {
            widget_id: f_ara.widget_id,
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
                source_fields: vec!["Adet".into(), "BirimFiyat".into()],
                decimal_places: 2,
                turkish_format: true,
            }),
            validation: None,
            visibility_rule: None,
        },
    )
    .unwrap();

    // Hesaplama 2 (Zincir): Özel JS (%20 KDV dahil -> formatNumberTr(ara * 1.20, 2))
    update_form_field(
        &mut session,
        &registry,
        &UpdateFormFieldRequest {
            widget_id: f_genel.widget_id,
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
            calculation: Some(CalculationSpec::CustomJs {
                script: "var ara = this.getField(\"AraToplam\").value;\nevent.value = formatNumberTr(ara * 1.20, 2);".into(),
            }),
            validation: None,
            visibility_rule: None,
        },
    )
    .unwrap();

    // TCKN doğrulaması + Koşullu görünürlük
    assert!(validate_turkish_tc_kimlik("10000000146"));
    assert!(!validate_turkish_tc_kimlik("12345678901"));
    update_form_field(
        &mut session,
        &registry,
        &UpdateFormFieldRequest {
            widget_id: f_tckn.widget_id,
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
            calculation: None,
            validation: Some(ValidationSpec {
                format: FieldFormatKind::TurkishTcKimlik,
                min_number: None,
                max_number: None,
                pattern: None,
                custom_js: None,
                custom_error_tr: None,
            }),
            visibility_rule: None,
        },
    )
    .unwrap();

    let report = update_form_field(
        &mut session,
        &registry,
        &UpdateFormFieldRequest {
            widget_id: f_vergi_no.widget_id,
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
            calculation: None,
            validation: None,
            visibility_rule: Some(Some(VisibilityRule {
                trigger_field: "KurumsalMi".into(),
                op: VisibilityOp::Checked,
                target_value: "Evet".into(),
                action: VisibilityAction::ShowWhenMatched,
            })),
        },
    )
    .unwrap();

    let ara_field = report.fields.iter().find(|f| f.name == "AraToplam").unwrap();
    let genel_field = report.fields.iter().find(|f| f.name == "GenelToplam").unwrap();
    let vergi_field = report.fields.iter().find(|f| f.name == "VergiNo").unwrap();
    let tckn_val = report
        .validations
        .iter()
        .find(|v| v.field_name == "TCKN")
        .unwrap();

    assert_eq!(ara_field.value, "2.501,00");
    assert_eq!(genel_field.value, "3.001,20");
    assert!(vergi_field.hidden, "KurumsalMi işaretli değilken VergiNo gizli olmalı");
    assert!(!tckn_val.valid, "Geçersiz TCKN reddedilmeli");

    // Şimdi Adet = 3, KurumsalMi = Evet, TCKN = 10000000146
    set_form_field_value(&mut session, &registry, "Adet", "3").unwrap();
    set_form_field_value(&mut session, &registry, "KurumsalMi", "Evet").unwrap();
    let report2 = set_form_field_value(&mut session, &registry, "TCKN", "10000000146").unwrap();

    assert_eq!(
        report2.fields.iter().find(|f| f.name == "AraToplam").unwrap().value,
        "3.751,50"
    );
    assert_eq!(
        report2.fields.iter().find(|f| f.name == "GenelToplam").unwrap().value,
        "4.501,80"
    );
    assert!(
        !report2.fields.iter().find(|f| f.name == "VergiNo").unwrap().hidden,
        "KurumsalMi işaretlenince VergiNo görünür olmalı"
    );
    assert!(
        report2.validations.iter().find(|v| v.field_name == "TCKN").unwrap().valid
    );
    let _ = f_adet;
}

#[test]
fn test_fdf_xfdf_xml_csv_export_import_roundtrip_turkish() {
    let dir = test_temp_dir("roundtrip");
    let registry = FontRegistry::new();
    let mut session = PdfSession::create_blank(595.28, 841.89);

    create_form_field(
        &mut session,
        &registry,
        &CreateFormFieldRequest {
            page_number: 1,
            kind: FormFieldKind::Text,
            name: "Şehir_Adı".into(),
            tooltip: "".into(),
            rect: [60.0, 720.0, 260.0, 744.0],
            default_value: "Gümüşhane".into(),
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

    create_form_field(
        &mut session,
        &registry,
        &CreateFormFieldRequest {
            page_number: 1,
            kind: FormFieldKind::Text,
            name: "Açıklama".into(),
            tooltip: "".into(),
            rect: [60.0, 680.0, 320.0, 704.0],
            default_value: "Öğrenci bursu (1.250,00 TL) — İşlem tamamlandı".into(),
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

    create_form_field(
        &mut session,
        &registry,
        &CreateFormFieldRequest {
            page_number: 1,
            kind: FormFieldKind::Checkbox,
            name: "Onay_Kutusu".into(),
            tooltip: "".into(),
            rect: [60.0, 640.0, 76.0, 656.0],
            default_value: "Evet".into(),
            export_value: "Evet".into(),
            options: vec![],
            required: false,
            read_only: false,
            multiline: false,
            align: FormTextAlign::Left,
            font_family: "Liberation Sans".into(),
            font_size: 10.0,
        },
    )
    .unwrap();

    for (fmt, ext) in [
        (FormDataFormat::Xfdf, "xfdf"),
        (FormDataFormat::Fdf, "fdf"),
        (FormDataFormat::Xml, "xml"),
        (FormDataFormat::Csv, "csv"),
    ] {
        // Bilinen değerlere ayarla
        set_form_field_value(&mut session, &registry, "Şehir_Adı", "Gümüşhane").unwrap();
        set_form_field_value(
            &mut session,
            &registry,
            "Açıklama",
            "Öğrenci bursu (1.250,00 TL) — İşlem tamamlandı",
        )
        .unwrap();
        set_form_field_value(&mut session, &registry, "Onay_Kutusu", "Evet").unwrap();

        let out_file = dir.join(format!("veri.{ext}"));
        let exported_cnt = export_form_data(&session, fmt, &out_file).expect("dışa aktarılabilmeli");
        assert_eq!(exported_cnt, 3);

        // CSV dosyasının UTF-8 BOM ile başladığını doğrula
        if fmt == FormDataFormat::Csv {
            let raw = std::fs::read(&out_file).unwrap();
            assert!(raw.starts_with(&[0xEF, 0xBB, 0xBF]));
        }

        // Alanları temizle ve aynı dosyadan geri yükle
        clear_form_values(&mut session, &registry).unwrap();
        assert!(list_form_fields(&session.doc)
            .iter()
            .all(|f| f.value.is_empty()));

        let imp = import_form_data(&mut session, &registry, &out_file, None)
            .expect("içe aktarılabilmeli");
        assert_eq!(imp.format, fmt);
        assert_eq!(imp.fields_imported, 3);
        assert_eq!(imp.fields_unmatched, 0);

        let after = list_form_fields(&session.doc);
        assert_eq!(
            after.iter().find(|f| f.name == "Şehir_Adı").unwrap().value,
            "Gümüşhane"
        );
        assert_eq!(
            after.iter().find(|f| f.name == "Açıklama").unwrap().value,
            "Öğrenci bursu (1.250,00 TL) — İşlem tamamlandı"
        );
        assert_eq!(
            after.iter().find(|f| f.name == "Onay_Kutusu").unwrap().value,
            "Evet"
        );
    }

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn test_aggregate_multiple_filled_forms_to_xlsx_and_csv() {
    let dir = test_temp_dir("aggregate");
    let registry = FontRegistry::new();

    let mut form_paths = Vec::new();
    let samples = [
        ("basvuru_1.pdf", "Ayşe Çelik", "İstanbul", "1.450,75", "10000000146"),
        ("basvuru_2.pdf", "İsmail Öztürk", "Çanakkale", "2.890,50", "10000000146"),
    ];

    for (fname, ad, sehir, tutar, tckn) in samples {
        let mut s = PdfSession::create_blank(595.28, 841.89);
        for (nm, val, y) in [
            ("Adı_Soyadı", ad, 740.0),
            ("Şehir", sehir, 700.0),
            ("Tutar", tutar, 660.0),
            ("TCKN", tckn, 620.0),
        ] {
            create_form_field(
                &mut s,
                &registry,
                &CreateFormFieldRequest {
                    page_number: 1,
                    kind: FormFieldKind::Text,
                    name: nm.into(),
                    tooltip: "".into(),
                    rect: [60.0, y, 260.0, y + 22.0],
                    default_value: val.into(),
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
        }
        let p = dir.join(fname);
        save_document_atomic(&mut s.doc, &p).unwrap();
        form_paths.push(p);
    }

    // 1. Excel (.xlsx) çıktısı
    let xlsx_out = dir.join("toplu_sonuc.xlsx");
    let rep_xlsx = aggregate_forms_to_spreadsheet(
        &form_paths,
        &xlsx_out,
        &FormAggregateOptions::default(),
    )
    .expect("XLSX birleştirme başarılı olmalı");
    assert_eq!(rep_xlsx.files_processed, 2);
    assert_eq!(rep_xlsx.columns_count, 5); // Kaynak Dosya + 4 alan
    assert_eq!(rep_xlsx.rows_exported, 2);
    assert!(rep_xlsx.bytes_written > 0);

    let archive = ZipArchive::from_bytes(&std::fs::read(&xlsx_out).unwrap()).unwrap();
    let ss_xml = archive.get_utf8("xl/sharedStrings.xml").unwrap();
    let sheet_xml = archive.get_utf8("xl/worksheets/sheet1.xml").unwrap();
    assert!(ss_xml.contains("Ayşe Çelik"));
    assert!(ss_xml.contains("İsmail Öztürk"));
    assert!(ss_xml.contains("10000000146"), "11 haneli TCKN metin olarak korunmalı");
    assert!(sheet_xml.contains("<v>1450.75</v>"), "Türkçe sayı sayısal XLSX hücresine çevrilmeli");
    assert!(sheet_xml.contains("<v>2890.5</v>"));

    // 2. CSV (UTF-8 BOM + ';') çıktısı
    let csv_out = dir.join("toplu_sonuc.csv");
    let rep_csv = aggregate_forms_to_spreadsheet(
        &form_paths,
        &csv_out,
        &FormAggregateOptions {
            format: FormAggregateFormat::Csv,
            ..Default::default()
        },
    )
    .expect("CSV birleştirme başarılı olmalı");
    assert_eq!(rep_csv.rows_exported, 2);
    let csv_bytes = std::fs::read(&csv_out).unwrap();
    assert!(csv_bytes.starts_with(&[0xEF, 0xBB, 0xBF]));
    let csv_text = String::from_utf8(csv_bytes[3..].to_vec()).unwrap();
    assert!(csv_text.contains("Ayşe Çelik;İstanbul;1.450,75"));

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn test_sandbox_js_step_limit_and_error_safety() {
    let mut vals = HashMap::new();
    vals.insert("Fiyat".to_string(), "100".to_string());

    // Sonsuz döngü güvenlik testi
    let res = preview_js_script(
        "var i = 0; while (true) { i = i + 1; } event.value = i;",
        "Toplam",
        "",
        &vals,
    );
    assert!(!res.success, "Sonsuz döngü korumalı VM tarafından durdurulmalı");
    assert!(
        res.error_tr
            .as_deref()
            .unwrap_or("")
            .contains("adım sınırı"),
        "Türkçe adım sınırı uyarısı dönmeli: {res:?}"
    );

    // Kendi kendine sözdizimi/çalışma güvenliği testi
    let valid_res = preview_js_script(
        "var base = this.getField('Fiyat').value; event.value = formatNumberTr(base * 1.18, 2);",
        "Toplam",
        "",
        &vals,
    );
    assert!(valid_res.success);
    assert_eq!(valid_res.value_str, "118,00");

    // Doğrudan recalculate_and_validate_form çağrısı da hatasız çalışmalı
    let registry = FontRegistry::new();
    let mut session = PdfSession::create_blank(595.28, 841.89);
    let rep = recalculate_and_validate_form(&mut session, &registry).unwrap();
    assert!(rep.fields.is_empty());
}
