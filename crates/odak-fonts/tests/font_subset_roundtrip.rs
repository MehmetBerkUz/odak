use lopdf::content::{Content, Operation};
use lopdf::{Dictionary, Object, Stream};
use odak_core::PdfSession;
use odak_fonts::{
    collect_used_glyphs, embed_subset_font_in_tx, encode_shaped_line_to_tj, wrap_paragraph_tr,
    FontRegistry,
};
use odak_render::{extract_page_text, PdfRenderEngine, TileRequest};

#[test]
fn embedded_turkish_subset_font_roundtrip_and_render() {
    let registry = FontRegistry::new();
    let sample = "İstanbul Şişli Öğrenci Belgesi — Çağdaş Işık (çÇğĞıİöÖşŞüÜ)";

    let resolved = registry
        .resolve_for_text("Arial", false, false, sample)
        .expect("Türkçe karakter destekli yazıtipi çözümlenemedi");
    assert!(resolved.ttf_bytes.len() > 50_000);

    let lines = wrap_paragraph_tr(&resolved.ttf_bytes, resolved.face_index, sample, 14.0, 420.0)
        .expect("HarfBuzz TRK satır kırma başarısız");
    assert!(!lines.is_empty());

    let used = collect_used_glyphs(&lines);
    let mut session = PdfSession::create_blank(595.28, 841.89);
    let page1_id = session.page_object_id(1).unwrap();

    let mut embedded_stream_size = 0usize;
    session
        .apply_mutation("Alt-kümelenmiş Türkçe metin ekle", |tx| {
            let handle =
                embed_subset_font_in_tx(tx, &resolved, &used, "F_ODAK1".to_string()).unwrap();

            // FontFile2 akış boyutunu kontrol et
            let cid_ref = tx
                .get_object(handle.font_obj_id)?
                .as_dict()
                .unwrap()
                .get(b"DescendantFonts")
                .unwrap()
                .as_array()
                .unwrap()[0]
                .as_reference()
                .unwrap();
            let fd_ref = tx
                .get_object(cid_ref)?
                .as_dict()
                .unwrap()
                .get(b"FontDescriptor")
                .unwrap()
                .as_reference()
                .unwrap();
            let ff2_ref = tx
                .get_object(fd_ref)?
                .as_dict()
                .unwrap()
                .get(b"FontFile2")
                .unwrap()
                .as_reference()
                .unwrap();
            if let Object::Stream(s) = tx.get_object(ff2_ref)? {
                embedded_stream_size = s.content.len();
            }

            let mut fonts = Dictionary::new();
            fonts.set("F_ODAK1", Object::Reference(handle.font_obj_id));
            let mut res = Dictionary::new();
            res.set("Font", Object::Dictionary(fonts));
            let res_id = tx.add_object(res);

            let mut ops = vec![
                Operation::new("BT", vec![]),
                Operation::new("Tf", vec![Object::Name(b"F_ODAK1".to_vec()), 14.into()]),
                Operation::new("Td", vec![50.into(), 760.into()]),
            ];
            for (idx, line) in lines.iter().enumerate() {
                if idx > 0 {
                    ops.push(Operation::new("Td", vec![0.into(), (-18).into()]));
                }
                ops.push(Operation::new(
                    "TJ",
                    vec![encode_shaped_line_to_tj(line, &handle)],
                ));
            }
            ops.push(Operation::new("ET", vec![]));

            let content_bytes = (Content { operations: ops }).encode().unwrap();
            let content_id = tx.add_object(Stream::new(Dictionary::new(), content_bytes));
            let page_dict = tx.get_object_mut(page1_id)?.as_dict_mut().unwrap();
            page_dict.set("Resources", Object::Reference(res_id));
            page_dict.set("Contents", Object::Reference(content_id));
            Ok(())
        })
        .unwrap();

    // Alt-kümelenmiş yazıtipi orijinal tam TTF'ten çok daha küçük olmalı
    assert!(
        embedded_stream_size > 500 && embedded_stream_size < resolved.ttf_bytes.len() / 5,
        "Alt-küme boyutu beklenenden büyük: {embedded_stream_size} vs {}",
        resolved.ttf_bytes.len()
    );

    // Hayro ile çizildiğinde mürekkep pikselleri (beyaz olmayan pikseller) görünmeli
    let bytes = session.to_bytes().unwrap();
    let engine = PdfRenderEngine::default();
    let img = engine
        .render_page(
            &bytes,
            &TileRequest {
                page_number: 1,
                dpi: 96.0,
                clip_px: None,
            },
        )
        .unwrap();
    let ink_pixels = img
        .rgba
        .as_chunks::<4>().0.iter()
        .filter(|px| px[0] < 240 || px[1] < 240 || px[2] < 240)
        .count();
    assert!(ink_pixels > 200, "Gömülü Türkçe metin çizilemedi (ink={ink_pixels})");

    // Metin çıkarımı tüm Türkçe karakterleri kayıpsız geri vermeli
    let extracted = extract_page_text(&session.doc, 1).unwrap();
    let compact_extracted: String = extracted
        .full_text
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    assert_eq!(compact_extracted, sample);
}
