use chrono::Local;
use lopdf::content::Operation;
use lopdf::{Dictionary, Object, ObjectId};
use odak_core::{pdf_text_object, DocumentTransaction, PdfSession};
use odak_fonts::{
    collect_used_glyphs, embed_subset_font_in_tx, encode_shaped_line_to_tj, shape_text_tr,
    FontRegistry,
};
use odak_tr_locale::{format_date_tr, normalize_nfc, to_roman};
use serde::{Deserialize, Serialize};

use crate::error::EditError;
use crate::object_edit::embed_image_xobject_in_tx;
use crate::text_edit::{
    add_resource_to_page_tx, decode_page_ops_in_tx, fresh_font_name,
    register_font_in_page_resources, write_page_ops_in_tx,
};

/// Toplu işlem uygulanacak sayfa aralığı.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[derive(Default)]
pub enum PageRangeSpec {
    #[default]
    All,
    Even,
    Odd,
    Range { start: u32, end: u32 },
}


impl PageRangeSpec {
    pub fn matches(&self, page_num: u32) -> bool {
        match *self {
            Self::All => true,
            Self::Even => page_num.is_multiple_of(2),
            Self::Odd => page_num % 2 == 1,
            Self::Range { start, end } => page_num >= start && page_num <= end,
        }
    }
}

/// Üstbilgi, altbilgi ve sayfa numaraları yapılandırması.
/// Desteklenen şablon makroları: `{sayfa}`, `{toplam}`, `{sayfa_romen}`, `{sayfa_romen_kucuk}`,
/// `{tarih}`, `{saat}`, `{baslik}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HeaderFooterConfig {
    pub top_left: String,
    pub top_center: String,
    pub top_right: String,
    pub bottom_left: String,
    pub bottom_center: String,
    pub bottom_right: String,
    pub font_family: String,
    pub font_size: f32,
    pub color_rgb: [f32; 3],
    pub margin_top_pt: f32,
    pub margin_bottom_pt: f32,
    pub margin_x_pt: f32,
    pub page_range: PageRangeSpec,
    pub start_page_number: u32,
}

impl Default for HeaderFooterConfig {
    fn default() -> Self {
        Self {
            top_left: String::new(),
            top_center: String::new(),
            top_right: String::new(),
            bottom_left: String::new(),
            bottom_center: "Sayfa {sayfa} / {toplam}".to_string(),
            bottom_right: "{tarih}".to_string(),
            font_family: "Liberation Sans".to_string(),
            font_size: 10.0,
            color_rgb: [0.35, 0.4, 0.48],
            margin_top_pt: 28.0,
            margin_bottom_pt: 28.0,
            margin_x_pt: 42.0,
            page_range: PageRangeSpec::All,
            start_page_number: 1,
        }
    }
}

/// Filigran katman yerleşimi.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WatermarkLayer {
    BehindContent,
    InFrontOfContent,
}

/// Filigran içeriği (metin veya görsel).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum WatermarkContent {
    Text {
        text: String,
        font_family: String,
        font_size: f32,
        color_rgb: [f32; 3],
    },
    Image {
        image_bytes: Vec<u8>,
        scale: f32,
    },
}

/// Sayfa filigranı yapılandırması.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WatermarkConfig {
    pub content: WatermarkContent,
    pub opacity: f32,
    pub angle_deg: f32,
    pub layer: WatermarkLayer,
    pub page_range: PageRangeSpec,
}

/// Sayfa arka planı içeriği.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum BackgroundContent {
    SolidColor { color_rgb: [f32; 3] },
    Image { image_bytes: Vec<u8>, opacity: f32 },
}

/// Sayfa arka planı yapılandırması.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BackgroundConfig {
    pub content: BackgroundContent,
    pub page_range: PageRangeSpec,
}

/// Belirtilen sayfa aralığına üstbilgi/altbilgi/sayfa numarası uygular (öncekileri temizleyerek).
pub fn apply_headers_footers(
    session: &mut PdfSession,
    cfg: &HeaderFooterConfig,
    registry: &FontRegistry,
) -> Result<(), EditError> {
    let total_pages = session.page_count();
    let doc_title = session.metadata().title;
    let now = Local::now();
    let date_tr = format_date_tr(now.date_naive());
    let time_tr = now.format("%H:%M").to_string();

    type RenderedHeaderPage = (u32, ObjectId, [f32; 4], Vec<(HeaderAnchor, String)>);
    let geoms = session.all_page_geometries();
    let mut rendered_pages: Vec<RenderedHeaderPage> = Vec::new();
    let mut combined_chars = String::new();

    for geom in &geoms {
        if !cfg.page_range.matches(geom.page_number) {
            continue;
        }
        let disp_num = cfg.start_page_number + geom.page_number - 1;
        let expand = |tpl: &str| -> String {
            normalize_nfc(
                &tpl.replace("{sayfa}", &disp_num.to_string())
                    .replace("{toplam}", &total_pages.to_string())
                    .replace("{sayfa_romen}", &to_roman(disp_num, true))
                    .replace("{sayfa_romen_kucuk}", &to_roman(disp_num, false))
                    .replace("{tarih}", &date_tr)
                    .replace("{saat}", &time_tr)
                    .replace("{baslik}", &doc_title),
            )
        };

        let items = vec![
            (HeaderAnchor::TopLeft, expand(&cfg.top_left)),
            (HeaderAnchor::TopCenter, expand(&cfg.top_center)),
            (HeaderAnchor::TopRight, expand(&cfg.top_right)),
            (HeaderAnchor::BottomLeft, expand(&cfg.bottom_left)),
            (HeaderAnchor::BottomCenter, expand(&cfg.bottom_center)),
            (HeaderAnchor::BottomRight, expand(&cfg.bottom_right)),
        ];
        for (_, txt) in &items {
            combined_chars.push_str(txt);
        }
        let pid = session.page_object_id(geom.page_number)?;
        rendered_pages.push((geom.page_number, pid, geom.crop_box, items));
    }

    if combined_chars.trim().is_empty() {
        return remove_headers_footers(session);
    }

    let resolved = registry.resolve_for_text(&cfg.font_family, false, false, &combined_chars)?;

    session.apply_mutation_with::<_, _, EditError>("Üstbilgi ve altbilgi uygula", |tx| {
        for (_, page_id, crop_box, items) in &rendered_pages {
            let mut ops = strip_odak_artifact(&decode_page_ops_in_tx(tx, *page_id)?, "HeaderFooter");

            let mut shaped_items = Vec::new();
            let mut shaped_lines = Vec::new();
            for (anchor, text) in items {
                if text.trim().is_empty() {
                    continue;
                }
                let line = shape_text_tr(&resolved.ttf_bytes, resolved.face_index, text, cfg.font_size)?;
                shaped_lines.push(line.clone());
                shaped_items.push((*anchor, line));
            }

            if !shaped_items.is_empty() {
                let used = collect_used_glyphs(&shaped_lines);
                let fname = fresh_font_name(tx, *page_id)?;
                let handle =
                    embed_subset_font_in_tx(tx, &resolved, &used, fname)?;
                register_font_in_page_resources(
                    tx,
                    *page_id,
                    &handle.resource_name,
                    handle.font_obj_id,
                )?;

                let mut props = Dictionary::new();
                props.set("Type", Object::Name(b"Pagination".to_vec()));
                props.set("OdakTag", pdf_text_object("HeaderFooter"));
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
                        Object::Real(cfg.font_size as f64),
                    ],
                ));

                let x_left = crop_box[0] + cfg.margin_x_pt;
                let x_right = crop_box[2] - cfg.margin_x_pt;
                let x_mid = (crop_box[0] + crop_box[2]) * 0.5;
                let y_top = crop_box[3] - cfg.margin_top_pt;
                let y_bot = crop_box[1] + cfg.margin_bottom_pt;

                for (anchor, line) in &shaped_items {
                    let (x, y) = match anchor {
                        HeaderAnchor::TopLeft => (x_left, y_top),
                        HeaderAnchor::TopCenter => (x_mid - line.width_pt * 0.5, y_top),
                        HeaderAnchor::TopRight => (x_right - line.width_pt, y_top),
                        HeaderAnchor::BottomLeft => (x_left, y_bot),
                        HeaderAnchor::BottomCenter => (x_mid - line.width_pt * 0.5, y_bot),
                        HeaderAnchor::BottomRight => (x_right - line.width_pt, y_bot),
                    };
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
                        vec![encode_shaped_line_to_tj(line, &handle)],
                    ));
                }

                ops.push(Operation::new("ET", vec![]));
                ops.push(Operation::new("Q", vec![]));
                ops.push(Operation::new("EMC", vec![]));
            }

            write_page_ops_in_tx(tx, *page_id, &ops)?;
        }
        Ok(())
    })?;

    Ok(())
}

/// Tüm sayfalardan OdakPDF tarafından eklenmiş üstbilgi/altbilgileri kaldırır.
pub fn remove_headers_footers(session: &mut PdfSession) -> Result<(), EditError> {
    remove_artifact_across_pages(session, "HeaderFooter", "Üstbilgi ve altbilgileri kaldır")
}

/// Belirtilen sayfalara metin veya görsel filigranı (opaklık, açı, ön/arka katman) uygular.
pub fn apply_watermark(
    session: &mut PdfSession,
    cfg: &WatermarkConfig,
    registry: &FontRegistry,
) -> Result<(), EditError> {
    let geoms = session.all_page_geometries();
    let opacity = cfg.opacity.clamp(0.05, 1.0);
    let rad = cfg.angle_deg.to_radians();
    let cos_a = rad.cos();
    let sin_a = rad.sin();

    let mut page_targets = Vec::new();
    for g in &geoms {
        if cfg.page_range.matches(g.page_number) {
            page_targets.push((session.page_object_id(g.page_number)?, g.crop_box));
        }
    }

    match &cfg.content {
        WatermarkContent::Text {
            text,
            font_family,
            font_size,
            color_rgb,
        } => {
            let nfc = normalize_nfc(text);
            let resolved = registry.resolve_for_text(font_family, true, false, &nfc)?;
            let shaped =
                shape_text_tr(&resolved.ttf_bytes, resolved.face_index, &nfc, *font_size)?;
            let used = collect_used_glyphs(std::slice::from_ref(&shaped));

            session.apply_mutation_with::<_, _, EditError>("Metin filigranı uygula", |tx| {
                for (page_id, crop_box) in &page_targets {
                    let mut ops =
                        strip_odak_artifact(&decode_page_ops_in_tx(tx, *page_id)?, "Watermark");

                    let fname = fresh_font_name(tx, *page_id)?;
                    let handle = embed_subset_font_in_tx(
                        tx,
                        &resolved,
                        &used,
                        fname,
                    )?;
                    register_font_in_page_resources(
                        tx,
                        *page_id,
                        &handle.resource_name,
                        handle.font_obj_id,
                    )?;
                    let gs_name = add_opacity_gs(tx, *page_id, opacity)?;

                    let cx = (crop_box[0] + crop_box[2]) * 0.5;
                    let cy = (crop_box[1] + crop_box[3]) * 0.5;
                    let ascent_pt = (handle.ascent_1000 as f32 / 1000.0) * *font_size;
                    let dx = -shaped.width_pt * 0.5;
                    let dy = -ascent_pt * 0.35;
                    let tx_x = cx + dx * cos_a - dy * sin_a;
                    let tx_y = cy + dx * sin_a + dy * cos_a;

                    let mut props = Dictionary::new();
                    props.set("Type", Object::Name(b"Background".to_vec()));
                    props.set("OdakTag", pdf_text_object("Watermark"));

                    let mut wm_ops = vec![
                        Operation::new(
                            "BDC",
                            vec![Object::Name(b"Artifact".to_vec()), Object::Dictionary(props)],
                        ),
                        Operation::new("q", vec![]),
                        Operation::new("gs", vec![Object::Name(gs_name.into_bytes())]),
                        Operation::new("BT", vec![]),
                        Operation::new(
                            "rg",
                            vec![
                                Object::Real(color_rgb[0] as f64),
                                Object::Real(color_rgb[1] as f64),
                                Object::Real(color_rgb[2] as f64),
                            ],
                        ),
                        Operation::new(
                            "Tf",
                            vec![
                                Object::Name(handle.resource_name.as_bytes().to_vec()),
                                Object::Real(*font_size as f64),
                            ],
                        ),
                        Operation::new(
                            "Tm",
                            vec![
                                Object::Real(cos_a as f64),
                                Object::Real(sin_a as f64),
                                Object::Real(-sin_a as f64),
                                Object::Real(cos_a as f64),
                                Object::Real(tx_x as f64),
                                Object::Real(tx_y as f64),
                            ],
                        ),
                        Operation::new("TJ", vec![encode_shaped_line_to_tj(&shaped, &handle)]),
                        Operation::new("ET", vec![]),
                        Operation::new("Q", vec![]),
                        Operation::new("EMC", vec![]),
                    ];

                    match cfg.layer {
                        WatermarkLayer::BehindContent => {
                            wm_ops.extend(ops);
                            ops = wm_ops;
                        }
                        WatermarkLayer::InFrontOfContent => {
                            ops.extend(wm_ops);
                        }
                    }
                    write_page_ops_in_tx(tx, *page_id, &ops)?;
                }
                Ok(())
            })?;
        }
        WatermarkContent::Image { image_bytes, scale } => {
            let dyn_img = image::load_from_memory(image_bytes)
                .map_err(|e| EditError::ImageError(format!("Filigran görseli okunamadı: {e}")))?;
            let (iw, ih) = (dyn_img.width() as f32, dyn_img.height() as f32);

            session.apply_mutation_with::<_, _, EditError>("Görsel filigranı uygula", |tx| {
                for (page_id, crop_box) in &page_targets {
                    let mut ops =
                        strip_odak_artifact(&decode_page_ops_in_tx(tx, *page_id)?, "Watermark");
                    let img_id = embed_image_xobject_in_tx(tx, &dyn_img)
                        .map_err(|e| odak_core::CoreError::PdfParse(e.to_string()))?;
                    let im_name = add_resource_to_page_tx(
                        tx,
                        *page_id,
                        b"XObject",
                        "ImWM",
                        Object::Reference(img_id),
                    )?;
                    let gs_name = add_opacity_gs(tx, *page_id, opacity)?;

                    let page_w = crop_box[2] - crop_box[0];
                    let base_w = (page_w * 0.5 * scale.clamp(0.1, 2.0)).max(20.0);
                    let base_h = base_w * (ih / iw.max(1.0));
                    let cx = (crop_box[0] + crop_box[2]) * 0.5;
                    let cy = (crop_box[1] + crop_box[3]) * 0.5;

                    let m = [
                        base_w * cos_a,
                        base_w * sin_a,
                        -base_h * sin_a,
                        base_h * cos_a,
                        cx - (base_w * 0.5 * cos_a - base_h * 0.5 * sin_a),
                        cy - (base_w * 0.5 * sin_a + base_h * 0.5 * cos_a),
                    ];

                    let mut props = Dictionary::new();
                    props.set("Type", Object::Name(b"Background".to_vec()));
                    props.set("OdakTag", pdf_text_object("Watermark"));

                    let mut wm_ops = vec![
                        Operation::new(
                            "BDC",
                            vec![Object::Name(b"Artifact".to_vec()), Object::Dictionary(props)],
                        ),
                        Operation::new("q", vec![]),
                        Operation::new("gs", vec![Object::Name(gs_name.into_bytes())]),
                        Operation::new(
                            "cm",
                            m.iter().map(|&v| Object::Real(v as f64)).collect(),
                        ),
                        Operation::new("Do", vec![Object::Name(im_name.into_bytes())]),
                        Operation::new("Q", vec![]),
                        Operation::new("EMC", vec![]),
                    ];
                    match cfg.layer {
                        WatermarkLayer::BehindContent => {
                            wm_ops.extend(ops);
                            ops = wm_ops;
                        }
                        WatermarkLayer::InFrontOfContent => {
                            ops.extend(wm_ops);
                        }
                    }
                    write_page_ops_in_tx(tx, *page_id, &ops)?;
                }
                Ok(())
            })?;
        }
    }

    Ok(())
}

/// Sayfalardaki filigranları kaldırır.
pub fn remove_watermarks(session: &mut PdfSession) -> Result<(), EditError> {
    remove_artifact_across_pages(session, "Watermark", "Filigranları kaldır")
}

/// Sayfa içeriğinin arkasına düz renk veya görsel arka plan uygular.
pub fn apply_background(
    session: &mut PdfSession,
    cfg: &BackgroundConfig,
) -> Result<(), EditError> {
    let geoms = session.all_page_geometries();
    let mut page_targets = Vec::new();
    for g in &geoms {
        if cfg.page_range.matches(g.page_number) {
            page_targets.push((session.page_object_id(g.page_number)?, g.media_box));
        }
    }

    match &cfg.content {
        BackgroundContent::SolidColor { color_rgb } => {
            session.apply_mutation_with::<_, _, EditError>("Sayfa arka plan rengi uygula", |tx| {
                for (page_id, media_box) in &page_targets {
                    let ops =
                        strip_odak_artifact(&decode_page_ops_in_tx(tx, *page_id)?, "Background");
                    let mut props = Dictionary::new();
                    props.set("Type", Object::Name(b"Background".to_vec()));
                    props.set("OdakTag", pdf_text_object("Background"));

                    let mut bg_ops = vec![
                        Operation::new(
                            "BDC",
                            vec![Object::Name(b"Artifact".to_vec()), Object::Dictionary(props)],
                        ),
                        Operation::new("q", vec![]),
                        Operation::new(
                            "rg",
                            vec![
                                Object::Real(color_rgb[0] as f64),
                                Object::Real(color_rgb[1] as f64),
                                Object::Real(color_rgb[2] as f64),
                            ],
                        ),
                        Operation::new(
                            "re",
                            vec![
                                Object::Real(media_box[0] as f64),
                                Object::Real(media_box[1] as f64),
                                Object::Real((media_box[2] - media_box[0]) as f64),
                                Object::Real((media_box[3] - media_box[1]) as f64),
                            ],
                        ),
                        Operation::new("f", vec![]),
                        Operation::new("Q", vec![]),
                        Operation::new("EMC", vec![]),
                    ];
                    bg_ops.extend(ops);
                    write_page_ops_in_tx(tx, *page_id, &bg_ops)?;
                }
                Ok(())
            })?;
        }
        BackgroundContent::Image {
            image_bytes,
            opacity,
        } => {
            let dyn_img = image::load_from_memory(image_bytes)
                .map_err(|e| EditError::ImageError(format!("Arka plan görseli okunamadı: {e}")))?;
            let alpha = opacity.clamp(0.05, 1.0);

            session.apply_mutation_with::<_, _, EditError>("Sayfa arka plan görseli uygula", |tx| {
                for (page_id, media_box) in &page_targets {
                    let ops =
                        strip_odak_artifact(&decode_page_ops_in_tx(tx, *page_id)?, "Background");
                    let img_id = embed_image_xobject_in_tx(tx, &dyn_img)
                        .map_err(|e| odak_core::CoreError::PdfParse(e.to_string()))?;
                    let im_name = add_resource_to_page_tx(
                        tx,
                        *page_id,
                        b"XObject",
                        "ImBG",
                        Object::Reference(img_id),
                    )?;
                    let gs_name = add_opacity_gs(tx, *page_id, alpha)?;

                    let mut props = Dictionary::new();
                    props.set("Type", Object::Name(b"Background".to_vec()));
                    props.set("OdakTag", pdf_text_object("Background"));

                    let mut bg_ops = vec![
                        Operation::new(
                            "BDC",
                            vec![Object::Name(b"Artifact".to_vec()), Object::Dictionary(props)],
                        ),
                        Operation::new("q", vec![]),
                        Operation::new("gs", vec![Object::Name(gs_name.into_bytes())]),
                        Operation::new(
                            "cm",
                            vec![
                                Object::Real((media_box[2] - media_box[0]) as f64),
                                0.into(),
                                0.into(),
                                Object::Real((media_box[3] - media_box[1]) as f64),
                                Object::Real(media_box[0] as f64),
                                Object::Real(media_box[1] as f64),
                            ],
                        ),
                        Operation::new("Do", vec![Object::Name(im_name.into_bytes())]),
                        Operation::new("Q", vec![]),
                        Operation::new("EMC", vec![]),
                    ];
                    bg_ops.extend(ops);
                    write_page_ops_in_tx(tx, *page_id, &bg_ops)?;
                }
                Ok(())
            })?;
        }
    }

    Ok(())
}

/// Sayfalardaki OdakPDF arka planlarını kaldırır.
pub fn remove_backgrounds(session: &mut PdfSession) -> Result<(), EditError> {
    remove_artifact_across_pages(session, "Background", "Sayfa arka planlarını kaldır")
}

#[derive(Clone, Copy)]
enum HeaderAnchor {
    TopLeft,
    TopCenter,
    TopRight,
    BottomLeft,
    BottomCenter,
    BottomRight,
}

fn add_opacity_gs(
    tx: &mut DocumentTransaction<'_>,
    page_id: ObjectId,
    opacity: f32,
) -> Result<String, odak_core::CoreError> {
    let mut gs = Dictionary::new();
    gs.set("Type", Object::Name(b"ExtGState".to_vec()));
    gs.set("ca", Object::Real(opacity as f64));
    gs.set("CA", Object::Real(opacity as f64));
    let gs_id = tx.add_object(gs);
    add_resource_to_page_tx(tx, page_id, b"ExtGState", "GS", Object::Reference(gs_id))
}

fn remove_artifact_across_pages(
    session: &mut PdfSession,
    tag_name: &str,
    label_tr: &str,
) -> Result<(), EditError> {
    let page_ids: Vec<ObjectId> = session.doc.get_pages().into_values().collect();
    session
        .apply_mutation_with::<_, _, EditError>(label_tr, |tx| {
            for pid in page_ids {
                let ops = decode_page_ops_in_tx(tx, pid)?;
                let cleaned = strip_odak_artifact(&ops, tag_name);
                if cleaned.len() != ops.len() {
                    write_page_ops_in_tx(tx, pid, &cleaned)?;
                }
            }
            Ok(())
        })}

fn strip_odak_artifact(ops: &[Operation], target_tag: &str) -> Vec<Operation> {
    let mut out = Vec::with_capacity(ops.len());
    let mut stack: Vec<bool> = Vec::new();
    let mut skipping = 0usize;

    for op in ops {
        match op.operator.as_str() {
            "BMC" => {
                stack.push(false);
                if skipping == 0 {
                    out.push(op.clone());
                }
            }
            "BDC" => {
                let is_target = op.operands.first().and_then(|o| o.as_name().ok())
                    == Some(b"Artifact")
                    && op
                        .operands
                        .get(1)
                        .and_then(|o| match o {
                            Object::Dictionary(d) => d.get(b"OdakTag").ok(),
                            _ => None,
                        })
                        .and_then(odak_core::object_to_text)
                        .as_deref()
                        == Some(target_tag);
                stack.push(is_target);
                if is_target {
                    skipping += 1;
                } else if skipping == 0 {
                    out.push(op.clone());
                }
            }
            "EMC" => {
                let was = stack.pop().unwrap_or(false);
                if was {
                    skipping = skipping.saturating_sub(1);
                } else if skipping == 0 {
                    out.push(op.clone());
                }
            }
            _ => {
                if skipping == 0 {
                    out.push(op.clone());
                }
            }
        }
    }
    out
}
