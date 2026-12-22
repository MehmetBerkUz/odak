use std::path::{Path, PathBuf};

use lopdf::content::Operation;
use lopdf::{Dictionary, Object, ObjectId};
use odak_core::{pdf_text_object, save_document_atomic, PdfSession};
use odak_fonts::{
    collect_used_glyphs, embed_subset_font_in_tx, encode_shaped_line_to_tj, shape_text_tr,
    FontRegistry,
};
use odak_tr_locale::normalize_nfc;
use serde::{Deserialize, Serialize};

use crate::cloner::{
    decode_page_ops_in_tx, fresh_font_name, register_font_in_page_resources, strip_odak_artifact,
    write_page_ops_in_tx,
};
use crate::crop_resize::PageRangeFilter;
use crate::error::PagesError;

/// Bates numarası yerleşim konumu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[derive(Default)]
pub enum BatesPosition {
    TopLeft,
    TopCenter,
    TopRight,
    BottomLeft,
    BottomCenter,
    #[default]
    BottomRight,
}


/// Tek veya çoklu PDF belgesi için Bates numaralandırma yapılandırması.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BatesConfig {
    pub prefix: String,
    pub suffix: String,
    pub digits: u8,
    pub start_number: u64,
    pub position: BatesPosition,
    pub font_family: String,
    pub font_size: f32,
    pub color_rgb: [f32; 3],
    pub margin_x_pt: f32,
    pub margin_y_pt: f32,
    pub page_range: PageRangeFilter,
}

impl Default for BatesConfig {
    fn default() -> Self {
        Self {
            prefix: "BELGE-".to_string(),
            suffix: String::new(),
            digits: 6,
            start_number: 1,
            position: BatesPosition::BottomRight,
            font_family: "Liberation Sans".to_string(),
            font_size: 10.0,
            color_rgb: [0.12, 0.16, 0.24],
            margin_x_pt: 36.0,
            margin_y_pt: 24.0,
            page_range: PageRangeFilter::All,
        }
    }
}

/// Tek belgeye Bates numaralandırma sonucu.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatesApplyResult {
    pub pages_stamped: u32,
    pub first_label: Option<String>,
    pub last_label: Option<String>,
    pub next_number: u64,
}

/// Çoklu belge Bates işleminde her çıktı dosyasının özeti.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatesFileEntry {
    pub input_path: String,
    pub output_path: String,
    pub pages_stamped: u32,
    pub first_label: Option<String>,
    pub last_label: Option<String>,
}

/// Birden fazla belgede kesintisiz ardışık Bates numaralandırma sonucu.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatesBatchReport {
    pub files: Vec<BatesFileEntry>,
    pub total_pages_stamped: u32,
    pub next_number: u64,
}

/// Verilen sayı için Türkçe NFC korumalı biçimlendirilmiş Bates etiketini üretir.
pub fn format_bates_label(cfg: &BatesConfig, number: u64) -> String {
    let width = (cfg.digits as usize).clamp(1, 12);
    normalize_nfc(&format!("{}{:0width$}{}", cfg.prefix, number, cfg.suffix))
}

/// Açık belgenin seçili sayfalarına alt-kümelenmiş Türkçe/Unicode yazıtipiyle Bates numarası işler.
pub fn apply_bates_numbering(
    session: &mut PdfSession,
    cfg: &BatesConfig,
    registry: &FontRegistry,
) -> Result<BatesApplyResult, PagesError> {
    let geoms = session.all_page_geometries();
    let mut targets: Vec<(ObjectId, [f32; 4], String)> = Vec::new();
    let mut current_num = cfg.start_number;
    let mut combined_chars = String::new();
    let mut first_label: Option<String> = None;
    let mut last_label: Option<String> = None;

    for g in &geoms {
        if !cfg.page_range.matches(g.page_number) {
            continue;
        }
        let label = format_bates_label(cfg, current_num);
        if first_label.is_none() {
            first_label = Some(label.clone());
        }
        last_label = Some(label.clone());
        combined_chars.push_str(&label);
        targets.push((session.page_object_id(g.page_number)?, g.crop_box, label));
        current_num = current_num.saturating_add(1);
    }

    if targets.is_empty() {
        return Ok(BatesApplyResult {
            pages_stamped: 0,
            first_label: None,
            last_label: None,
            next_number: cfg.start_number,
        });
    }

    let font_size = cfg.font_size.clamp(6.0, 48.0);
    let resolved = registry.resolve_for_text(&cfg.font_family, false, false, &combined_chars)?;

    session.apply_mutation_with::<_, _, PagesError>("Bates numaralandırma uygula", |tx| {
        for (pid, crop_box, label) in &targets {
            let mut ops = strip_odak_artifact(&decode_page_ops_in_tx(tx, *pid)?, "Bates");
            let shaped =
                shape_text_tr(&resolved.ttf_bytes, resolved.face_index, label, font_size)?;
            let used = collect_used_glyphs(std::slice::from_ref(&shaped));

            let fname = fresh_font_name(tx, *pid)?;
            let handle = embed_subset_font_in_tx(tx, &resolved, &used, fname)?;
            register_font_in_page_resources(
                tx,
                *pid,
                &handle.resource_name,
                handle.font_obj_id,
            )?;

            let mx = cfg.margin_x_pt.max(8.0);
            let my = cfg.margin_y_pt.max(8.0);
            let x_left = crop_box[0].min(crop_box[2]) + mx;
            let x_right = crop_box[0].max(crop_box[2]) - mx;
            let x_mid = (crop_box[0] + crop_box[2]) * 0.5;
            let y_top = crop_box[1].max(crop_box[3]) - my;
            let y_bot = crop_box[1].min(crop_box[3]) + my;

            let (x, y) = match cfg.position {
                BatesPosition::TopLeft => (x_left, y_top),
                BatesPosition::TopCenter => (x_mid - shaped.width_pt * 0.5, y_top),
                BatesPosition::TopRight => (x_right - shaped.width_pt, y_top),
                BatesPosition::BottomLeft => (x_left, y_bot),
                BatesPosition::BottomCenter => (x_mid - shaped.width_pt * 0.5, y_bot),
                BatesPosition::BottomRight => (x_right - shaped.width_pt, y_bot),
            };

            let mut props = Dictionary::new();
            props.set("Type", Object::Name(b"Pagination".to_vec()));
            props.set("Subtype", Object::Name(b"Bates".to_vec()));
            props.set("OdakTag", pdf_text_object("Bates"));

            ops.push(Operation::new(
                "BDC",
                vec![Object::Name(b"Artifact".to_vec()), Object::Dictionary(props)],
            ));
            ops.push(Operation::new("q", vec![]));
            ops.push(Operation::new("BT", vec![]));
            ops.push(Operation::new(
                "rg",
                vec![
                    Object::Real(cfg.color_rgb[0] as f64),
                    Object::Real(cfg.color_rgb[1] as f64),
                    Object::Real(cfg.color_rgb[2] as f64),
                ],
            ));
            ops.push(Operation::new(
                "Tf",
                vec![
                    Object::Name(handle.resource_name.as_bytes().to_vec()),
                    Object::Real(font_size as f64),
                ],
            ));
            ops.push(Operation::new(
                "Tm",
                vec![
                    1.into(),
                    0.into(),
                    0.into(),
                    1.into(),
                    Object::Real(x as f64),
                    Object::Real(y as f64),
                ],
            ));
            ops.push(Operation::new(
                "TJ",
                vec![encode_shaped_line_to_tj(&shaped, &handle)],
            ));
            ops.push(Operation::new("ET", vec![]));
            ops.push(Operation::new("Q", vec![]));
            ops.push(Operation::new("EMC", vec![]));

            write_page_ops_in_tx(tx, *pid, &ops)?;
        }
        Ok(())
    })?;

    Ok(BatesApplyResult {
        pages_stamped: targets.len() as u32,
        first_label,
        last_label,
        next_number: current_num,
    })
}

/// Belgede OdakPDF tarafından eklenmiş tüm Bates numaralarını kaldırır.
pub fn remove_bates_numbering(session: &mut PdfSession) -> Result<u32, PagesError> {
    let page_ids: Vec<ObjectId> = session.doc.get_pages().into_values().collect();
    let cleaned_count = session.apply_mutation_with::<_, _, PagesError>(
        "Bates numaralarını kaldır",
        |tx| {
            let mut count = 0u32;
            for pid in page_ids {
                let ops = decode_page_ops_in_tx(tx, pid)?;
                let cleaned = strip_odak_artifact(&ops, "Bates");
                if cleaned.len() != ops.len() {
                    write_page_ops_in_tx(tx, pid, &cleaned)?;
                    count += 1;
                }
            }
            Ok(count)
        },
    )?;
    Ok(cleaned_count)
}

/// Birden fazla yerel PDF dosyasına ardışık Bates numarası uygulayıp belirtilen çıktı klasörüne kaydeder.
pub fn apply_bates_to_files(
    input_paths: &[PathBuf],
    output_dir: &Path,
    cfg: &BatesConfig,
    registry: &FontRegistry,
) -> Result<BatesBatchReport, PagesError> {
    if input_paths.is_empty() {
        return Err(PagesError::Message(
            "Bates numaralandırma için en az bir PDF dosyası seçin.".into(),
        ));
    }
    std::fs::create_dir_all(output_dir)?;

    let mut running_cfg = cfg.clone();
    let mut files = Vec::with_capacity(input_paths.len());
    let mut total_pages_stamped = 0u32;

    for in_path in input_paths {
        let mut session = PdfSession::open(in_path)?;
        let res = apply_bates_numbering(&mut session, &running_cfg, registry)?;
        running_cfg.start_number = res.next_number;
        total_pages_stamped += res.pages_stamped;

        let stem = in_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("belge");
        let out_path = output_dir.join(format!("{stem}_bates.pdf"));
        let rep = save_document_atomic(&mut session.doc, &out_path)?;

        files.push(BatesFileEntry {
            input_path: in_path.to_string_lossy().into_owned(),
            output_path: rep.path.to_string_lossy().into_owned(),
            pages_stamped: res.pages_stamped,
            first_label: res.first_label,
            last_label: res.last_label,
        });
    }

    Ok(BatesBatchReport {
        files,
        total_pages_stamped,
        next_number: running_cfg.start_number,
    })
}
