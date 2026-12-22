use std::collections::BTreeMap;

use lopdf::content::{Content, Operation};
use lopdf::{Dictionary, Object, Stream};
use odak_core::{create_ocg_layer, set_layer_visibility, DocumentMetadata, PdfSession};
use odak_render::{
    build_ocg_filtered_pdf_bytes, extract_page_text, extract_reflow_blocks, index_local_folder,
    search_document, PdfRenderEngine, ReflowBlockKind, TileRequest,
};
use odak_tr_locale::{FolderIndex, SearchOptions};

/// Gerçek font kodlamaları (WinAnsi + Türkçe /Differences ve Type0 /ToUnicode CMap),
/// vektör dikdörtgenleri ve OCG katmanı içeren çok sayfalı test PDF'i üretir.
fn build_rich_turkish_test_pdf() -> (PdfSession, (u32, u16)) {
    let mut session = PdfSession::create_blank_with_pages(2, 595.28, 841.89);
    let red_layer_id = create_ocg_layer(&mut session, "Kırmızı Uyarı Katmanı", true).unwrap();

    let p1_id = session.page_object_id(1).unwrap();
    let p2_id = session.page_object_id(2).unwrap();

    session
        .apply_mutation("Test içeriği oluştur", |tx| {
            // Font 1: WinAnsi + Türkçe /Differences (dotlessi, Idotaccent, gbreve, Gbreve, scedilla, Scedilla)
            // Kodlar: 0x80=Idotaccent(İ), 0x81=dotlessi(ı), 0x82=scedilla(ş), 0x83=Scedilla(Ş), 0x84=gbreve(ğ)
            let mut enc_dict = Dictionary::new();
            enc_dict.set("Type", Object::Name(b"Encoding".to_vec()));
            enc_dict.set("BaseEncoding", Object::Name(b"WinAnsiEncoding".to_vec()));
            enc_dict.set(
                "Differences",
                Object::Array(vec![
                    Object::Integer(0x80),
                    Object::Name(b"Idotaccent".to_vec()),
                    Object::Name(b"dotlessi".to_vec()),
                    Object::Name(b"scedilla".to_vec()),
                    Object::Name(b"Scedilla".to_vec()),
                    Object::Name(b"gbreve".to_vec()),
                ]),
            );
            let enc_id = tx.add_object(enc_dict);

            let mut f1_dict = Dictionary::new();
            f1_dict.set("Type", Object::Name(b"Font".to_vec()));
            f1_dict.set("Subtype", Object::Name(b"Type1".to_vec()));
            f1_dict.set("BaseFont", Object::Name(b"Helvetica-Bold".to_vec()));
            f1_dict.set("Encoding", Object::Reference(enc_id));
            let f1_id = tx.add_object(f1_dict);

            // Font 2: /ToUnicode CMap ile Türkçe 2-bayt kodlu yazıtipi
            // <0001> -> I (0049), <0002> -> ş (015F), <0003> -> ı (0131), <0004> -> k (006B),
            // <0005> -> Ö (00D6), <0006> -> l (006C), <0007> -> ç (00E7), <0008> -> ü (00FC), <0009> -> m (006D), <000A> -> ' ' (0020)
            let cmap_text = b"/CIDInit /ProcSet findresource begin
12 dict begin
begincmap
/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def
/CMapName /Adobe-Identity-UCS def
/CMapType 2 def
1 begincodespacerange
<0000> <FFFF>
endcodespacerange
10 beginbfchar
<0001> <0049>
<0002> <015F>
<0003> <0131>
<0004> <006B>
<0005> <00D6>
<0006> <006C>
<0007> <00E7>
<0008> <00FC>
<0009> <006D>
<000A> <0020>
endbfchar
endcmap
CMapName currentdict /CMap defineresource pop
end";
            let cmap_id = tx.add_object(Stream::new(Dictionary::new(), cmap_text.to_vec()));

            let mut cid_font = Dictionary::new();
            cid_font.set("Type", Object::Name(b"Font".to_vec()));
            cid_font.set("Subtype", Object::Name(b"CIDFontType2".to_vec()));
            cid_font.set("BaseFont", Object::Name(b"LiberationSans-Regular".to_vec()));
            cid_font.set("DW", Object::Integer(550));
            let cid_font_id = tx.add_object(cid_font);

            let mut f2_dict = Dictionary::new();
            f2_dict.set("Type", Object::Name(b"Font".to_vec()));
            f2_dict.set("Subtype", Object::Name(b"Type0".to_vec()));
            f2_dict.set("BaseFont", Object::Name(b"LiberationSans-Regular".to_vec()));
            f2_dict.set("Encoding", Object::Name(b"Identity-H".to_vec()));
            f2_dict.set(
                "DescendantFonts",
                Object::Array(vec![Object::Reference(cid_font_id)]),
            );
            f2_dict.set("ToUnicode", Object::Reference(cmap_id));
            let f2_id = tx.add_object(f2_dict);

            let mut fonts = Dictionary::new();
            fonts.set("F1", Object::Reference(f1_id));
            fonts.set("F2", Object::Reference(f2_id));

            let mut props = Dictionary::new();
            props.set("OC_RED", Object::Reference(red_layer_id));

            let mut res1 = Dictionary::new();
            res1.set("Font", Object::Dictionary(fonts.clone()));
            res1.set("Properties", Object::Dictionary(props));
            let res1_id = tx.add_object(res1);

            // Sayfa 1: Mavi arka kutu + OCG içinde kırmızı kutu + Türkçe başlık (/Differences) + Türkçe paragraf (/ToUnicode)
            // "\x80STANBUL \x83i\x82li" == "İSTANBUL Şişli"
            let f1_bytes = vec![
                0x80, b'S', b'T', b'A', b'N', b'B', b'U', b'L', b' ', 0x83, b'i', 0x82, b'l', b'i',
            ];
            // "Işık Ölçüm" == <0001 0002 0003 0004 000A 0005 0006 0007 0008 0009>
            let f2_bytes = vec![
                0x00, 0x01, 0x00, 0x02, 0x00, 0x03, 0x00, 0x04, 0x00, 0x0A, 0x00, 0x05, 0x00, 0x06,
                0x00, 0x07, 0x00, 0x08, 0x00, 0x09,
            ];

            let ops1 = vec![
                // Mavi kutu (her zaman görünür)
                Operation::new("rg", vec![0.1.into(), 0.3.into(), 0.85.into()]),
                Operation::new(
                    "re",
                    vec![40.into(), 700.into(), 120.into(), 60.into()],
                ),
                Operation::new("f", vec![]),
                // Kırmızı çubuk (OC_RED katmanında)
                Operation::new(
                    "BDC",
                    vec![
                        Object::Name(b"OC".to_vec()),
                        Object::Name(b"OC_RED".to_vec()),
                    ],
                ),
                Operation::new("rg", vec![0.95.into(), 0.1.into(), 0.1.into()]),
                Operation::new(
                    "re",
                    vec![200.into(), 600.into(), 180.into(), 80.into()],
                ),
                Operation::new("f", vec![]),
                Operation::new("EMC", vec![]),
                // Başlık ve paragraf metni
                Operation::new("BT", vec![]),
                Operation::new("Tf", vec![Object::Name(b"F1".to_vec()), 22.into()]),
                Operation::new("Td", vec![50.into(), 760.into()]),
                Operation::new(
                    "Tj",
                    vec![Object::String(f1_bytes, lopdf::StringFormat::Literal)],
                ),
                Operation::new("Tf", vec![Object::Name(b"F2".to_vec()), 12.into()]),
                Operation::new("Td", vec![0.into(), (-40).into()]),
                Operation::new(
                    "Tj",
                    vec![Object::String(
                        f2_bytes,
                        lopdf::StringFormat::Hexadecimal,
                    )],
                ),
                Operation::new("ET", vec![]),
            ];

            let s1_bytes = (Content { operations: ops1 }).encode().unwrap();
            let s1_id = tx.add_object(Stream::new(Dictionary::new(), s1_bytes));
            let p1_dict = tx.get_object_mut(p1_id)?.as_dict_mut().unwrap();
            p1_dict.set("Resources", Object::Reference(res1_id));
            p1_dict.set("Contents", Object::Reference(s1_id));

            // Sayfa 2: Basit metin
            let mut res2 = Dictionary::new();
            res2.set("Font", Object::Dictionary(fonts));
            let res2_id = tx.add_object(res2);

            let f1_p2 = vec![0x84, b'a', b'n', b' ', b'A', b'n', b'k', b'a', b'r', b'a']; // "ğan Ankara"
            let ops2 = vec![
                Operation::new("BT", vec![]),
                Operation::new("Tf", vec![Object::Name(b"F1".to_vec()), 12.into()]),
                Operation::new("Td", vec![50.into(), 750.into()]),
                Operation::new(
                    "Tj",
                    vec![Object::String(f1_p2, lopdf::StringFormat::Literal)],
                ),
                Operation::new("ET", vec![]),
            ];
            let s2_bytes = (Content { operations: ops2 }).encode().unwrap();
            let s2_id = tx.add_object(Stream::new(Dictionary::new(), s2_bytes));
            let p2_dict = tx.get_object_mut(p2_id)?.as_dict_mut().unwrap();
            p2_dict.set("Resources", Object::Reference(res2_id));
            p2_dict.set("Contents", Object::Reference(s2_id));

            Ok(())
        })
        .unwrap();

    (session, red_layer_id)
}

fn count_red_pixels(rgba: &[u8]) -> usize {
    rgba.as_chunks::<4>().0.iter()
        .filter(|px| px[0] > 180 && px[1] < 80 && px[2] < 80)
        .count()
}

#[test]
fn render_page_tile_crop_and_ocg_visibility_toggle() {
    let (mut session, red_layer_id) = build_rich_turkish_test_pdf();
    let engine = PdfRenderEngine::default();

    // 1. Tam sayfa çizimi (kırmızı OCG katmanı açıkken kırmızı pikseller bulunmalı)
    let visible_bytes = build_ocg_filtered_pdf_bytes(&session.doc).unwrap();
    let full_img = engine
        .render_page(
            &visible_bytes,
            &TileRequest {
                page_number: 1,
                dpi: 72.0,
                clip_px: None,
            },
        )
        .unwrap();
    assert!(full_img.width >= 590 && full_img.height >= 840);
    let red_visible_count = count_red_pixels(&full_img.rgba);
    assert!(
        red_visible_count > 5000,
        "Kırmızı katman görünürken kırmızı piksel sayısı yeterli değil: {red_visible_count}"
    );

    // 2. Karo (clip_px) çizimi tam sayfanın ilgili piksel bölgesiyle örtüşmeli
    let clip = [190u32, 150u32, 200u32, 120u32];
    let tile_img = engine
        .render_page(
            &visible_bytes,
            &TileRequest {
                page_number: 1,
                dpi: 72.0,
                clip_px: Some(clip),
            },
        )
        .unwrap();
    assert_eq!(tile_img.width, 200);
    assert_eq!(tile_img.height, 120);
    let tile_red = count_red_pixels(&tile_img.rgba);
    assert!(
        tile_red > 5000,
        "Kırpılan karo kırmızı OCG kutusunu içermeli (red={tile_red})"
    );
    // Karo pikselleri tam sayfa çiziminin ilgili dilimiyle birebir eşleşmeli
    for row in 0..tile_img.height {
        let full_start = (((clip[1] + row) * full_img.width + clip[0]) * 4) as usize;
        let tile_start = (row * tile_img.width * 4) as usize;
        let row_bytes = (tile_img.width * 4) as usize;
        assert_eq!(
            &tile_img.rgba[tile_start..tile_start + row_bytes],
            &full_img.rgba[full_start..full_start + row_bytes],
            "Karo satır {row} tam sayfa piksel dilimiyle birebir eşleşmedi"
        );
    }
    let png = tile_img.to_png_bytes().unwrap();
    assert_eq!(&png[0..8], b"\x89PNG\r\n\x1a\n");

    // 3. OCG katmanı gizlendiğinde kırmızı piksel sayısı 0 olmalı ve önbellek sürümle yenilenmeli
    let png_before = engine
        .render_page_png_cached(
            &session.id,
            session.revision,
            &session.doc,
            &TileRequest {
                page_number: 1,
                dpi: 72.0,
                clip_px: None,
            },
        )
        .unwrap();

    set_layer_visibility(&mut session, red_layer_id, false).unwrap();
    let hidden_bytes = build_ocg_filtered_pdf_bytes(&session.doc).unwrap();
    let hidden_img = engine
        .render_page(
            &hidden_bytes,
            &TileRequest {
                page_number: 1,
                dpi: 72.0,
                clip_px: None,
            },
        )
        .unwrap();
    assert_eq!(
        count_red_pixels(&hidden_img.rgba),
        0,
        "OCG katmanı gizlendikten sonra kırmızı pikseller tamamen kaybolmalı"
    );

    let png_after = engine
        .render_page_png_cached(
            &session.id,
            session.revision,
            &session.doc,
            &TileRequest {
                page_number: 1,
                dpi: 72.0,
                clip_px: None,
            },
        )
        .unwrap();
    assert_ne!(png_before, png_after);

    // 4. Küçük resim üretimi
    let thumb = engine.render_thumbnail(&visible_bytes, 1, 140).unwrap();
    assert!((thumb.width as i32 - 140).abs() <= 2);
}

#[test]
fn turkish_text_extraction_bbox_search_and_reflow() {
    let (session, _) = build_rich_turkish_test_pdf();

    let p1 = extract_page_text(&session.doc, 1).unwrap();
    assert!(
        p1.full_text.contains("İSTANBUL Şişli"),
        "Beklenen /Differences Türkçe metni bulunamadı: {:?}",
        p1.full_text
    );
    assert!(
        p1.full_text.contains("Işık Ölçüm"),
        "Beklenen /ToUnicode CMap Türkçe metni bulunamadı: {:?}",
        p1.full_text
    );

    // Türkçe büyük/küçük harf duyarlı arama: "istanbul" -> "İSTANBUL", "ışık" -> "Işık"
    let hits_ist = search_document(
        &session.doc,
        "istanbul",
        &SearchOptions {
            case_sensitive: false,
            whole_word: true,
            use_regex: false,
            turkish_locale: true,
        },
    )
    .unwrap();
    assert_eq!(hits_ist.len(), 1);
    assert_eq!(hits_ist[0].page_number, 1);
    assert_eq!(hits_ist[0].matched_text, "İSTANBUL");
    assert!(!hits_ist[0].rects.is_empty());
    let r = hits_ist[0].rects[0];
    assert!(r[2] > r[0] && r[3] > r[1]);

    // "işık" arama sözcüğü "Işık" ile EŞLEŞMEMELİ (i != ı)
    let hits_wrong_i = search_document(&session.doc, "işık", &SearchOptions::default()).unwrap();
    assert!(hits_wrong_i.is_empty());

    let hits_right_i = search_document(&session.doc, "IŞIK", &SearchOptions::default()).unwrap();
    assert_eq!(hits_right_i.len(), 1);
    assert_eq!(hits_right_i[0].matched_text, "Işık");

    // Reflow blokları başlık (Heading1) ve paragraf (Paragraph) olarak ayrışmalı
    let reflow = extract_reflow_blocks(&session.doc, Some((1, 2)));
    assert!(reflow
        .iter()
        .any(|b| b.kind == ReflowBlockKind::Heading1 && b.text.contains("İSTANBUL")));
    assert!(reflow
        .iter()
        .any(|b| b.kind == ReflowBlockKind::Paragraph && b.text.contains("Işık Ölçüm")));
}

#[test]
fn local_folder_indexing_incremental_and_turkish_search() {
    let dir = std::env::temp_dir().join(format!("odak_idx_test_{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(dir.join("alt_klasor")).unwrap();

    let (mut s1, _) = build_rich_turkish_test_pdf();
    s1.set_metadata(DocumentMetadata {
        title: "Şişli Işık Raporu".into(),
        author: "Çağdaş".into(),
        ..Default::default()
    })
    .unwrap();
    let pdf1 = dir.join("rapor_1.pdf");
    s1.save_as(&pdf1).unwrap();

    let (mut s2, _) = build_rich_turkish_test_pdf();
    s2.set_metadata(DocumentMetadata {
        title: "Ankara İkinci Belge".into(),
        ..Default::default()
    })
    .unwrap();
    let pdf2 = dir.join("alt_klasor").join("rapor_2.pdf");
    s2.save_as(&pdf2).unwrap();

    let mut index = FolderIndex::open_in_memory().unwrap();
    let report1 = index_local_folder(&mut index, &dir).unwrap();
    assert_eq!(report1.scanned_files, 2);
    assert_eq!(report1.indexed_files, 2);
    assert_eq!(report1.skipped_unchanged, 0);

    // İkinci taramada değişmeyen dosyalar atlanmalı
    let report2 = index_local_folder(&mut index, &dir).unwrap();
    assert_eq!(report2.indexed_files, 0);
    assert_eq!(report2.skipped_unchanged, 2);

    let hits = index
        .search(
            "ölçüm",
            &SearchOptions {
                case_sensitive: false,
                whole_word: true,
                use_regex: false,
                turkish_locale: true,
            },
            50,
        )
        .unwrap();
    assert_eq!(hits.len(), 2);
    let titles: BTreeMap<_, _> = hits.iter().map(|h| (h.title.clone(), h.page_number)).collect();
    assert!(titles.contains_key("Şişli Işık Raporu"));

    let _ = std::fs::remove_dir_all(&dir);
}
