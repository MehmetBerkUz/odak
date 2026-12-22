use std::collections::BTreeMap;
use std::path::PathBuf;

use lopdf::{Dictionary, Object};
use odak_core::{
    create_ocg_layer, decode_pdf_text_string, encode_pdf_text_string, merge_layers, new_bookmark,
    read_bookmarks, read_ocg_layers, set_layer_locked, set_layer_visibility, write_bookmarks,
    BookmarkDestType, DocumentMetadata, PdfSession,
};

#[test]
fn cargo_lock_has_zero_network_client_crates() {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let workspace_root = manifest_dir.parent().unwrap().parent().unwrap();
    let cargo_bin = env!("CARGO");

    let forbidden_packages = [
        "reqwest ",
        "hyper ",
        "ureq ",
        "surf ",
        "isahc ",
        "tokio-tungstenite ",
        "tauri-plugin-http ",
        "tauri-plugin-updater ",
    ];

    for args in [
        vec!["tree", "--workspace", "--locked"],
        vec![
            "tree",
            "--workspace",
            "--locked",
            "--target",
            "x86_64-pc-windows-msvc",
        ],
    ] {
        let output = std::process::Command::new(cargo_bin)
            .args(&args)
            .current_dir(workspace_root)
            .output()
            .expect("cargo tree komutu çalıştırılamadı");
        assert!(
            output.status.success(),
            "cargo {:?} başarısız: {}",
            args,
            String::from_utf8_lossy(&output.stderr)
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        for pkg in forbidden_packages {
            assert!(
                !stdout.contains(pkg),
                "Çevrimdışı güvenlik duvarı ihlali ({args:?}): '{pkg}' bağımlılığı masaüstü hedefinde bulundu!"
            );
        }
    }
}

#[test]
fn utf16be_and_pdfdocencoding_turkish_strings() {
    let turkish = "Çağdaş Şehir İstanbul — Işık Ölçümü (çÇğĞıİöÖşŞüÜ)";
    let encoded = encode_pdf_text_string(turkish);
    assert_eq!(&encoded[0..2], &[0xFE, 0xFF]);
    let decoded = decode_pdf_text_string(&encoded);
    assert_eq!(decoded, turkish);

    // Pure ASCII stays compact ASCII without BOM
    let ascii = "OdakPDF English 123";
    assert_eq!(encode_pdf_text_string(ascii), ascii.as_bytes());
    assert_eq!(decode_pdf_text_string(ascii.as_bytes()), ascii);

    // PDFDocEncoding dotlessi (0x9A) and Euro (0xA0)
    let doc_enc = [b'I', 0x9A, b' ', 0xA0];
    assert_eq!(decode_pdf_text_string(&doc_enc), "Iı €");
}

#[test]
fn large_500_page_pdf_memmap_and_atomic_save() {
    let dir = std::env::temp_dir().join(format!("odak_core_test_{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let pdf_path = dir.join("buyuk_belge_500.pdf");

    let mut session = PdfSession::create_blank_with_pages(500, 595.28, 841.89);
    assert_eq!(session.page_count(), 500);

    let meta = DocumentMetadata {
        title: "500 Sayfalık İstanbul Arşivi".into(),
        author: "Mehmet Berk".into(),
        subject: "Mimari Ölçümler — ÇĞİÖŞÜ".into(),
        keywords: "odak, arşiv, ışık".into(),
        creator: "OdakPDF".into(),
        producer: "OdakPDF Çekirdek".into(),
        creation_date: String::new(),
        mod_date: String::new(),
    };
    session.set_metadata(meta.clone()).unwrap();

    let report = session.save_as(&pdf_path).unwrap();
    assert_eq!(report.page_count, 500);
    assert!(report.bytes_written > 10_000);

    // Temp files must be cleaned up
    for entry in std::fs::read_dir(&dir).unwrap() {
        let name = entry.unwrap().file_name().to_string_lossy().into_owned();
        assert!(!name.ends_with(".odak-tmp"), "Artık geçici dosya kaldı: {name}");
    }

    // Reopen via memmap2
    let reopened = PdfSession::open(&pdf_path).unwrap();
    assert_eq!(reopened.page_count(), 500);
    let loaded_meta = reopened.metadata();
    assert_eq!(loaded_meta.title, meta.title);
    assert_eq!(loaded_meta.author, meta.author);
    assert_eq!(loaded_meta.subject, meta.subject);
    assert!((reopened.page_geometry(500).unwrap().width_pt - 595.28).abs() < 0.05);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn nested_turkish_bookmarks_and_undo_redo_roundtrip() {
    let dir = std::env::temp_dir().join(format!("odak_bm_test_{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let pdf_path = dir.join("yer_imleri.pdf");

    let mut session = PdfSession::create_blank_with_pages(5, 595.28, 841.89);

    let mut child = new_bookmark("Alt Bölüm: Şişli Işık Ölçümleri", Some(3));
    child.dest_type = BookmarkDestType::FitH;
    child.dest_top = Some(720.0);
    child.italic = true;

    let mut root1 = new_bookmark("1. Bölüm: İstanbul Genel Bakış", Some(1));
    root1.bold = true;
    root1.color_rgb = Some([0.1, 0.3, 0.7]);
    root1.children.push(child);

    let mut root2 = new_bookmark("2. Bölüm: Çanakkale & İzmir", Some(4));
    root2.dest_type = BookmarkDestType::XYZ;
    root2.dest_top = Some(500.0);
    root2.dest_zoom = Some(1.5);
    root2.expanded = false;
    root2.children.push(new_bookmark("Gizli Alt Başlık", Some(5)));

    write_bookmarks(&mut session, &[root1.clone(), root2.clone()]).unwrap();
    assert!(session.can_undo());

    let loaded_before_save = read_bookmarks(&session.doc);
    assert_eq!(loaded_before_save.len(), 2);
    assert_eq!(loaded_before_save[0].title, "1. Bölüm: İstanbul Genel Bakış");
    assert_eq!(loaded_before_save[0].children[0].target_page, Some(3));
    assert!(!loaded_before_save[1].expanded);

    // Undo clears bookmarks, Redo restores them
    session.undo().unwrap();
    assert!(read_bookmarks(&session.doc).is_empty());
    session.redo().unwrap();
    assert_eq!(read_bookmarks(&session.doc).len(), 2);

    session.save_as(&pdf_path).unwrap();
    let reopened = PdfSession::open(&pdf_path).unwrap();
    let reloaded = read_bookmarks(&reopened.doc);
    assert_eq!(reloaded.len(), 2);
    assert_eq!(reloaded[0].title, root1.title);
    assert!(reloaded[0].bold);
    assert_eq!(reloaded[0].children[0].title, "Alt Bölüm: Şişli Işık Ölçümleri");
    assert_eq!(reloaded[0].children[0].dest_type, BookmarkDestType::FitH);
    assert_eq!(reloaded[1].dest_type, BookmarkDestType::XYZ);
    assert_eq!(reloaded[1].dest_zoom, Some(1.5));
    assert!(!reloaded[1].expanded);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ocg_layers_visibility_lock_merge_and_undo() {
    let mut session = PdfSession::create_blank_with_pages(2, 595.28, 841.89);

    let l_wall = create_ocg_layer(&mut session, "Mimari Duvarlar", true).unwrap();
    let l_elec = create_ocg_layer(&mut session, "Elektrik Tesisatı (Şehir)", true).unwrap();
    let l_note = create_ocg_layer(&mut session, "İnşaat Notları", false).unwrap();

    // Wire page 1 /Resources /Properties to OCGs
    let page1_id = session.page_object_id(1).unwrap();
    session
        .apply_mutation("Sayfa katman kaynaklarını bağla", |tx| {
            let mut props = Dictionary::new();
            props.set("OC1", Object::Reference(l_wall));
            props.set("OC2", Object::Reference(l_elec));
            props.set("OC3", Object::Reference(l_note));
            let props_id = tx.add_object(props);

            let res_id = tx
                .get_object(page1_id)?
                .as_dict()
                .ok()
                .and_then(|d| d.get(b"Resources").ok())
                .and_then(|o| o.as_reference().ok())
                .unwrap();
            let res_dict = tx.get_object_mut(res_id)?.as_dict_mut().unwrap();
            res_dict.set("Properties", Object::Reference(props_id));
            Ok(())
        })
        .unwrap();

    set_layer_visibility(&mut session, l_elec, false).unwrap();
    set_layer_locked(&mut session, l_wall, true).unwrap();

    let layers = read_ocg_layers(&session.doc);
    let by_name: BTreeMap<String, _> = layers.into_iter().map(|l| (l.name.clone(), l)).collect();
    assert!(by_name["Mimari Duvarlar"].visible);
    assert!(by_name["Mimari Duvarlar"].locked);
    assert!(!by_name["Elektrik Tesisatı (Şehir)"].visible);
    assert!(!by_name["İnşaat Notları"].visible);

    // Merge l_elec and l_note into l_wall
    merge_layers(&mut session, &[l_elec, l_note], l_wall).unwrap();
    let after_merge = read_ocg_layers(&session.doc);
    assert_eq!(after_merge.len(), 1);
    assert_eq!(after_merge[0].object_id, l_wall);

    // Verify page 1 Properties now remap OC2 and OC3 to l_wall
    let res_id = session
        .doc
        .get_dictionary(page1_id)
        .unwrap()
        .get(b"Resources")
        .unwrap()
        .as_reference()
        .unwrap();
    let props_id = session
        .doc
        .get_dictionary(res_id)
        .unwrap()
        .get(b"Properties")
        .unwrap()
        .as_reference()
        .unwrap();
    let props_dict = session.doc.get_dictionary(props_id).unwrap();
    assert_eq!(props_dict.get(b"OC1").unwrap().as_reference().unwrap(), l_wall);
    assert_eq!(props_dict.get(b"OC2").unwrap().as_reference().unwrap(), l_wall);
    assert_eq!(props_dict.get(b"OC3").unwrap().as_reference().unwrap(), l_wall);

    // Undo merge restores all 3 layers and original Properties refs!
    session.undo().unwrap();
    let restored = read_ocg_layers(&session.doc);
    assert_eq!(restored.len(), 3);
    let props_dict_after_undo = session.doc.get_dictionary(props_id).unwrap();
    assert_eq!(
        props_dict_after_undo.get(b"OC2").unwrap().as_reference().unwrap(),
        l_elec
    );
}
