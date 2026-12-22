use std::io::Write;
use std::path::Path;

use flate2::write::ZlibEncoder;
use flate2::Compression;
use image::{ImageFormat, Rgba, RgbaImage};
use lopdf::content::{Content, Operation};
use lopdf::{Dictionary, Object, Stream};
use odak_core::{new_bookmark, read_bookmarks, save_document_atomic, write_bookmarks, PdfSession};
use odak_fonts::{
    collect_used_glyphs, embed_subset_font_in_tx, encode_shaped_line_to_tj, shape_text_tr,
    FontRegistry,
};
use odak_pages::{
    append_files_to_session, apply_bates_numbering, apply_bates_to_files, crop_pages,
    delete_pages, duplicate_pages, extract_pages_to_session, insert_blank_pages,
    insert_scanned_page, merge_files_to_session, remove_bates_numbering, reorder_pages,
    replace_pages_preserving_links, resize_pages, rotate_pages, split_document, BatesConfig,
    BatesPosition, CropSpec, MergeSourceInput, PageOrientation, PageRangeFilter, PagesError,
    SplitMode, StandardPageSize,
};
use odak_platform_win::{list_local_scanners, load_scanned_image_file};
use odak_render::{extract_all_pages_text, PdfRenderEngine};
use odak_tr_locale::SearchOptions;

fn stamp_turkish_line(
    session: &mut PdfSession,
    page_num: u32,
    text: &str,
    registry: &FontRegistry,
) {
    let page_id = session.page_object_id(page_num).unwrap();
    let resolved = registry
        .resolve_for_text("Liberation Sans", false, false, text)
        .unwrap();
    let shaped = shape_text_tr(&resolved.ttf_bytes, resolved.face_index, text, 14.0).unwrap();
    let used = collect_used_glyphs(std::slice::from_ref(&shaped));

    session
        .apply_mutation("Test metni yaz", |tx| {
            let handle =
                embed_subset_font_in_tx(tx, &resolved, &used, "FT1".to_string()).unwrap();

            let ops = vec![
                Operation::new("BT", vec![]),
                Operation::new("rg", vec![0.0.into(), 0.0.into(), 0.0.into()]),
                Operation::new("Tf", vec![Object::Name(b"FT1".to_vec()), 14.0.into()]),
                Operation::new(
                    "Tm",
                    vec![
                        1.into(),
                        0.into(),
                        0.into(),
                        1.into(),
                        72.0.into(),
                        720.0.into(),
                    ],
                ),
                Operation::new("TJ", vec![encode_shaped_line_to_tj(&shaped, &handle)]),
                Operation::new("ET", vec![]),
            ];
            let raw = (Content { operations: ops }).encode().unwrap();
            let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
            enc.write_all(&raw).unwrap();
            let comp = enc.finish().unwrap();

            let mut s_dict = Dictionary::new();
            s_dict.set("Filter", Object::Name(b"FlateDecode".to_vec()));
            let stream_id = tx.add_object(Stream::new(s_dict, comp));

            let mut font_dict = Dictionary::new();
            font_dict.set("FT1", Object::Reference(handle.font_obj_id));
            let mut res_dict = Dictionary::new();
            res_dict.set("Font", Object::Dictionary(font_dict));
            let res_id = tx.add_object(res_dict);

            let mut p_dict = tx.doc().get_dictionary(page_id).unwrap().clone();
            p_dict.set("Resources", Object::Reference(res_id));
            p_dict.set("Contents", Object::Reference(stream_id));
            tx.set_object(page_id, p_dict);
            Ok(())
        })
        .unwrap();
}

fn create_sample_pdf(path: &Path, page_texts: &[&str], registry: &FontRegistry) {
    let mut sess = PdfSession::create_blank_with_pages(page_texts.len(), 595.28, 841.89);
    for (idx, &txt) in page_texts.iter().enumerate() {
        stamp_turkish_line(&mut sess, idx as u32 + 1, txt, registry);
    }
    save_document_atomic(&mut sess.doc, path).unwrap();
}

#[test]
fn multi_format_merge_pdf_image_and_turkish_txt() {
    let tmp = tempfile::tempdir().unwrap();
    let reg = FontRegistry::new();

    let pdf_path = tmp.path().join("kaynak_istanbul.pdf");
    create_sample_pdf(&pdf_path, &["İstanbul Birinci Sayfa", "İzmir İkinci Sayfa"], &reg);

    let png_path = tmp.path().join("grafik.png");
    let mut img = RgbaImage::new(120, 80);
    for px in img.pixels_mut() {
        *px = Rgba([30, 120, 200, 255]);
    }
    img.save_with_format(&png_path, ImageFormat::Png).unwrap();

    let txt_path = tmp.path().join("turkce_not.txt");
    std::fs::write(
        &txt_path,
        "\u{FEFF}Türkçe test metni: çğıİöşü ÇĞIİÖŞÜ — Şişli ve Kadıköy raporları.",
    )
    .unwrap();

    let sources = vec![
        MergeSourceInput {
            path: pdf_path,
            bookmark_title: Some("Bölüm PDF".into()),
        },
        MergeSourceInput {
            path: png_path.clone(),
            bookmark_title: Some("Görsel Sayfası".into()),
        },
        MergeSourceInput {
            path: txt_path,
            bookmark_title: Some("Türkçe Not".into()),
        },
    ];

    let mut merged = merge_files_to_session(&sources, true, &reg).unwrap();
    assert_eq!(merged.page_count(), 4);

    let bms = read_bookmarks(&merged.doc);
    assert_eq!(bms.len(), 3);
    assert_eq!(bms[0].title, "Bölüm PDF");
    assert_eq!(bms[1].target_page, Some(3));
    assert_eq!(bms[2].target_page, Some(4));

    let hits = odak_render::search_document(
        &merged.doc,
        "şişli",
        &SearchOptions {
            case_sensitive: false,
            whole_word: true,
            use_regex: false,
            turkish_locale: true,
        },
    )
    .unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].page_number, 4);

    // Açık oturuma ekle + Geri Al
    let rep = append_files_to_session(
        &mut merged,
        &[MergeSourceInput {
            path: png_path,
            bookmark_title: None,
        }],
        Some(1),
        false,
        &reg,
    )
    .unwrap();
    assert_eq!(rep.total_pages, 5);
    assert_eq!(merged.page_count(), 5);
    merged.undo().unwrap();
    assert_eq!(merged.page_count(), 4);
}

#[test]
fn split_by_pages_size_bookmarks_and_custom_ranges() {
    let tmp = tempfile::tempdir().unwrap();
    let reg = FontRegistry::new();
    let src_path = tmp.path().join("cok_sayfali.pdf");
    create_sample_pdf(
        &src_path,
        &[
            "Sayfa 1: Başlangıç",
            "Sayfa 2: Ayrıntı",
            "Sayfa 3: Çözümleme",
            "Sayfa 4: Veri",
            "Sayfa 5: Sonuç",
        ],
        &reg,
    );

    let mut sess = PdfSession::open(&src_path).unwrap();
    let bms = vec![
        new_bookmark("1. Giriş", Some(1)),
        new_bookmark("2. Çözümleme", Some(3)),
        new_bookmark("3. Sonuç", Some(5)),
    ];
    write_bookmarks(&mut sess, &bms).unwrap();

    // 1. Sayfa sayısına göre böl (2'şer)
    let dir1 = tmp.path().join("split_pages");
    let rep1 = split_document(
        &sess.doc,
        &dir1,
        "dosya",
        &SplitMode::PagesPerFile { pages_per_file: 2 },
    )
    .unwrap();
    assert_eq!(rep1.files.len(), 3);
    assert_eq!(rep1.files[0].page_count, 2);
    assert_eq!(rep1.files[1].page_count, 2);
    assert_eq!(rep1.files[2].page_count, 1);

    // 2. Yer imlerine göre böl
    let dir2 = tmp.path().join("split_bm");
    let rep2 = split_document(&sess.doc, &dir2, "rapor", &SplitMode::ByTopLevelBookmarks).unwrap();
    assert_eq!(rep2.files.len(), 3);
    assert_eq!(rep2.files[0].start_page, 1);
    assert_eq!(rep2.files[0].end_page, 2);
    assert_eq!(rep2.files[1].start_page, 3);
    assert_eq!(rep2.files[1].end_page, 4);
    assert_eq!(rep2.files[2].start_page, 5);
    assert_eq!(rep2.files[2].end_page, 5);

    let chunk2 = PdfSession::open(Path::new(&rep2.files[1].path)).unwrap();
    let chunk2_bms = read_bookmarks(&chunk2.doc);
    assert_eq!(chunk2_bms[0].title, "2. Çözümleme");
    assert_eq!(chunk2_bms[0].target_page, Some(1));

    // 3. Hedef boyuta göre böl
    let dir3 = tmp.path().join("split_size");
    let rep3 = split_document(
        &sess.doc,
        &dir3,
        "boyut",
        &SplitMode::MaxBytes { max_bytes: 4000 },
    )
    .unwrap();
    let sum_pages: u32 = rep3.files.iter().map(|f| f.page_count).sum();
    assert_eq!(sum_pages, 5);

    // 4. Özel aralıklarla böl
    let dir4 = tmp.path().join("split_custom");
    let rep4 = split_document(
        &sess.doc,
        &dir4,
        "ozel",
        &SplitMode::CustomRanges {
            ranges: vec!["1-2, 5".into()],
        },
    )
    .unwrap();
    assert_eq!(rep4.files.len(), 1);
    assert_eq!(rep4.files[0].page_count, 3);
}

#[test]
fn organize_reorder_rotate_duplicate_delete_extract_and_undo() {
    let tmp = tempfile::tempdir().unwrap();
    let reg = FontRegistry::new();
    let src_path = tmp.path().join("duzenle.pdf");
    create_sample_pdf(
        &src_path,
        &["Birinci Sayfa", "İkinci Sayfa", "Üçüncü Sayfa"],
        &reg,
    );

    let mut sess = PdfSession::open(&src_path).unwrap();
    write_bookmarks(
        &mut sess,
        &[
            new_bookmark("Birinci Yer İmi", Some(1)),
            new_bookmark("İkinci Yer İmi", Some(2)),
        ],
    )
    .unwrap();

    // Yeniden sırala: [3, 1, 2] -> Birinci Sayfa 2. konuma gider, yer imi onun ID'sini izlemelidir
    reorder_pages(&mut sess, &[3, 1, 2]).unwrap();
    let texts = extract_all_pages_text(&sess.doc);
    assert!(texts[0].full_text.contains("Üçüncü Sayfa"));
    assert!(texts[1].full_text.contains("Birinci Sayfa"));
    let bms = read_bookmarks(&sess.doc);
    assert_eq!(bms[0].target_page, Some(2));
    sess.undo().unwrap();
    assert!(extract_all_pages_text(&sess.doc)[0]
        .full_text
        .contains("Birinci Sayfa"));

    // Döndürme
    rotate_pages(&mut sess, &[1, 3], 90).unwrap();
    assert_eq!(sess.page_geometry(1).unwrap().rotation, 90);
    rotate_pages(&mut sess, &[1], 180).unwrap();
    assert_eq!(sess.page_geometry(1).unwrap().rotation, 270);

    // Çoğaltma
    duplicate_pages(&mut sess, &[2]).unwrap();
    assert_eq!(sess.page_count(), 4);
    sess.undo().unwrap();
    assert_eq!(sess.page_count(), 3);

    // Silme + boş belge koruması
    assert!(matches!(
        delete_pages(&mut sess, &[1, 2, 3]),
        Err(PagesError::EmptyDocument)
    ));
    delete_pages(&mut sess, &[2]).unwrap();
    assert_eq!(sess.page_count(), 2);
    let surviving_bms = read_bookmarks(&sess.doc);
    assert_eq!(surviving_bms.len(), 1);
    sess.undo().unwrap();
    assert_eq!(sess.page_count(), 3);
    assert_eq!(read_bookmarks(&sess.doc).len(), 2);

    // Ayıklama
    let extracted = extract_pages_to_session(&sess.doc, &[2, 3]).unwrap();
    assert_eq!(extracted.page_count(), 2);
    let ext_texts = extract_all_pages_text(&extracted.doc);
    assert!(ext_texts[0].full_text.contains("İkinci Sayfa"));
    assert!(ext_texts[1].full_text.contains("Üçüncü Sayfa"));
}

#[test]
fn bookmark_and_link_preserving_in_place_page_replacement() {
    let tmp = tempfile::tempdir().unwrap();
    let reg = FontRegistry::new();

    let target_path = tmp.path().join("hedef.pdf");
    create_sample_pdf(
        &target_path,
        &[
            "Sayfa 1 Giriş",
            "Eski Sayfa 2 İçeriği",
            "Sayfa 3 Kapanış",
        ],
        &reg,
    );
    let mut sess = PdfSession::open(&target_path).unwrap();

    // İç içe Türkçe yer imi -> Sayfa 2
    let mut bm_parent = new_bookmark("Bölüm A", Some(2));
    bm_parent
        .children
        .push(new_bookmark("Alt Madde Ş", Some(2)));
    write_bookmarks(&mut sess, &[bm_parent]).unwrap();

    let p1_id = sess.page_object_id(1).unwrap();
    let p2_id = sess.page_object_id(2).unwrap();
    let p3_id = sess.page_object_id(3).unwrap();

    // Sayfa 1'den Sayfa 2'ye gelen köprü + Sayfa 2'den Sayfa 3'e giden köprü ekle
    sess.apply_mutation("Köprüleri ekle", |tx| {
        let mut l1 = Dictionary::new();
        l1.set("Type", Object::Name(b"Annot".to_vec()));
        l1.set("Subtype", Object::Name(b"Link".to_vec()));
        l1.set(
            "Rect",
            Object::Array(vec![50.into(), 50.into(), 150.into(), 70.into()]),
        );
        l1.set(
            "Dest",
            Object::Array(vec![Object::Reference(p2_id), Object::Name(b"Fit".to_vec())]),
        );
        let l1_id = tx.add_object(l1);
        let mut d1 = tx.doc().get_dictionary(p1_id).unwrap().clone();
        d1.set("Annots", Object::Array(vec![Object::Reference(l1_id)]));
        tx.set_object(p1_id, d1);

        let mut l2 = Dictionary::new();
        l2.set("Type", Object::Name(b"Annot".to_vec()));
        l2.set("Subtype", Object::Name(b"Link".to_vec()));
        l2.set(
            "Rect",
            Object::Array(vec![60.into(), 60.into(), 160.into(), 80.into()]),
        );
        l2.set(
            "Dest",
            Object::Array(vec![Object::Reference(p3_id), Object::Name(b"Fit".to_vec())]),
        );
        let l2_id = tx.add_object(l2);
        let mut d2 = tx.doc().get_dictionary(p2_id).unwrap().clone();
        d2.set("Annots", Object::Array(vec![Object::Reference(l2_id)]));
        tx.set_object(p2_id, d2);
        Ok(())
    })
    .unwrap();

    // Yeni değiştirilecek kaynak PDF
    let repl_path = tmp.path().join("yeni_sayfa2.pdf");
    create_sample_pdf(
        &repl_path,
        &["Yeni Değiştirilen Türkçe İçerik: Çağdaş İzmir"],
        &reg,
    );

    let replaced = replace_pages_preserving_links(&mut sess, 2, 2, &repl_path, 1).unwrap();
    assert_eq!(replaced, 1);

    // 1. Aynı ObjectId korunmuş olmalı
    assert_eq!(sess.page_object_id(2).unwrap(), p2_id);

    // 2. Yeni Türkçe metin görünmeli
    let texts = extract_all_pages_text(&sess.doc);
    assert!(texts[1].full_text.contains("Çağdaş İzmir"));

    // 3. Yer imleri ve giden/gelen /Link köprüleri hâlâ Sayfa 2'ye bağlanmalı
    let bms_after = read_bookmarks(&sess.doc);
    assert_eq!(bms_after[0].target_page, Some(2));
    assert_eq!(bms_after[0].children[0].target_page, Some(2));
    let p2_dict = sess.doc.get_dictionary(p2_id).unwrap();
    assert!(p2_dict.has(b"Annots"));

    // 4. Undo eski Sayfa 2'yi geri getirmeli
    sess.undo().unwrap();
    let texts_undo = extract_all_pages_text(&sess.doc);
    assert!(texts_undo[1].full_text.contains("Eski Sayfa 2"));
}

#[test]
fn insert_blank_pages_and_scanned_image_page() {
    let tmp = tempfile::tempdir().unwrap();
    let mut sess = PdfSession::create_blank(595.28, 841.89);

    insert_blank_pages(
        &mut sess,
        1,
        2,
        StandardPageSize::Letter,
        PageOrientation::Landscape,
    )
    .unwrap();
    assert_eq!(sess.page_count(), 3);
    let g2 = sess.page_geometry(2).unwrap();
    assert!((g2.width_pt - 792.0).abs() < 0.1);
    assert!((g2.height_pt - 612.0).abs() < 0.1);

    // Yerel taranmış görseli yükle + ekle
    let scan_png = tmp.path().join("taranan.png");
    let mut img = RgbaImage::new(300, 400);
    for px in img.pixels_mut() {
        *px = Rgba([240, 235, 220, 255]);
    }
    img.save_with_format(&scan_png, ImageFormat::Png).unwrap();

    // Tarayıcı listesi çağrısının çökmeden çalıştığını da doğrula
    let _scanners = list_local_scanners().unwrap();

    let scanned = load_scanned_image_file(&scan_png, 300).unwrap();
    insert_scanned_page(&mut sess, 1, &scanned).unwrap();
    assert_eq!(sess.page_count(), 4);

    // Çizim motoru taranmış sayfayı hatasız çizmeli
    let engine = PdfRenderEngine::default();
    let rendered = engine.render_thumbnail(&sess.to_bytes().unwrap(), 2, 160).unwrap();
    assert!(rendered.width > 0 && rendered.height > 0);
}

#[test]
fn crop_margins_and_uniform_resize_mixed_pages_scales_annots() {
    let mut sess = PdfSession::create_blank_with_pages(2, 595.28, 841.89);
    let p1_id = sess.page_object_id(1).unwrap();
    let p2_id = sess.page_object_id(2).unwrap();

    // Sayfa 1 = A3 Yatay + açıklama kutusu; Sayfa 2 = Letter Dikey
    sess.apply_mutation("Karışık boyutlar ve köprü ekle", |tx| {
        let mut annot = Dictionary::new();
        annot.set("Type", Object::Name(b"Annot".to_vec()));
        annot.set("Subtype", Object::Name(b"Link".to_vec()));
        annot.set(
            "Rect",
            Object::Array(vec![100.0.into(), 100.0.into(), 300.0.into(), 200.0.into()]),
        );
        let annot_id = tx.add_object(annot);

        let a3_box = Object::Array(vec![0.0.into(), 0.0.into(), 1190.55.into(), 841.89.into()]);
        let mut d1 = tx.doc().get_dictionary(p1_id).unwrap().clone();
        d1.set("MediaBox", a3_box.clone());
        d1.set("CropBox", a3_box);
        d1.set("Annots", Object::Array(vec![Object::Reference(annot_id)]));
        tx.set_object(p1_id, d1);

        let letter_box = Object::Array(vec![0.0.into(), 0.0.into(), 612.0.into(), 792.0.into()]);
        let mut d2 = tx.doc().get_dictionary(p2_id).unwrap().clone();
        d2.set("MediaBox", letter_box.clone());
        d2.set("CropBox", letter_box);
        tx.set_object(p2_id, d2);
        Ok(())
    })
    .unwrap();

    // Sayfa 2'yi kırp
    let cropped = crop_pages(
        &mut sess,
        &CropSpec::Margins {
            top_pt: 20.0,
            bottom_pt: 20.0,
            left_pt: 15.0,
            right_pt: 15.0,
        },
        &PageRangeFilter::Specific { pages: vec![2] },
        false,
    )
    .unwrap();
    assert_eq!(cropped, 1);
    let g2 = sess.page_geometry(2).unwrap();
    assert!((g2.crop_box[0] - 15.0).abs() < 0.01);
    assert!((g2.crop_box[2] - 597.0).abs() < 0.01);

    // Tüm sayfaları tekdüze A4 Dikey'e ölçekle
    let resized = resize_pages(
        &mut sess,
        StandardPageSize::A4,
        PageOrientation::Portrait,
        true,
        &PageRangeFilter::All,
    )
    .unwrap();
    assert_eq!(resized, 2);

    for p in 1..=2 {
        let g = sess.page_geometry(p).unwrap();
        assert!((g.width_pt - 595.28).abs() < 0.1);
        assert!((g.height_pt - 841.89).abs() < 0.1);
    }

    // Sayfa 1'deki açıklama dikdörtgeni A3->A4 oranı (0.5) ile ölçeklenmiş olmalı
    let ann_id = sess
        .doc
        .get_dictionary(p1_id)
        .unwrap()
        .get(b"Annots")
        .unwrap()
        .as_array()
        .unwrap()[0]
        .as_reference()
        .unwrap();
    let new_rect = sess
        .doc
        .get_dictionary(ann_id)
        .unwrap()
        .get(b"Rect")
        .unwrap()
        .as_array()
        .unwrap();
    let rx0 = new_rect[0].as_float().unwrap();
    assert!(rx0 > 40.0 && rx0 < 60.0);
}

#[test]
fn single_and_multi_doc_bates_numbering_and_remove() {
    let tmp = tempfile::tempdir().unwrap();
    let reg = FontRegistry::new();

    let mut sess = PdfSession::create_blank_with_pages(2, 595.28, 841.89);
    let cfg = BatesConfig {
        prefix: "DOSYA-İST-".into(),
        suffix: "-ŞUB".into(),
        digits: 6,
        start_number: 1,
        position: BatesPosition::BottomRight,
        ..BatesConfig::default()
    };

    let res = apply_bates_numbering(&mut sess, &cfg, &reg).unwrap();
    assert_eq!(res.pages_stamped, 2);
    assert_eq!(res.first_label.as_deref(), Some("DOSYA-İST-000001-ŞUB"));
    assert_eq!(res.last_label.as_deref(), Some("DOSYA-İST-000002-ŞUB"));
    assert_eq!(res.next_number, 3);

    let texts = extract_all_pages_text(&sess.doc);
    assert!(texts[0].full_text.contains("DOSYA-İST-000001-ŞUB"));
    assert!(texts[1].full_text.contains("DOSYA-İST-000002-ŞUB"));

    let removed = remove_bates_numbering(&mut sess).unwrap();
    assert_eq!(removed, 2);
    assert!(!extract_all_pages_text(&sess.doc)[0]
        .full_text
        .contains("DOSYA-İST-000001-ŞUB"));
    sess.undo().unwrap();
    assert!(extract_all_pages_text(&sess.doc)[0]
        .full_text
        .contains("DOSYA-İST-000001-ŞUB"));

    // Çoklu PDF ardışık Bates
    let f1 = tmp.path().join("dosya1.pdf");
    let f2 = tmp.path().join("dosya2.pdf");
    create_sample_pdf(&f1, &["A1", "A2"], &reg);
    create_sample_pdf(&f2, &["B1", "B2", "B3"], &reg);

    let out_dir = tmp.path().join("bates_cikti");
    let batch = apply_bates_to_files(&[f1, f2], &out_dir, &cfg, &reg).unwrap();
    assert_eq!(batch.total_pages_stamped, 5);
    assert_eq!(batch.next_number, 6);
    assert_eq!(
        batch.files[0].last_label.as_deref(),
        Some("DOSYA-İST-000002-ŞUB")
    );
    assert_eq!(
        batch.files[1].first_label.as_deref(),
        Some("DOSYA-İST-000003-ŞUB")
    );
    assert_eq!(
        batch.files[1].last_label.as_deref(),
        Some("DOSYA-İST-000005-ŞUB")
    );
}
